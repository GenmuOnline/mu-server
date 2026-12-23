use std::num::NonZeroU8;

use game::AttackReachRules;
use serde::Deserialize;

use super::missing;
use crate::{ContentError, Source};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AttackReachLayer {
    hand_tenths: Option<NonZeroU8>,
    spear_tenths: Option<NonZeroU8>,
    bow_tenths: Option<NonZeroU8>,
}

#[derive(Default)]
pub(super) struct AttackReachDraft {
    hand: Option<NonZeroU8>,
    spear: Option<NonZeroU8>,
    bow: Option<NonZeroU8>,
}

impl AttackReachDraft {
    pub(super) fn apply(&mut self, layer: AttackReachLayer) {
        self.hand = layer.hand_tenths.or(self.hand);
        self.spear = layer.spear_tenths.or(self.spear);
        self.bow = layer.bow_tenths.or(self.bow);
    }

    /// A world that declares nothing has no reach; a world that declares part of it is mistaken.
    pub(super) fn resolve(self, profile: &Source) -> Result<Option<AttackReachRules>, ContentError> {
        if self.hand.is_none() && self.spear.is_none() && self.bow.is_none() {
            return Ok(None);
        }
        let absent = |field| missing(profile, field);
        Ok(Some(AttackReachRules {
            hand: self.hand.ok_or_else(|| absent("attack_reach.hand_tenths"))?,
            spear: self.spear.ok_or_else(|| absent("attack_reach.spear_tenths"))?,
            bow: self.bow.ok_or_else(|| absent("attack_reach.bow_tenths"))?,
        }))
    }
}
