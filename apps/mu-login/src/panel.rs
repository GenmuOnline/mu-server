//! The last screenful of list and selection replies, only while the panel is open.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::num::NonZeroU8;
use std::sync::Arc;

use runtime::{Panel, Stats};
use tokio::sync::{broadcast, watch};

use crate::directory::Directory;

#[derive(Clone)]
pub(crate) struct Traffic {
    sender: broadcast::Sender<(&'static str, String)>,
    limit: usize,
}

impl Traffic {
    pub(crate) fn new(rows: NonZeroU8) -> Self {
        let limit = usize::from(rows.get());
        Self {
            sender: broadcast::channel(limit).0,
            limit,
        }
    }

    pub(crate) fn record(&self, packet: &'static str, describe: impl FnOnce() -> String) {
        if self.sender.receiver_count() != 0 {
            let _ = self.sender.send((packet, describe()));
        }
    }

    pub(crate) fn panel(
        &self,
        directory: watch::Receiver<Arc<Directory>>,
        stats: Stats,
    ) -> impl Fn() -> Panel + Send + 'static {
        let screen = RefCell::new(Screen {
            traffic: self.sender.subscribe(),
            rows: VecDeque::with_capacity(self.limit),
            limit: self.limit,
            skipped: 0,
        });
        move || screen.borrow_mut().read(&directory.borrow(), &stats)
    }
}

struct Screen {
    traffic: broadcast::Receiver<(&'static str, String)>,
    rows: VecDeque<(&'static str, String)>,
    limit: usize,
    skipped: u64,
}

impl Screen {
    fn update(&mut self) {
        // A busy connection must not keep the console from reading keys.
        let mut received = 0;
        for _ in 0..=self.limit.next_power_of_two() {
            match self.traffic.try_recv() {
                Ok(row) => {
                    received += 1;
                    self.skipped = self.skipped.saturating_add(u64::from(received > self.limit));
                    self.rows.truncate(self.limit - 1);
                    self.rows.push_front(row);
                }
                Err(broadcast::error::TryRecvError::Lagged(count)) => self.skipped = self.skipped.saturating_add(count),
                Err(_) => break,
            }
        }
    }

    fn read(&mut self, directory: &Directory, stats: &Stats) -> Panel {
        self.update();
        let age = directory
            .age_ms()
            .map_or_else(|| "pending".to_owned(), |age| format!("{age} ms"));
        Panel {
            title: "mu-login",
            status: vec![
                ("Connections", stats.connections().to_string()),
                (
                    "Listed worlds",
                    directory
                        .worlds()
                        .iter()
                        .filter(|world| world.visible)
                        .count()
                        .to_string(),
                ),
                ("List age", age),
                ("Skipped", self.skipped.to_string()),
                ("F4 02", "#connection/request world=load".into()),
                ("F4 03", "#connection world result".into()),
                ("Loads", "100 full · 128 closed".into()),
            ],
            details_title: "Live requests",
            details: self.rows.iter().cloned().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_follows_only_live_requests_and_keeps_the_newest_when_it_falls_behind() {
        let traffic = Traffic::new(NonZeroU8::new(8).unwrap());
        let (_sender, directory) = watch::channel(Arc::new(Directory::new(Vec::new())));
        traffic.record("F4 02", || "before opening".into());
        let first = traffic.panel(directory.clone(), Stats::default());
        assert!(first().details.is_empty());
        for id in 1..=12 {
            traffic.record("F4 02", || format!("#{id}/1 0=0"));
        }
        let panel = first();
        assert_eq!(panel.details.len(), 8);
        assert_eq!(panel.details[0].1, "#12/1 0=0");
        assert_eq!(panel.details[7].1, "#5/1 0=0");
        assert!(panel.status.contains(&("Skipped", "4".into())));
        drop(first);
        let reopened = traffic.panel(directory, Stats::default());
        assert!(reopened().details.is_empty());
    }

    #[test]
    fn an_odd_history_size_keeps_exactly_the_last_three_events() {
        let traffic = Traffic::new(NonZeroU8::new(3).unwrap());
        let (_sender, directory) = watch::channel(Arc::new(Directory::new(Vec::new())));
        let screen = traffic.panel(directory, Stats::default());
        for id in 1..=7 {
            traffic.record("F4 02", || format!("#{id}/1 0=42"));
        }
        let panel = screen();
        assert_eq!(panel.details.len(), 3);
        assert_eq!(panel.details[0].1, "#7/1 0=42");
        assert_eq!(panel.details[2].1, "#5/1 0=42");
        assert!(panel.status.contains(&("Skipped", "4".into())));
    }
}
