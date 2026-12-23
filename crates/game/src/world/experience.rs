//! Experience reaching the characters in the world, and the levels it brings.

use super::{PlayerId, World};
use crate::experience::{ExperienceError, ExperienceGrant, MAXIMUM_EXPERIENCE, Progress, Share};
use crate::{Fact, KillId, ProgressionRules, ShareMode, experience_to_leave};

/// The state a recipient will have once every share is known to fit.
struct Change {
    player: PlayerId,
    gained: u64,
    progress: Progress,
    levelled: bool,
}

impl World {
    /// Sets the levelling rules; only deaths confirmed afterwards await experience.
    pub fn set_progression_rules(&mut self, rules: ProgressionRules) {
        self.progression = Some(rules);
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

    /// Gives up the experience of a death; `false` when it was not awaiting any.
    pub fn close_experience(&mut self, kill: KillId) -> bool {
        self.awaiting_experience.remove(&kill)
    }

    /// Resolves a death once: every recipient still present receives their share, or nobody does.
    pub fn apply_experience(&mut self, grant: ExperienceGrant, facts: &mut Vec<Fact>) -> Result<(), ExperienceError> {
        if !self.awaiting_experience.remove(&grant.kill) {
            return Err(ExperienceError::NotAwaited(grant.kill));
        }
        let mut changes = Vec::with_capacity(grant.shares.len());
        for &share in &grant.shares {
            changes.extend(self.change(share)?);
        }
        for change in changes {
            self.set_progress(change.player, change.progress);
            report(&grant, &change, facts);
        }
        Ok(())
    }

    /// `None` for a recipient who has left.
    fn change(&self, share: Share) -> Result<Option<Change>, ExperienceError> {
        let Share {
            player,
            experience: gained,
        } = share;
        let Some(rules) = &self.progression else {
            return Ok(None);
        };
        let Some(map) = self.player_maps.get(player).and_then(|number| self.maps.get(number)) else {
            return Ok(None);
        };
        let Some(character) = map.players.get(player) else {
            return Ok(None);
        };
        let Some(mut progress) = character.progress else {
            return Ok(None);
        };
        progress.experience = progress
            .experience
            .checked_add(gained)
            .filter(|&total| total <= MAXIMUM_EXPERIENCE)
            .ok_or(ExperienceError::ExperienceOverflow(player))?;
        let threshold = experience_to_leave(progress.level);
        // One level for each death; the excess is lost.
        let levelled = gained > 0 && progress.level < rules.maximum_level && progress.experience >= threshold;
        if levelled {
            progress.experience = threshold;
            progress.level += 1;
            let points = rules
                .points_at(&character.class, progress.level)
                .ok_or_else(|| ExperienceError::NoStatPoints(character.class.clone()))?;
            progress.unspent_stat_points = progress
                .unspent_stat_points
                .checked_add(points)
                .ok_or(ExperienceError::PointsOverflow(player))?;
        }
        Ok(Some(Change {
            player,
            gained,
            progress,
            levelled,
        }))
    }
}

fn report(grant: &ExperienceGrant, change: &Change, facts: &mut Vec<Fact>) {
    let party = grant.mode == ShareMode::Party;
    // Alone, a share of nothing is silent and only the finisher hears the damage.
    if party || change.gained > 0 {
        let told = party || change.player == grant.finisher;
        facts.push(Fact::ExperienceGained {
            to: change.player,
            kill: grant.kill,
            monster: grant.monster,
            experience: change.gained,
            finishing_damage: if told { grant.finishing_damage } else { 0 },
        });
    }
    if change.levelled {
        facts.push(Fact::LeveledUp {
            to: change.player,
            level: change.progress.level,
            unspent_stat_points: change.progress.unspent_stat_points,
        });
    }
}
