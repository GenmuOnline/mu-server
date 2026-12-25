//! Experience reaching the characters in the world, and the levels it brings.

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::Duration;

use super::{PlayerId, World};
use crate::experience::{ExperienceError, ExperienceGrant, MAXIMUM_EXPERIENCE, Progress, Recipient, Share, grant};
use crate::{ExperienceProposal, Fact, Kill, KillId, ProgressionRules, ShareMode, experience_to_leave};

/// How many deaths may await their experience at once, and for how long.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExperienceWaiting {
    /// Further deaths are not awaited while the list is this long.
    pub capacity: NonZeroUsize,
    /// Time after a death during which an answer is accepted.
    pub wait: Duration,
}

/// What the host answers about one death.
#[derive(Clone, Copy, Debug)]
pub struct ExperienceAnswer<'a> {
    /// Eligible members when the death is a party one.
    pub party: &'a [PlayerId],
    /// Base amounts of each share.
    pub proposal: &'a ExperienceProposal,
    /// Level and bonus held by each recipient at the death.
    pub recipients: &'a [Recipient],
}

/// How an accepted death was settled.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Settlement {
    /// Recipients who received nothing because they are no longer in the world.
    pub left: Vec<PlayerId>,
}

/// The rules of the world and the deaths still awaiting their experience.
pub(super) struct Ledger {
    rules: Arc<ProgressionRules>,
    waiting: ExperienceWaiting,
    deaths: BTreeMap<KillId, Awaited>,
}

/// One death, with the rules it will be settled with.
struct Awaited {
    deadline: Duration,
    rules: Arc<ProgressionRules>,
}

impl Ledger {
    pub(super) fn admit(&mut self, kill: KillId, at: Duration, facts: &mut Vec<Fact>) {
        // A death already overdue must not keep this one out.
        self.expire_due(at, facts);
        if self.deaths.len() < self.waiting.capacity.get() {
            let awaited = Awaited {
                deadline: at.saturating_add(self.waiting.wait),
                rules: Arc::clone(&self.rules),
            };
            self.deaths.insert(kill, awaited);
        }
    }

    fn expire_due(&mut self, now: Duration, facts: &mut Vec<Fact>) {
        self.deaths.retain(|&kill, awaited| {
            let waits = now < awaited.deadline;
            if !waits {
                facts.push(Fact::ExperienceExpired(kill));
            }
            waits
        });
    }
}

/// The state a recipient will have once every share is known to fit.
struct Award {
    player: PlayerId,
    gained: u64,
    progress: Progress,
    leveled: bool,
}

impl World {
    /// Sets the rules of the deaths confirmed afterwards; those already awaiting keep theirs.
    pub fn set_progression_rules(&mut self, rules: ProgressionRules, waiting: ExperienceWaiting) {
        self.set_maximum_stat_value(rules.maximum_stat_value);
        let deaths = self.experience.take().map(|ledger| ledger.deaths);
        self.experience = Some(Ledger {
            rules: Arc::new(rules),
            waiting,
            deaths: deaths.unwrap_or_default(),
        });
    }

    /// Replaces the rules of the deaths confirmed afterwards, waited for as long as before.
    pub fn replace_progression_rules(&mut self, rules: ProgressionRules) {
        if let Some(ledger) = &mut self.experience {
            self.maximum_stat_value = Some(rules.maximum_stat_value);
            ledger.rules = Arc::new(rules);
        }
    }

    /// Records what a character in the world has grown; `false` when it is absent.
    pub fn set_progress(&mut self, player: PlayerId, progress: Progress) -> bool {
        let map = self
            .player_maps
            .get(player)
            .and_then(|number| self.maps.get_mut(number));
        let Some(character) = map.and_then(|map| map.players.get_mut(player)) else {
            return false;
        };
        character.progress = Some(progress);
        true
    }

    /// What a character in the world has grown, when it was recorded.
    pub fn progress(&self, player: PlayerId) -> Option<Progress> {
        let map = self.maps.get(self.player_maps.get(player)?)?;
        map.players.get(player)?.progress
    }

    /// Whether a death still accepts an answer; one confirmed with a full list never does.
    pub fn awaits_experience(&self, kill: KillId) -> bool {
        let ledger = self.experience.as_ref();
        ledger.is_some_and(|ledger| ledger.deaths.contains_key(&kill))
    }

