//! The kills waiting for their experience proposal, each closed once and never waited for.

use std::collections::BTreeMap;
use std::io;
use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::Duration;

use game::{Dice, Fact, Kill, KillId, PlayerId};
use thiserror::Error;
use tokio::sync::Semaphore;
use tokio::sync::mpsc::{self, error::TrySendError};
use tracing::{debug, warn};

use super::Simulation;
use crate::config::MonsterExperienceLimits;
use crate::monster_experience::{
    EvaluationError, ExperienceRequest, Job, MonsterExperienceRule, Participant, Reply, RequestError, Ticket,
    spawn_worker,
};

#[cfg(test)]
mod load;
#[cfg(test)]
mod tests;

/// Why a kill was closed without experience.
#[derive(Debug, Error)]
enum Cause {
    #[error("no proposal before the deadline")]
    Expired,
    #[error("the experience queue is full")]
    QueueFull,
    #[error("the experience worker stopped")]
    WorkerStopped,
    #[error(transparent)]
    Request(#[from] RequestError),
    #[error(transparent)]
    Rule(#[from] EvaluationError),
}

/// One thing that happened to a kill, as the tests and the load runs read it.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Step {
    Sent,
    Accepted,
    Expired,
    QueueFull,
    WorkerStopped,
    Refused,
    Failed,
}

#[cfg(test)]
impl Cause {
    fn step(&self) -> Step {
        match self {
            Self::Expired => Step::Expired,
            Self::QueueFull => Step::QueueFull,
            Self::WorkerStopped => Step::WorkerStopped,
            Self::Request(_) => Step::Refused,
            Self::Rule(_) => Step::Failed,
        }
    }
}

/// What the operator sees of the experience of this run.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ExperienceStats {
    /// Kills the worker has not taken yet.
    pub(crate) queued: usize,
    /// Proposals that arrived in time.
    pub(crate) proposals: u64,
    pub(crate) without_experience: u64,
    /// Jobs whose reply came late or again.
    pub(crate) discarded: u64,
}

struct Pending {
    ticket: Arc<Ticket>,
    kill: Kill,
    /// The revision this death is judged with.
    rule: Arc<MonsterExperienceRule>,
    deadline: Duration,
}

pub(crate) struct Experience {
    rule: Arc<MonsterExperienceRule>,
    jobs: mpsc::Sender<Job>,
    /// Holds at most one reply per job sent since the last turn drained it.
    replies: mpsc::UnboundedReceiver<Reply>,
    wait: Duration,
    /// Kill identities grow with the clock, so the first one is the first to expire.
    pending: BTreeMap<KillId, Pending>,
    stats: ExperienceStats,
    #[cfg(test)]
    trace: Vec<(KillId, std::time::Instant, Step)>,
    /// Deaths a load run adds to the ones of the next turn.
    #[cfg(test)]
    injected: Vec<Kill>,
}

impl Experience {
    /// The world's side, plus the two ends a worker needs.
    pub(crate) fn new(
        rule: Arc<MonsterExperienceRule>,
        budget: &MonsterExperienceLimits,
    ) -> (Self, mpsc::Receiver<Job>, mpsc::UnboundedSender<Reply>) {
        // A larger queue than the channel can hold would panic.
        let (jobs, queued) = mpsc::channel(budget.queue_capacity.get().min(Semaphore::MAX_PERMITS));
        let (answers, replies) = mpsc::unbounded_channel();
        let experience = Self {
            rule,
            jobs,
            replies,
            wait: Duration::from_millis(budget.proposal_milliseconds.get()),
            pending: BTreeMap::new(),
            stats: ExperienceStats::default(),
            #[cfg(test)]
            trace: Vec::new(),
            #[cfg(test)]
            injected: Vec::new(),
        };
        (experience, queued, answers)
    }

    pub(crate) fn start(
        rule: Arc<MonsterExperienceRule>,
        budget: &MonsterExperienceLimits,
        dice: Box<dyn Dice + Send>,
    ) -> io::Result<Self> {
        let (experience, jobs, replies) = Self::new(rule, budget);
        spawn_worker(jobs, replies, dice)?;
        Ok(experience)
    }

    /// Expires before reading replies, so that the deadline wins within one turn.
    fn settle(&mut self, now: Duration) {
        while let Some(entry) = self.pending.first_entry() {
            if now < entry.get().deadline {
                break;
            }
            let expired = entry.remove();
            self.close(&expired.kill, &Cause::Expired);
        }
        while let Ok(reply) = self.replies.try_recv() {
            self.accept(reply);
        }
    }

