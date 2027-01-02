use std::collections::BTreeMap;
use std::sync::Arc;

use crate::engagement::Quarry;
use crate::{MonsterKind, ReputationEnforcement, ReputationService};

use super::viewport::Subject;
use super::{Cell, Fact, Map, PlayerId, World};

#[derive(Default)]
pub(super) struct Enforcement {
    rules: Option<Arc<ReputationEnforcement>>,
    pvp: bool,
    pub(super) quarries: BTreeMap<u16, PlayerId>,
}

impl World {
    /// Applies the reputation profile and whether PvP enables its enforcement.
    pub fn set_reputation_enforcement(&mut self, rules: Option<ReputationEnforcement>, pvp: bool) {
        let rules = rules.map(Arc::new);
        for map in self.maps.values_mut() {
            map.enforcement = Enforcement {
                rules: rules.clone(),
                pvp,
                quarries: BTreeMap::new(),
            };
        }
    }

    /// Whether the player's confirmed rank bars a service in this world.
    pub fn reputation_blocks(&self, player: PlayerId, service: ReputationService) -> bool {
        let Some(map) = self.player_maps.get(player).and_then(|number| self.maps.get(number)) else {
            return false;
        };
        let Some(rules) = map.enforcement.rules.as_ref().filter(|_| map.enforcement.pvp) else {
            return false;
        };
        let denied = match service {
            ReputationService::Shop => &rules.deny_shop,
            ReputationService::Vault => &rules.deny_vault,
            ReputationService::Travel => &rules.deny_travel,
        };
        self.reputation(player).is_some_and(|rank| denied.contains(&rank))
    }
}

impl Map {
    pub(super) fn guard(&self, key: u16, kind: &MonsterKind) -> Option<&ReputationEnforcement> {
        self.enforcement
            .rules
            .as_deref()
            .filter(|rules| !self.summons.contains_key(&key) && rules.guard_species.contains(&kind.key))
    }

    pub(super) fn lose_guard_view(&mut self, key: u16, player: PlayerId, local: Option<Cell>, facts: &mut Vec<Fact>) {
        let still_in_range = |at| self.in_range(Subject::Monster(key), at);
        if self.enforcement.quarries.get(&key) == Some(&player) && !local.is_some_and(still_in_range) {
            self.enforcement.quarries.remove(&key);
            self.stop_monster_route(key, facts);
        }
    }

    /// A local relocation rebuilds the viewport and may leave out previously admitted monsters.
    pub(super) fn check_relocated_guard_views(&mut self, player: PlayerId, facts: &mut Vec<Fact>) {
        let view = &self.players[player].view;
        let lost: Vec<_> = self
            .enforcement
            .quarries
            .iter()
            .filter_map(|(&key, &quarry)| (quarry == player && !view.contains(Subject::Monster(key))).then_some(key))
            .collect();
        for key in lost {
            self.lose_guard_view(key, player, None, facts);
        }
    }

    pub(super) fn guard_accepts(&self, key: u16, rules: &ReputationEnforcement, quarry: Quarry) -> bool {
        let Quarry::Player(player) = quarry else {
            return false;
        };
        self.enforcement.pvp
            && self.players.get(player).is_some_and(|player| {
                player.view.contains(Subject::Monster(key))
                    && self
                        .monsters
                        .get(&key)
                        .is_some_and(|monster| player.cell.within(monster.cell, self.rules.view_cells))
                    && !player.fallen
                    && !player.is_hidden()
                    && !self.rules.terrain.is_safe(player.cell)
                    && player
                        .reputation
                        .is_some_and(|rank| rules.guard_targets.contains(&rank))
            })
    }
}
