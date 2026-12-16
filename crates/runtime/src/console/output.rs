use std::fmt::Display;
use std::io::{self, Write};
use std::sync::mpsc::SyncSender;

use tracing_subscriber::fmt::MakeWriter;

/// Where the console prints, so a line never lands in the middle of what the operator is typing.
#[derive(Debug, Clone)]
pub struct Output {
    printer: Option<SyncSender<String>>,
}

impl Output {
    pub(super) fn standard() -> Self {
        Self { printer: None }
    }

    pub(super) fn through_the_prompt(printer: SyncSender<String>) -> Self {
        Self { printer: Some(printer) }
    }

    /// What a command answers.
    pub fn line(&self, text: impl Display) {
        let text = text.to_string();
        if let Some(text) = self.print_above_the_prompt(text) {
            println!("{text}");
        }
    }

    /// The writer of the log lines: the error output, or above the prompt while there is one.
    pub fn log_writer(&self) -> LogWriter {
        LogWriter(self.clone())
    }

    /// Gives the text back if there is no prompt left to print above.
    fn print_above_the_prompt(&self, text: String) -> Option<String> {
        let Some(printer) = &self.printer else {
            return Some(text);
        };
        printer.send(text).err().map(|rejected| rejected.0)
    }
}

pub struct LogWriter(Output);

pub struct LogLine {
    output: Output,
    text: Vec<u8>,
}

impl<'a> MakeWriter<'a> for LogWriter {
    type Writer = LogLine;

    fn make_writer(&'a self) -> Self::Writer {
        LogLine {
            output: self.0.clone(),
            text: Vec::new(),
        }
    }
}

impl Write for LogLine {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.text.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for LogLine {
    fn drop(&mut self) {
        let text = String::from_utf8_lossy(&self.text);
        let text = text.trim_end_matches('\n').to_owned();
        if let Some(text) = self.output.print_above_the_prompt(text) {
            eprintln!("{text}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::sync_channel;

    use super::*;

    #[test]
    fn a_log_line_goes_above_the_prompt_without_its_newline() {
        let (sender, received) = sync_channel(4);
        let output = Output::through_the_prompt(sender);
        let writer = output.log_writer();
        let mut line = writer.make_writer();
        line.write_all(b"INFO listening\n").unwrap();
        drop(line);
        assert_eq!(received.try_recv().unwrap(), "INFO listening");
    }

    #[test]
    fn an_answer_goes_above_the_prompt() {
        let (sender, received) = sync_channel(4);
        Output::through_the_prompt(sender).line("3 worlds");
        assert_eq!(received.try_recv().unwrap(), "3 worlds");
    }

    #[test]
    fn without_a_prompt_left_the_text_goes_back_to_the_caller() {
        let (sender, received) = sync_channel(4);
        drop(received);
        let output = Output::through_the_prompt(sender);
        assert_eq!(output.print_above_the_prompt("late".into()), Some("late".into()));
    }
}
