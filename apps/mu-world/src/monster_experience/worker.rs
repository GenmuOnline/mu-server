//! The thread that evaluates the rule, one job at a time, in order of arrival.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use game::{Dice, ExperienceProposal, KillId};
use tokio::sync::mpsc;

use super::{EvaluationError, ExperienceRequest, MonsterExperienceRule};

/// Follows one job to its reply, so that its discards are counted once.
pub(crate) struct Ticket {
    pub(crate) kill: KillId,
    discarded: AtomicBool,
}

impl Ticket {
    pub(crate) fn new(kill: KillId) -> Arc<Self> {
        Arc::new(Self {
            kill,
            discarded: AtomicBool::new(false),
        })
    }

    /// True only the first time a reply of this job is thrown away.
    pub(crate) fn first_discard(&self) -> bool {
        !self.discarded.swap(true, Ordering::Relaxed)
    }
}

/// One death to evaluate with the rule in force when it was confirmed.
pub(crate) struct Job {
    ticket: Arc<Ticket>,
    rule: Arc<MonsterExperienceRule>,
    request: ExperienceRequest,
}

pub(crate) struct Reply {
    pub(crate) ticket: Arc<Ticket>,
    pub(crate) outcome: Result<ExperienceProposal, EvaluationError>,
}

impl Job {
    pub(crate) fn new(ticket: Arc<Ticket>, rule: Arc<MonsterExperienceRule>, request: ExperienceRequest) -> Self {
        Self { ticket, rule, request }
    }

    pub(crate) fn evaluate(&self, dice: &mut dyn Dice) -> Reply {
        Reply {
            ticket: Arc::clone(&self.ticket),
            outcome: self.rule.evaluate(&self.request, dice),
        }
    }
}

/// The worker ends when the world drops its end of either channel.
pub(crate) fn spawn(
    mut jobs: mpsc::Receiver<Job>,
    replies: mpsc::UnboundedSender<Reply>,
    mut dice: Box<dyn Dice + Send>,
) -> io::Result<()> {
    thread::Builder::new()
        .name("mu-experience".to_owned())
        .spawn(move || {
            while let Some(job) = jobs.blocking_recv() {
                if replies.send(job.evaluate(&mut *dice)).is_err() {
                    break;
                }
            }
        })
        .map(drop)
}
