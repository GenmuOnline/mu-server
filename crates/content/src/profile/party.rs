use std::time::{Duration, Instant};

use game::party::PartyRules;
use serde::Deserialize;
use toml::Spanned;

use super::missing;
use crate::{ContentError, Source};

// The party window of the client has no more places.
const CLIENT_PLACES: u8 = 5;
// Profiles written before these values existed keep what the game always did.
const USUAL_LIFE_INTERVAL: Duration = Duration::from_millis(1000);
const USUAL_EXPERIENCE_RANGE: u8 = 10;

/// One layer of `[party]`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PartyLayer {
    max_members: Option<Spanned<u8>>,
    max_level_difference: Option<u16>,
    invitation_seconds: Option<Spanned<u64>>,
    life_interval_milliseconds: Option<Spanned<u64>>,
    experience_range: Option<Spanned<u8>>,
}

#[derive(Default)]
pub(super) struct PartyDraft {
    members: Option<u8>,
    level_difference: Option<u16>,
    invitation: Option<Duration>,
    life_interval: Option<Duration>,
    experience_range: Option<u8>,
}

impl PartyDraft {
    pub(super) fn apply(&mut self, source: &Source, layer: PartyLayer) -> Result<(), ContentError> {
        if let Some(members) = layer.max_members {
            self.members = Some(checked_members(source, &members)?);
        }
        self.level_difference = layer.max_level_difference.or(self.level_difference);
        if let Some(seconds) = layer.invitation_seconds {
            self.invitation = Some(checked_invitation(source, &seconds)?);
        }
        if let Some(milliseconds) = layer.life_interval_milliseconds {
            self.life_interval = Some(checked_life_interval(source, &milliseconds)?);
        }
        if let Some(cells) = layer.experience_range {
            self.experience_range = Some(checked_range(source, &cells)?);
        }
        Ok(())
    }

    /// A world that declares nothing has no parties; a world that declares part of the rules is mistaken.
    pub(super) fn resolve(self, profile: &Source) -> Result<Option<PartyRules>, ContentError> {
        if self.is_undeclared() {
            return Ok(None);
        }
        let absent = |field| missing(profile, field);
        let members = self.members.ok_or_else(|| absent("party.max_members"))?;
        let level_difference = self
            .level_difference
            .ok_or_else(|| absent("party.max_level_difference"))?;
        let invitation = self.invitation.ok_or_else(|| absent("party.invitation_seconds"))?;
        let life_interval = self.life_interval.unwrap_or(USUAL_LIFE_INTERVAL);
        let experience_range = self.experience_range.unwrap_or(USUAL_EXPERIENCE_RANGE);
        PartyRules::new(members, level_difference, invitation, life_interval, experience_range)
            .map(Some)
            .map_err(|error| ContentError::unlocated(&profile.path, format!("party: {error}")))
    }

    fn is_undeclared(&self) -> bool {
        let required = self.members.is_none() && self.level_difference.is_none() && self.invitation.is_none();
        required && self.life_interval.is_none() && self.experience_range.is_none()
    }
}

fn checked_members(source: &Source, value: &Spanned<u8>) -> Result<u8, ContentError> {
    let members = *value.get_ref();
    let wrong = |limit: String| source.wrong(value, format!("party.max_members must be {limit}, got {members}"));
    if members < 2 {
        return Err(wrong("at least 2".to_owned()));
    }
    if members > CLIENT_PLACES {
        return Err(wrong(format!("at most {CLIENT_PLACES}, the places of the client")));
    }
    Ok(members)
}

fn checked_invitation(source: &Source, value: &Spanned<u64>) -> Result<Duration, ContentError> {
    let wrong = |reason: &str| source.wrong(value, format!("party.invitation_seconds {reason}"));
    let timeout = Duration::from_secs(*value.get_ref());
    if timeout.is_zero() {
        return Err(wrong("must be positive"));
    }
    // Same headroom as the loot periods: twice the delay must fit in the clock.
    match Instant::now().checked_add(timeout.saturating_mul(2)) {
        Some(_) => Ok(timeout),
        None => Err(wrong("exceeds the clock's supported duration")),
    }
}

fn checked_life_interval(source: &Source, value: &Spanned<u64>) -> Result<Duration, ContentError> {
    let interval = Duration::from_millis(*value.get_ref());
    if interval.is_zero() {
        return Err(source.wrong(value, "party.life_interval_milliseconds must be positive".to_owned()));
    }
    Ok(interval)
}

fn checked_range(source: &Source, value: &Spanned<u8>) -> Result<u8, ContentError> {
    match *value.get_ref() {
        0 => Err(source.wrong(value, "party.experience_range must be positive".to_owned())),
        cells => Ok(cells),
    }
}
