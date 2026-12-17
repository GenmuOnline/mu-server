//! Watches progress from outside the executor that drives the clock.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub struct Watchdog {
    stop: mpsc::Sender<()>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Watchdog {
    pub fn watch(
        last_turn: impl Fn() -> Instant + Send + 'static,
        limit: Duration,
        stalled: impl FnOnce() + Send + 'static,
    ) -> std::io::Result<Self> {
        let (stop, stopped) = mpsc::channel();
        let thread = thread::Builder::new().name("mu-watchdog".to_owned()).spawn(move || {
            if wait_for_stall(last_turn, limit, stopped) {
                stalled();
            }
        })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn wait_for_stall(last_turn: impl Fn() -> Instant, limit: Duration, stopped: mpsc::Receiver<()>) -> bool {
    loop {
        let wait = limit.saturating_sub(last_turn().elapsed());
        if wait.is_zero() {
            return true;
        }
        if stopped.recv_timeout(wait) != Err(mpsc::RecvTimeoutError::Timeout) {
            return false;
        }
    }
}
