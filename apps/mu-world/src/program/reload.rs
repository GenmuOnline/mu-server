//! The `reload` order: one at a time, from reading the files until the operator is answered.

use std::sync::Arc;

use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use self::read::Reading;
use self::report::Applied;
use self::restart::Restart;
use crate::preparation::Startup;
use crate::revision::{GameRevision, Published};
use crate::world_thread::reload::{Decision, Publication, Settled};
use crate::world_thread::{ToWorld, WorldHandle};

mod read;
mod report;
mod restart;
#[cfg(all(test, feature = "obfuscation"))]
mod tests;

const SHUTTING_DOWN: &str = "the world is shutting down";
const WORLD_GONE: &str = "the world thread stopped without replying";

pub(super) struct Reloads {
    startup: Arc<Startup>,
    published: Arc<Published>,
    world: WorldHandle,
    pending: Pending,
    /// An accepted countdown ends the orders for good.
    closed: bool,
}

enum Pending {
    Idle,
    Reading(JoinHandle<Result<Reading, String>>),
    Publishing(oneshot::Receiver<()>, Box<Sent>),
    /// The world thread dropped the order; only its supervisor can say why.
    Interrupted(Box<Sent>),
}

/// A candidate on its way to the world thread, and what to say once it is settled.
struct Sent {
    decision: Arc<Decision>,
    previous: Arc<GameRevision>,
    candidate: Arc<GameRevision>,
    restart: Option<String>,
}

impl Reloads {
    pub(super) fn new(startup: Startup, published: Arc<Published>, world: WorldHandle) -> Self {
        Self {
            startup: Arc::new(startup),
            published,
            world,
            pending: Pending::Idle,
            closed: false,
        }
    }

    pub(super) fn is_pending(&self) -> bool {
        !matches!(self.pending, Pending::Idle)
    }

    /// The refusal to answer at once, or nothing while the files are read elsewhere.
    pub(super) fn request(&mut self) -> Option<String> {
        let startup = Arc::clone(&self.startup);
        self.begin(move || read::read(&startup))
    }

    fn begin(&mut self, read: impl FnOnce() -> Result<Reading, String> + Send + 'static) -> Option<String> {
        if self.closed {
            return Some(report::refused(SHUTTING_DOWN));
        }
        if self.is_pending() {
            return Some(report::refused("a reload is already pending"));
        }
        self.pending = Pending::Reading(tokio::task::spawn_blocking(read));
        None
    }

    /// Waits for the outcome of the pending order; never ends without one. Safe to drop and call again.
    pub(super) async fn answer(&mut self) -> String {
        loop {
            let answer = match &mut self.pending {
                Pending::Reading(task) => {
                    let read = task.await;
                    self.pending = Pending::Idle;
                    let read = read.unwrap_or_else(|_| Err("the reload task stopped without replying".to_owned()));
                    self.take_reading(read)
                }
                Pending::Publishing(done, _) => {
                    // A dropped channel says nothing by itself: the decision does.
                    let _ = done.await;
                    self.take_publication()
                }
                Pending::Idle | Pending::Interrupted(_) => std::future::pending().await,
            };
            if let Some(answer) = answer {
                return answer;
            }
        }
    }

    fn take_reading(&mut self, read: Result<Reading, String>) -> Option<String> {
        match read {
            Err(reason) => Some(report::refused(&reason)),
            Ok(Reading::Kept(restart)) => Some(report::unchanged(restart.line().as_deref())),
            Ok(Reading::Candidate(candidate, restart)) => self.publish(*candidate, &restart),
        }
    }

    fn publish(&mut self, mut candidate: GameRevision, restart: &Restart) -> Option<String> {
        let previous = self.published.current();
        let restart = restart.line();
        if candidate.rates == previous.rates && candidate.sources == previous.sources {
            return Some(report::unchanged(restart.as_deref()));
        }
        candidate.number = previous.number + 1;
        candidate.vault_fees.share_slots_of(&previous.vault_fees);
        if let (Some(moves), Some(running)) = (&mut candidate.moves, &previous.moves) {
            moves.keep_staff_of(running);
        }
        let candidate = Arc::new(candidate);
        let decision = Arc::new(Decision::default());
        let (done, settled) = oneshot::channel();
        let publication = Publication {
            base: previous.number,
            candidate: Arc::clone(&candidate),
            published: Arc::clone(&self.published),
            decision: Arc::clone(&decision),
            done,
        };
        let sent = Box::new(Sent {
            decision,
            previous,
            candidate,
            restart,
        });
        self.pending = match self.world.send(ToWorld::Publish(Box::new(publication))) {
            Ok(()) => Pending::Publishing(settled, sent),
            Err(_) => Pending::Interrupted(sent),
        };
        None
    }

    fn take_publication(&mut self) -> Option<String> {
        let Pending::Publishing(_, sent) = std::mem::replace(&mut self.pending, Pending::Idle) else {
            return None;
        };
        match sent.decision.settled() {
            Some(settled) => self.report(&sent, settled),
            None => {
                self.pending = Pending::Interrupted(sent);
                None
            }
        }
    }

    fn report(&self, sent: &Sent, settled: Settled) -> Option<String> {
        match settled {
            Settled::Published { turn, now } => {
                let change = Applied {
                    previous: sent.previous.rates,
                    applied: sent.candidate.rates,
                    rates_changed: sent.previous.rates != sent.candidate.rates,
                    rules_changed: sent.previous.sources != sent.candidate.sources,
                    world: self.startup.snapshot.config.world.id,
                    turn,
                    now,
                };
                Some(report::applied(&change, sent.restart.as_deref()))
            }
            Settled::Stale => Some(report::refused("the base revision has changed")),
            Settled::Cancelled => None,
        }
    }

    /// An accepted countdown: whatever had not been published never will be.
    pub(super) fn close(&mut self) -> Option<String> {
        self.closed = true;
        self.interrupt(Some(SHUTTING_DOWN))
    }

    /// The program ends now. What was already published is still reported.
    pub(super) fn stop(&mut self, world_panicked: bool) -> Option<String> {
        self.closed = true;
        self.interrupt(world_panicked.then_some(WORLD_GONE))
    }

    fn interrupt(&mut self, reason: Option<&str>) -> Option<String> {
        match std::mem::replace(&mut self.pending, Pending::Idle) {
            Pending::Idle => None,
            Pending::Reading(task) => {
                task.abort();
                reason.map(report::refused)
            }
            Pending::Publishing(_, sent) | Pending::Interrupted(sent) => match sent.decision.cancel() {
                Settled::Cancelled => reason.map(report::refused),
                settled => self.report(&sent, settled),
            },
        }
    }
}