    fn accept(&mut self, reply: Reply) {
        let Some(pending) = self.claim(&reply.ticket) else {
            return self.discard(&reply.ticket);
        };
        match reply.outcome {
            // Nothing grants it yet.
            Ok(proposal) => {
                self.stats.proposals += 1;
                #[cfg(test)]
                self.note(proposal.kill, Step::Accepted);
                let shares = proposal.shares.len();
                debug!(kill = ?proposal.kill, monster = pending.kill.number, shares, "experience proposed");
            }
            Err(error) => self.close(&pending.kill, &error.into()),
        }
    }

    /// The kill this job was sent for, only while it still waits for that job.
    fn claim(&mut self, ticket: &Arc<Ticket>) -> Option<Pending> {
        let waiting = self.pending.get(&ticket.kill)?;
        if !Arc::ptr_eq(&waiting.ticket, ticket) {
            return None;
        }
        self.pending.remove(&ticket.kill)
    }

    fn discard(&mut self, ticket: &Ticket) {
        if ticket.first_discard() {
            self.stats.discarded += 1;
            debug!(kill = ?ticket.kill, "experience reply discarded");
        }
    }

    fn request(&mut self, kill: Kill, people: &[Participant]) {
        // No party exists yet, so none of its members is eligible.
        let request = match ExperienceRequest::new(&kill, people, &[]) {
            Ok(request) => request,
            Err(error) => return self.close(&kill, &error.into()),
        };
        let pending = Pending {
            ticket: Ticket::new(kill.id),
            deadline: kill.at.saturating_add(self.wait),
            rule: Arc::clone(&self.rule),
            kill,
        };
        let job = Job::new(Arc::clone(&pending.ticket), Arc::clone(&pending.rule), request);
        #[cfg(test)]
        let sending = std::time::Instant::now();
        match self.jobs.try_send(job) {
            Ok(()) => {
                #[cfg(test)]
                self.trace.push((pending.kill.id, sending, Step::Sent));
                self.pending.insert(pending.kill.id, pending);
            }
            Err(TrySendError::Full(_)) => self.close(&pending.kill, &Cause::QueueFull),
            Err(TrySendError::Closed(_)) => self.close(&pending.kill, &Cause::WorkerStopped),
        }
    }

    #[cfg(test)]
    fn note(&mut self, kill: KillId, step: Step) {
        self.trace.push((kill, std::time::Instant::now(), step));
    }

    fn close(&mut self, kill: &Kill, reason: &Cause) {
        self.stats.without_experience += 1;
        #[cfg(test)]
        self.note(kill.id, reason.step());
        warn!(kill = ?kill.id, monster = kill.number, map = kill.map.0, %reason, "kill closed without experience");
    }

    fn stats(&self) -> ExperienceStats {
        ExperienceStats {
            queued: self.jobs.max_capacity() - self.jobs.capacity(),
            ..self.stats
        }
    }
}

/// The deaths among the facts of one movement.
pub(super) fn kills_in(facts: &[Fact]) -> impl Iterator<Item = Kill> {
    facts.iter().filter_map(|fact| match fact {
        Fact::MonsterKilled(kill) => Some(kill.clone()),
        _ => None,
    })
}

impl Simulation {
    pub(super) fn settle_experience(&mut self) {
        if let Some(experience) = &mut self.experience {
            experience.settle(self.now);
        }
    }

    /// Called in the turn of the death, while its contributors are still as they were.
    pub(super) fn request_experience(&mut self, kills: Vec<Kill>) {
        #[cfg(test)]
        let kills = self.with_injected(kills);
        for kill in kills {
            let people: Vec<_> = kill
                .contributions
                .iter()
                .filter_map(|contribution| self.participant(contribution.player))
                .collect();
            if let Some(experience) = &mut self.experience {
                experience.request(kill, &people);
            }
        }
    }

    #[cfg(test)]
    fn with_injected(&mut self, mut kills: Vec<Kill>) -> Vec<Kill> {
        if let Some(experience) = &mut self.experience {
            kills.append(&mut experience.injected);
        }
        kills
    }

    pub(super) fn publish_experience(&self) {
        if let Some(experience) = &self.experience {
            self.experience_stats.send_replace(experience.stats());
        }
    }

    fn participant(&self, player: PlayerId) -> Option<Participant> {
        let combat = self.clients.get(&player)?.combat.as_ref()?;
        Some(Participant {
            player,
            level: NonZeroU16::new(combat.attributes().level)?,
            class: self.world.class_of(player)?.clone(),
        })
    }
}
