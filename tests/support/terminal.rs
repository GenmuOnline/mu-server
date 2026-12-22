use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use portable_pty::{Child, CommandBuilder, PtySize, native_pty_system};

const WAIT: Duration = Duration::from_secs(10);
pub(super) const ROWS: u16 = 29;
pub(super) const COLUMNS: u16 = 105;
const CURSOR_QUERY: &str = "\x1b[6n";
const PAINT_START: &str = "\x1b[?2026h";
const PAINT_END: &str = "\x1b[?2026l";
const DATABASE_VARIABLE: &str = "MU_TERMINAL_TEST_DATABASE_URL";

pub(super) struct Terminal {
    child: Box<dyn Child + Send + Sync>,
    input: Box<dyn Write + Send>,
    output: Receiver<Vec<u8>>,
    transcript: Vec<u8>,
    prompt: String,
    _scratch: Scratch,
}

impl Terminal {
    pub(super) fn start(app: &str, binary: &str, config: &str, database_url: Option<&str>) -> Self {
        Self::start_with_log_level(app, binary, config, database_url, "error")
    }

    pub(super) fn start_with_log_level(
        app: &str,
        binary: &str,
        config: &str,
        database_url: Option<&str>,
        level: &str,
    ) -> Self {
        Self::start_with_display(app, binary, config, database_url, (level, COLUMNS))
    }

    pub(super) fn start_with_display(
        app: &str,
        binary: &str,
        config: &str,
        database_url: Option<&str>,
        (level, columns): (&str, u16),
    ) -> Self {
        Self::start_command(app, CommandBuilder::new(binary), config, database_url, (level, columns))
    }

    pub(super) fn start_command(
        app: &str,
        mut command: CommandBuilder,
        config: &str,
        database_url: Option<&str>,
        (level, columns): (&str, u16),
    ) -> Self {
        let scratch = Scratch::new(app);
        let config_path = scratch.0.join("server.toml");
        std::fs::write(
            &config_path,
            format!("{config}\n[log]\nlevel = \"{level}\"\n[database]\nurl_env = \"{DATABASE_VARIABLE}\"\n"),
        )
        .expect("write terminal test config");

        command.arg("--config");
        command.arg(config_path);
        command.cwd(&scratch.0);
        command.env("TERM", "xterm-256color");
        command.env("NO_COLOR", "1");
        command.env_remove("DATABASE_URL");
        command.env_remove(DATABASE_VARIABLE);
        if let Some(url) = database_url {
            command.env(DATABASE_VARIABLE, url);
        }

        let pair = native_pty_system()
            .openpty(PtySize {
                rows: ROWS,
                cols: columns,
                pixel_width: 0,
                pixel_height: 0,
            })
            .expect("open pseudo-terminal");
        let input = pair.master.take_writer().expect("open terminal input");
        let output = read_terminal(pair.master.try_clone_reader().expect("open terminal output"));
        let child = pair.slave.spawn_command(command).expect("start on terminal");
        Self {
            child,
            input,
            output,
            transcript: Vec::new(),
            prompt: format!("{app} ❯ "),
            _scratch: scratch,
        }
    }

    pub(super) fn send(&mut self, keys: &str) -> usize {
        let since = self.transcript.len();
        self.write(keys);
        since
    }

    #[cfg(unix)]
    pub(super) fn send_terminate(&mut self) -> usize {
        let process = self.child.process_id().expect("server process");
        let sent = std::process::Command::new("kill")
            .arg("-TERM")
            .arg(process.to_string())
            .status()
            .expect("send SIGTERM");
        assert!(sent.success());
        self.transcript.len()
    }

    pub(super) fn expect_prompt(&mut self, since: usize, command: &str) -> String {
        let expected = format!("{}{command}", self.prompt);
        let screen = self.wait_for(since, &format!("prompt {expected:?}"), |output| {
            let (complete, _) = output.rsplit_once(PAINT_END)?;
            let (_, repaint) = complete.rsplit_once(PAINT_START)?;
            let mut visible = repaint.split('\x1b').filter_map(printable_text);
            visible.find(|line| *line == expected)?;
            Some(visible.collect())
        });
        self.assert_running();
        screen
    }

    pub(super) fn wait_for<T>(
        &mut self,
        since: usize,
        description: &str,
        mut find: impl FnMut(&str) -> Option<T>,
    ) -> T {
        let deadline = Instant::now() + WAIT;
        loop {
            let output = String::from_utf8_lossy(&self.transcript[since..]);
            if let Some(result) = find(&output) {
                return result;
            }
            if self
                .read_output(deadline.saturating_duration_since(Instant::now()))
                .is_err()
            {
                let output = String::from_utf8_lossy(&self.transcript[since..]);
                panic!("expected {description} on the terminal, saw {output:?}");
            }
            assert!(Instant::now() < deadline, "timed out waiting for {description}");
        }
    }

    pub(super) fn assert_running(&mut self) {
        assert!(
            self.child.try_wait().expect("check process status").is_none(),
            "server stopped"
        );
    }

    pub(super) fn expect_successful_exit(&mut self) {
        self.expect_exit(true);
    }

    pub(super) fn expect_failed_exit(&mut self) {
        self.expect_exit(false);
    }

    fn expect_exit(&mut self, success: bool) {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(status) = self.child.try_wait().expect("check exit status") {
                assert_eq!(status.success(), success, "server exited with {status}");
                return;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "server did not quit");
            let poll = remaining.min(Duration::from_millis(10));
            if self.read_output(poll) == Err(RecvTimeoutError::Disconnected) {
                thread::sleep(poll);
            }
        }
    }

    fn write(&mut self, keys: &str) {
        self.input.write_all(keys.as_bytes()).expect("write terminal input");
        self.input.flush().expect("flush terminal input");
    }

    fn read_output(&mut self, timeout: Duration) -> Result<(), RecvTimeoutError> {
        let start = self.transcript.len().saturating_sub(CURSOR_QUERY.len() - 1);
        self.transcript.extend(self.output.recv_timeout(timeout)?);
        let queries = self.transcript[start..]
            .windows(CURSOR_QUERY.len())
            .filter(|part| *part == CURSOR_QUERY.as_bytes())
            .count();
        for _ in 0..queries {
            // Each interaction fits in the window, so the editor can start painting from its first row.
            self.write("\x1b[1;1R");
        }
        Ok(())
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn read_terminal(mut reader: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = [0; 4096];
        while let Ok(length @ 1..) = reader.read(&mut bytes) {
            if sender.send(bytes[..length].to_vec()).is_err() {
                break;
            }
        }
    });
    receiver
}

fn printable_text(escape: &str) -> Option<&str> {
    let text = if let Some(csi) = escape.strip_prefix('[') {
        let (_, text) = csi.split_once(|character| ('@'..='~').contains(&character))?;
        text
    } else {
        escape.get(1..)?
    };
    (!text.is_empty()).then_some(text)
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(app: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{app}-terminal-{}-{serial}", std::process::id()));
        std::fs::create_dir_all(&path).expect("create terminal test directory");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
