use tokio::io::{AsyncBufRead, AsyncBufReadExt};
use tokio::sync::mpsc;

/// Sends each line typed until the input ends, as it does when the program runs as a service.
pub async fn read_console(input: impl AsyncBufRead + Unpin, lines: mpsc::Sender<String>) {
    let mut typed = input.lines();
    while let Ok(Some(line)) = typed.next_line().await {
        if lines.send(line).await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sends_one_line_at_a_time_until_the_input_ends() {
        let (sender, mut received) = mpsc::channel(8);
        read_console(&b"status\n\nfoo\nquit"[..], sender).await;
        let mut lines = Vec::new();
        while let Some(line) = received.recv().await {
            lines.push(line);
        }
        assert_eq!(lines, ["status", "", "foo", "quit"]);
    }
}
