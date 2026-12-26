use std::time::{Duration, Instant};

use game::party::PartyRules;
use serde::Deserialize;
use toml::Spanned;

use super::missing;
use crate::{ContentError, Source};

// The party window of the client has no more places.
const CLIENT_PLACES: u8 = 5;

/// One layer of `[party]`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PartyLayer {
    max_members: Option<Spanned<u8>>,
    max_level_difference: Option<u16>,
    invitation_seconds: Option<Spanned<u64>>,
}

#[derive(Default)]
pub(super) struct PartyDraft {
    members: Option<u8>,
    level_difference: Option<u16>,
    invitation: Option<Duration>,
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
        Ok(())
    }

    /// A world that declares nothing has no parties; a world that declares part of the rules is mistaken.
    pub(super) fn resolve(self, profile: &Source) -> Result<Option<PartyRules>, ContentError> {
        if self.members.is_none() && self.level_difference.is_none() && self.invitation.is_none() {
            return Ok(None);
        }
        let absent = |field| missing(profile, field);
        let members = self.members.ok_or_else(|| absent("party.max_members"))?;
        let level_difference = self
            .level_difference
            .ok_or_else(|| absent("party.max_level_difference"))?;
        let invitation = self.invitation.ok_or_else(|| absent("party.invitation_seconds"))?;
        PartyRules::new(members, level_difference, invitation)
            .map(Some)
            .map_err(|error| ContentError::unlocated(&profile.path, format!("party: {error}")))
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
