use std::collections::BTreeMap;
use std::time::Duration;

use storage::{Database, WorldId, WorldList};
use tokio::sync::watch;
use tokio::time::{Instant, MissedTickBehavior, interval};
use tracing::warn;

use super::jobs::{Jobs, database_deadline};
use super::{PresenceLimits, stale_world};

pub(super) struct Heartbeats {
    records: watch::Receiver<Observations>,
    stale_after: Duration,
    maximum_gap: Duration,
}

impl Heartbeats {
    pub(super) fn watch(database: Database, limits: PresenceLimits, jobs: &Jobs) -> Self {
        let (updates, records) = watch::channel(Observations::default());
        let shutdown = jobs.shutdown.clone();
        let every = limits.retry_interval.min(limits.world_stale_after / 2);
        let timeout = limits.database_timeout.min(every);
        let _ = jobs.spawn(async move {
            tokio::select! {
                () = shutdown.cancelled() => {}
                () = updates.closed() => {}
                () = observe(&database, &updates, every, timeout) => {}
            }
        });
        Self {
            records,
            stale_after: limits.world_stale_after,
            maximum_gap: every + timeout,
        }
    }

    pub(super) fn can_replace(&self, world: WorldId, seconds_since_seen: Option<u32>) -> bool {
        // A retired world explicitly released its sessions.
        if seconds_since_seen.is_none() {
            return true;
        }
        stale_world(seconds_since_seen, self.stale_after)
            && self
                .records
                .borrow()
                .confirmed(world, self.stale_after, self.maximum_gap)
    }
}

async fn observe(database: &Database, updates: &watch::Sender<Observations>, every: Duration, timeout: Duration) {
    let mut ticks = interval(every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        match database_deadline(timeout, "list_worlds", database.list_worlds()).await {
            Ok(list) => updates.send_modify(|records| records.record(list, every + timeout)),
            Err(error) => {
                if updates.send_replace(Observations::default()).last_read.is_some() {
                    warn!(%error, "lost sight of the other worlds' heartbeats");
                }
            }
        }
    }
}

#[derive(Default)]
struct Observations {
    unchanged_since: BTreeMap<WorldId, Instant>,
    last_read: Option<Instant>,
}

impl Observations {
    fn record(&mut self, list: WorldList, maximum_gap: Duration) {
        let now = Instant::now();
        if !self.current(now, maximum_gap) {
            self.unchanged_since.clear();
        }
        self.unchanged_since = list
            .worlds
            .into_iter()
            .filter_map(|world| {
                let age = Duration::from_secs(u64::from(world.seconds_since_seen?));
                let since = self.unchanged_since.get(&world.id).copied().unwrap_or(now);
                // Never count time before our first healthy observation or before the latest renewal.
                let observed = now.duration_since(since).min(age);
                Some((world.id, now - observed))
            })
            .collect();
        self.last_read = Some(now);
    }

    fn current(&self, now: Instant, maximum_gap: Duration) -> bool {
        self.last_read
            .is_some_and(|last| now.duration_since(last) <= maximum_gap)
    }

    fn confirmed(&self, world: WorldId, stale_after: Duration, maximum_gap: Duration) -> bool {
        let now = Instant::now();
        self.current(now, maximum_gap)
            && self
                .unchanged_since
                .get(&world)
                .is_some_and(|since| now.duration_since(*since) >= stale_after)
    }
}
