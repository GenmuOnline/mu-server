use std::cmp::Reverse;
use std::io::{self, Read};
use std::sync::LazyLock;

use regex::Regex;
use sqlx::ConnectOptions;
use sqlx::postgres::PgConnectOptions;

use super::Running;

const OUTPUT_READ_BYTES: u64 = 64 * 1024;
const OUTPUT_REPORT_BYTES: usize = 8 * 1024;
static POSTGRES_URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i:postgres(?:ql)?://)[^\s"'<>]+"#).expect("PostgreSQL URL pattern"));

impl Running {
    pub(crate) fn startup_output(&mut self, database_url: &str, options: &PgConnectOptions) -> String {
        let state = match self.child.try_wait() {
            Ok(Some(status)) => {
                let summary = status
                    .code()
                    .map_or_else(|| status.to_string(), |code| format!("code {code}"));
                format!("child exited with {summary}")
            }
            Ok(None) => {
                // Once the child is reaped, reading its pipes cannot wait for a live writer.
                if let Err(error) = self.child.kill().and_then(|()| self.child.wait()) {
                    return format!("child was still running at timeout. Could not reap it for output: {error}");
                }
                "child was still running at timeout".to_owned()
            }
            Err(error) => return format!("could not check child exit status at timeout: {error}"),
        };
        let credentials = credentials(database_url, options);
        let stdout = report(self.child.stdout.take(), &credentials);
        let stderr = report(self.child.stderr.take(), &credentials);
        format!("{state}\nstdout:\n{stdout}\nstderr:\n{stderr}")
    }
}

fn credentials(database_url: &str, options: &PgConnectOptions) -> Vec<String> {
    let mut values = vec![database_url.to_owned(), options.get_username().to_owned()];
    let mut url = options.to_url_lossy();
    if let Some(encoded) = url.password().map(str::to_owned) {
        url.set_query(Some(&format!("password={encoded}")));
        if let Some((_, decoded)) = url.query_pairs().next() {
            values.push(decoded.into_owned());
        }
        values.push(encoded);
    }
    values.retain(|value| !value.is_empty());
    values.sort_by_key(|value| Reverse(value.len()));
    values
}

fn report(pipe: Option<impl Read>, credentials: &[String]) -> String {
    let Some(pipe) = pipe else {
        return "(unavailable)".to_owned();
    };
    preview(pipe, credentials).unwrap_or_else(|error| format!("(cannot read output: {error})"))
}

fn preview(pipe: impl Read, credentials: &[String]) -> io::Result<String> {
    let mut bytes = Vec::new();
    let mut pipe = pipe.take(OUTPUT_READ_BYTES + 1);
    pipe.read_to_end(&mut bytes)?;
    if pipe.limit() == 0 {
        return Ok("(output exceeded capture limit)".to_owned());
    }
    let redacted = credentials
        .iter()
        .fold(String::from_utf8_lossy(&bytes).into_owned(), |text, value| {
            text.replace(value, "[redacted]")
        });
    let safe = POSTGRES_URL.replace_all(&redacted, "[database URL]");
    let start = safe.len().saturating_sub(OUTPUT_REPORT_BYTES);
    if start == 0 {
        return Ok(safe.into_owned());
    }
    Ok(format!(
        "[earlier output omitted]\n{}",
        &safe[safe.ceil_char_boundary(start)..]
    ))
}

#[test]
fn output_preview_masks_database_credentials_before_shortening_the_report() {
    let url = "postgres://fixture-user:sample'value@127.0.0.1/world";
    let options = url.parse().expect("fixture connection options");
    let data = format!(
        "{}\n{url}\nfixture-user sample'value sample%27value\nlistener refused the address",
        "x".repeat(OUTPUT_REPORT_BYTES)
    );
    let output = preview(data.as_bytes(), &credentials(url, &options)).expect("output preview");
    assert!(output.starts_with("[earlier output omitted]\n"));
    assert!(output.ends_with("listener refused the address"));
    for secret in [url, "fixture-user", "sample'value", "sample%27value", "'value"] {
        assert!(!output.contains(secret), "{output}");
    }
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
            "printf 'booting\\n'; printf 'waiting for registration\\n' >&2; : > ready; read -r line",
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
    let url = "postgres://fixture-user:sample%40value@127.0.0.1/world";
    let output = running.startup_output(url, &url.parse().expect("fixture connection options"));
    assert!(output.starts_with("child was still running at timeout"), "{output}");
    assert!(output.contains("stdout:\nbooting\n"), "{output}");
    assert!(output.contains("stderr:\nwaiting for registration"), "{output}");
    assert!(running.child.try_wait().expect("child status").is_some());
}
