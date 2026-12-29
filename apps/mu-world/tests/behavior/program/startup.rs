use std::io::{self, Read};

use super::Running;

const OUTPUT_READ_BYTES: u64 = 64 * 1024;

impl Running {
    pub(crate) fn startup_output(&mut self) -> String {
        let state = match self.child.try_wait() {
            Ok(Some(status)) => status.code().map_or_else(
                || "child exited without an exit code".to_owned(),
                |code| format!("child exited with code {code}"),
            ),
            Ok(None) => {
                // Once the child is reaped, reading its pipes cannot wait for a live writer.
                if self.child.kill().and_then(|()| self.child.wait()).is_err() {
                    return "child was still running at timeout. Could not reap it for output".to_owned();
                }
                "child was still running at timeout".to_owned()
            }
            Err(_) => return "could not check child exit status at timeout".to_owned(),
        };
        let stdout = report(self.child.stdout.take());
        let stderr = report(self.child.stderr.take());
        format!("{state}\nstdout:\n{stdout}\nstderr:\n{stderr}")
    }
}

fn report(pipe: Option<impl Read>) -> String {
    match pipe.map(preview) {
        Some(Ok(signals)) => signals,
        Some(Err(_)) => "(cannot read output)".to_owned(),
        None => "(unavailable)".to_owned(),
    }
}

fn preview(pipe: impl Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    let mut pipe = pipe.take(OUTPUT_READ_BYTES + 1);
    pipe.read_to_end(&mut bytes)?;
    let exceeded = pipe.limit() == 0;
    if exceeded {
        bytes.pop();
    }
    let output = String::from_utf8_lossy(&bytes);
    let listen_error = output.contains("cannot listen");
    let port_occupied = listen_error
        && [
            "Address already in use",
            "os error 98)",
            "os error 48)",
            "os error 10048)",
        ]
        .into_iter()
        .any(|marker| output.contains(marker));
    let signals: Vec<_> = [
        (output.contains("world announced"), "world announced"),
        (output.contains("listening for game clients"), "listener opened"),
        (listen_error, "listen error"),
        (port_occupied, "port occupied"),
        (exceeded, "capture limit exceeded"),
    ]
    .into_iter()
    .filter_map(|(seen, signal)| seen.then_some(signal))
    .collect();
    if signals.is_empty() {
        return Ok("no recognized startup signals".to_owned());
    }
    Ok(signals.join(", "))
}

#[test]
fn output_preview_ignores_unrecognized_text_even_with_credentials() {
    let data = b"unknown error with postgres://unrelated-role:arbitrary-secret@127.0.0.1/world and a separate token";
    let output = preview(&data[..]).expect("output preview");
    assert_eq!(output, "no recognized startup signals");
}

#[test]
fn output_preview_reports_the_capture_limit_and_signals_seen_before_it() {
    let mut data = b"world announced\n".to_vec();
    data.resize(usize::try_from(OUTPUT_READ_BYTES).expect("capture size"), b'x');
    assert_eq!(preview(data.as_slice()).expect("at limit"), "world announced");

    data.extend_from_slice(b"listening for game clients");
    assert_eq!(
        preview(data.as_slice()).expect("past limit"),
        "world announced, capture limit exceeded"
    );
}

#[cfg(unix)]
#[test]
fn startup_output_snapshots_a_child_that_is_still_running() {
    use std::fs;
    use std::process::{Command, Stdio};
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, Instant};

    let scratch = super::reserve_directory("live-startup-output", &AtomicUsize::new(0)).expect("test directory");
    let child = Command::new("sh")
        .args([
            "-c",
            concat!(
                "printf '%s\\n' 'world announced' 'postgres://unrelated-role:fake-secret@127.0.0.1/world'; ",
                "printf '%s\\n' 'listening for game clients' 'sample-token=arbitrary-value' >&2; ",
                ": > ready; read -r line"
            ),
        ])
        .current_dir(&scratch)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the waiting child");
    let mut running = Running {
        child,
        scratch,
        address: "127.0.0.1:1".parse().expect("test address"),
    };
    let started = Instant::now();
    while !fs::exists(running.scratch.join("ready")).expect("readiness marker") {
        assert!(
            started.elapsed() < crate::support::WAIT,
            "child did not write its output"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let output = running.startup_output();
    assert_eq!(
        output,
        "child was still running at timeout\nstdout:\nworld announced\nstderr:\nlistener opened"
    );
    assert!(running.child.try_wait().expect("child status").is_some());
}