    /// How many deaths are awaiting their experience.
    pub fn awaiting_experience_count(&self) -> usize {
        self.experience.as_ref().map_or(0, |ledger| ledger.deaths.len())
    }

    /// Gives up the experience of a death; `false` when it was not awaiting any.
    pub fn close_experience(&mut self, kill: KillId) -> bool {
        self.take_awaited(kill).is_some()
    }

    /// Settles a death once: all present recipients are paid or none; `Expired` also leaves its fact to count.
    pub fn apply_experience(
        &mut self,
        kill: &Kill,
        answer: ExperienceAnswer<'_>,
        now: Duration,
        facts: &mut Vec<Fact>,
    ) -> Result<Settlement, ExperienceError> {
        let awaited = self.take_awaited(kill.id).ok_or(ExperienceError::NotAwaited(kill.id))?;
        if now >= awaited.deadline {
            facts.push(Fact::ExperienceExpired(kill.id));
            return Err(ExperienceError::Expired(kill.id));
        }
        let priced = grant(kill, answer.party, answer.proposal, answer.recipients)?;
        self.settle_grant(&priced, &awaited.rules, facts)
    }

    /// Closes the deaths whose time is over, with one fact for each.
    pub fn expire_experience(&mut self, now: Duration, facts: &mut Vec<Fact>) {
        if let Some(ledger) = &mut self.experience {
            ledger.expire_due(now, facts);
        }
    }

    fn take_awaited(&mut self, kill: KillId) -> Option<Awaited> {
        self.experience.as_mut()?.deaths.remove(&kill)
    }

    fn settle_grant(
        &mut self,
        priced: &ExperienceGrant,
        rules: &ProgressionRules,
        facts: &mut Vec<Fact>,
    ) -> Result<Settlement, ExperienceError> {
        let mut awards = Vec::with_capacity(priced.shares.len());
        let mut settled = Settlement::default();
        for &share in &priced.shares {
            match self.award(share, rules)? {
                Some(award) => awards.push(award),
                None => settled.left.push(share.player),
            }
        }
        for award in awards {
            self.set_progress(award.player, award.progress);
            report(priced, &award, facts);
        }
        Ok(settled)
    }

    /// `None` for a recipient who has left.
    fn award(&self, share: Share, rules: &ProgressionRules) -> Result<Option<Award>, ExperienceError> {
        let Share {
            player,
            experience: gained,
        } = share;
        let map = self.player_maps.get(player).and_then(|number| self.maps.get(number));
        let Some(character) = map.and_then(|map| map.players.get(player)) else {
            return Ok(None);
        };
        // A present character the host never described is its error, not a share to drop.
        let mut progress = character.progress.ok_or(ExperienceError::MissingProgress(player))?;
        progress.experience = progress
            .experience
            .checked_add(gained)
            .filter(|&total| total <= MAXIMUM_EXPERIENCE)
            .ok_or(ExperienceError::ExperienceOverflow(player))?;
        let threshold = experience_to_leave(progress.level);
        // One level for each death; the excess is lost.
        let leveled = gained > 0 && progress.level < rules.maximum_level && progress.experience >= threshold;
        if leveled {
            progress.experience = threshold;
            progress.level += 1;
            let points = rules
                .points_at(&character.class, progress.level)
                .ok_or_else(|| ExperienceError::NoStatPoints(character.class.clone()))?;
            let balance = progress.unspent_stat_points;
            progress.unspent_stat_points = balance.checked_add(points).ok_or(ExperienceError::PointsOverflow {
                player,
                level: progress.level,
                balance,
                points,
            })?;
        }
        Ok(Some(Award {
            player,
            gained,
            progress,
            leveled,
        }))
    }
}

fn report(priced: &ExperienceGrant, award: &Award, facts: &mut Vec<Fact>) {
    let party = priced.mode == ShareMode::Party;
    // Alone, a share of nothing is silent and only the finisher hears the damage.
    if party || award.gained > 0 {
        let told = party || award.player == priced.finisher;
        facts.push(Fact::ExperienceGained {
            to: award.player,
            kill: priced.kill,
            monster: priced.monster,
            experience: award.gained,
            finishing_damage: if told { priced.finishing_damage } else { 0 },
        });
    }
    if award.leveled {
        facts.push(Fact::LeveledUp {
            to: award.player,
            level: award.progress.level,
            unspent_stat_points: award.progress.unspent_stat_points,
        });
    }
}
