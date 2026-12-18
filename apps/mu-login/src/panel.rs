//! The last screenful of list and selection replies, only while the panel is open.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;

use runtime::{Panel, Stats};
use tokio::sync::{broadcast, watch};

use crate::directory::Directory;

const ROWS: usize = 8;

#[derive(Clone)]
pub(crate) struct Traffic(broadcast::Sender<(&'static str, String)>);

impl Traffic {
    pub(crate) fn new() -> Self {
        Self(broadcast::channel(ROWS).0)
    }

    pub(crate) fn record(&self, packet: &'static str, describe: impl FnOnce() -> String) {
        if self.0.receiver_count() != 0 {
            let _ = self.0.send((packet, describe()));
        }
    }

    pub(crate) fn panel(
        &self,
        directory: watch::Receiver<Arc<Directory>>,
        stats: Stats,
    ) -> impl Fn() -> Panel + Send + 'static {
        let screen = RefCell::new(Screen {
            traffic: self.0.subscribe(),
            rows: VecDeque::with_capacity(ROWS),
            skipped: 0,
        });
        move || screen.borrow_mut().read(&directory.borrow(), &stats)
    }
}

struct Screen {
    traffic: broadcast::Receiver<(&'static str, String)>,
    rows: VecDeque<(&'static str, String)>,
    skipped: u64,
}

impl Screen {
    fn update(&mut self) {
        // A busy connection must not keep the console from reading keys.
        for _ in 0..=ROWS {
            match self.traffic.try_recv() {
                Ok(row) => {
                    self.rows.truncate(ROWS - 1);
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
            .read_at
            .map_or_else(|| "pending".to_owned(), |at| format!("{} ms", at.elapsed().as_millis()));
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
        let traffic = Traffic::new();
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
}
