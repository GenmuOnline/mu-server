//! The kills waiting for their experience proposal, each closed once and never waited for.

use std::collections::BTreeMap;
use std::io;
use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::Duration;

use content::VipCatalog;
use game::{Dice, ExperienceAnswer, ExperienceError, Fact, Kill, KillId, PlayerId, Progress, Recipient, World};
use thiserror::Error;
use tokio::sync::Semaphore;
use tokio::sync::mpsc::{self, error::TrySendError};
use tracing::{debug, warn};

use super::delivery::Deliveries;
use super::{Client, Simulation};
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
    #[error("too many deaths await experience")]
    Crowded,
    #[error("the experience queue is full")]
    QueueFull,
    #[error("the experience worker stopped")]
    WorkerStopped,
    #[error(transparent)]
    Request(#[from] RequestError),
    #[error(transparent)]
    Rule(#[from] EvaluationError),
    #[error(transparent)]
    Unpaid(#[from] ExperienceError),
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
    Crowded,
    Unpaid,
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
            Self::Crowded => Step::Crowded,
            Self::Unpaid(_) => Step::Unpaid,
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
    /// Shares discarded because their recipient had left the world.
    pub(crate) left: u64,
    /// Jobs whose reply came late or again.
    pub(crate) discarded: u64,
}

struct Pending {
    ticket: Arc<Ticket>,
    kill: Kill,
    /// The revision this death is judged with.
    rule: Arc<MonsterExperienceRule>,
    /// Level and bonus of each contributor as they were at the death.
    recipients: Vec<Recipient>,
}

pub(crate) struct Experience {
    rule: Arc<MonsterExperienceRule>,
    jobs: mpsc::Sender<Job>,
    /// Holds at most one reply per job sent since the last turn drained it.
    replies: mpsc::UnboundedReceiver<Reply>,
    vip: VipCatalog,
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
            vip: VipCatalog::default(),
            pending: BTreeMap::new(),
            stats: ExperienceStats::default(),
            #[cfg(test)]
            trace: Vec::new(),
            #[cfg(test)]
            injected: Vec::new(),
        };
        (experience, queued, answers)
    }

    pub(crate) fn with_vip(mut self, vip: VipCatalog) -> Self {
        self.vip = vip;
        self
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

    /// For the deaths from now on; the ones already offered keep the rule they were sent with.
    pub(super) fn use_rule(&mut self, rule: Arc<MonsterExperienceRule>) {
        self.rule = rule;
    }

    /// Expires before reading replies, so that the deadline wins within one turn.
    fn settle(&mut self, now: Duration, world: &mut World, facts: &mut Vec<Fact>) {
        world.expire_experience(now, facts);
        self.count_expired(facts);
        while let Ok(reply) = self.replies.try_recv() {
            self.accept(reply, world, now, facts);
        }
    }

    /// The world is who knows that a death waited too long, and says so with a fact.
    fn count_expired(&mut self, facts: &[Fact]) {
        for fact in facts {
            if let Fact::ExperienceExpired(kill) = fact
                && let Some(expired) = self.pending.remove(kill)
            {
                self.close(&expired.kill, &Cause::Expired);
            }
        }
    }

    fn accept(&mut self, reply: Reply, world: &mut World, now: Duration, facts: &mut Vec<Fact>) {
        let Some(pending) = self.claim(&reply.ticket) else {
            return self.discard(&reply.ticket);
        };
        let proposal = match reply.outcome {
            Ok(proposal) => proposal,
            Err(error) => return self.give_up(world, &pending.kill, &error.into()),
        };
        self.stats.proposals += 1;
        #[cfg(test)]
        self.note(proposal.kill, Step::Accepted);
        let answer = ExperienceAnswer {
            party: &[],
            proposal: &proposal,
            recipients: &pending.recipients,
        };
        match world.apply_experience(&pending.kill, answer, now, facts) {
            Ok(settlement) => {
                self.stats.left += u64::try_from(settlement.left.len()).unwrap_or(u64::MAX);
                debug!(kill = ?pending.kill.id, left = settlement.left.len(), "experience granted");
            }
            Err(ExperienceError::Expired(_)) => self.close(&pending.kill, &Cause::Expired),
            Err(error) => self.close(&pending.kill, &error.into()),
        }
    }

    /// The players a reply read now could pay.
    fn awaited_players(&self) -> Vec<PlayerId> {
        let recipients = self.pending.values().flat_map(|pending| &pending.recipients);
        recipients.map(|recipient| recipient.player).collect()
    }

    pub(super) fn owes(&self, player: PlayerId) -> bool {
        self.awaited_players().contains(&player)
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

    fn request(&mut self, world: &mut World, kill: Kill, (people, recipients): (Vec<Participant>, Vec<Recipient>)) {
        if !world.awaits_experience(kill.id) {
            return self.close(&kill, &Cause::Crowded);
        }
        // No party exists yet, so none of its members is eligible.
        let request = match ExperienceRequest::new(&kill, &people, &[]) {
            Ok(request) => request,
            Err(error) => return self.give_up(world, &kill, &error.into()),
        };
        let pending = Pending {
            ticket: Ticket::new(kill.id),
            rule: Arc::clone(&self.rule),
            recipients,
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
            Err(TrySendError::Full(_)) => self.give_up(world, &pending.kill, &Cause::QueueFull),
            Err(TrySendError::Closed(_)) => self.give_up(world, &pending.kill, &Cause::WorkerStopped),
        }
    }

    /// Closes a death the world still awaits.
    fn give_up(&mut self, world: &mut World, kill: &Kill, reason: &Cause) {
        world.close_experience(kill.id);
        self.close(kill, reason);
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

/// The deaths that stopped waiting while a new one was taken in.
pub(super) fn expired_in(facts: &[Fact]) -> impl Iterator<Item = Fact> {
    facts
        .iter()
        .filter(|fact| matches!(fact, Fact::ExperienceExpired(_)))
        .cloned()
}

/// The deaths among the facts of one movement.
pub(super) fn kills_in(facts: &[Fact]) -> impl Iterator<Item = Kill> {
    facts.iter().filter_map(|fact| match fact {
        Fact::MonsterKilled(kill) => Some(kill.clone()),
        _ => None,
    })
}

impl Simulation {
    /// Applies the proposals that arrived and tells their recipients.
    pub(super) fn settle_experience(&mut self) {
        let Some(experience) = &mut self.experience else {
            return;
        };
        // Combat owns the experience, which a death lowers; the world owns the level and free points.
        for player in experience.awaited_players() {
            let Some(combat) = self.clients.get(&player).and_then(|client| client.combat.as_ref()) else {
                continue;
            };
            let Some(total) = combat.experience() else {
                continue;
            };
            let mut progress = self.world.progress(player).unwrap_or(Progress {
                level: combat.attributes().level,
                experience: total,
                unspent_stat_points: 0,
            });
            progress.experience = total;
            self.world.set_progress(player, progress);
        }
        let mut facts = Vec::new();
        experience.settle(self.now, &mut self.world, &mut facts);
        self.keep_grants(&facts);
        Deliveries::new(&self.clients, &self.ground_items, self.limits.text_encoding).queue(&self.world, facts, None);
    }

    /// A level is told before the experience that brought it, as the original does.
    fn keep_grants(&mut self, facts: &[Fact]) {
        for fact in facts {
            let &(Fact::ExperienceGained { to, .. } | Fact::LeveledUp { to, .. }) = fact else {
                continue;
            };
            let progress = self.world.progress(to);
            if let (Some(progress), Some(combat)) = (progress, self.clients.get_mut(&to).and_then(Client::combat_mut)) {
                combat.set_experience(progress.experience);
            }
            if let &Fact::LeveledUp {
                level,
                unspent_stat_points,
                ..
            } = fact
            {
                self.reach_level(to, level, unspent_stat_points);
            }
        }
    }

    pub(super) fn count_expired_experience(&mut self, facts: &[Fact]) {
        if let Some(experience) = &mut self.experience {
            experience.count_expired(facts);
        }
    }

    /// Called in the turn of the death, while its contributors are still as they were.
    pub(super) fn request_experience(&mut self, kills: Vec<Kill>) {
        #[cfg(test)]
        let kills = self.with_injected(kills);
        for kill in kills {
            let contributors = kill.contributions.iter().map(|contribution| contribution.player);
            let people: Vec<_> = contributors
                .clone()
                .filter_map(|player| self.participant(player))
                .collect();
            let recipients: Vec<_> = contributors.filter_map(|player| self.recipient(player)).collect();
            if let Some(experience) = &mut self.experience {
                experience.request(&mut self.world, kill, (people, recipients));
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

    /// The level the character has, even while its attributes are still being recalculated.
    fn level_of(&self, player: PlayerId) -> Option<u16> {
        let combat = self.clients.get(&player)?.combat.as_ref()?;
        let progress = self.world.progress(player);
        Some(progress.map_or(combat.attributes().level, |progress| progress.level))
    }

    fn participant(&self, player: PlayerId) -> Option<Participant> {
        Some(Participant {
            player,
            level: NonZeroU16::new(self.level_of(player)?)?,
            class: self.world.class_of(player)?.clone(),
        })
    }

    fn recipient(&self, player: PlayerId) -> Option<Recipient> {
        let level = self.level_of(player)?;
        let catalog = &self.experience.as_ref()?.vip;
        let live = self.gear.get(&player).map(|gear| &gear.inventory.live);
        Some(Recipient {
            player,
            level,
            vip_bonus_percent: live.map_or(0, |live| live.experience_bonus_percent(catalog)),
        })
    }
}
