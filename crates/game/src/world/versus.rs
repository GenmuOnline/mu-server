use super::viewport::Subject;
use super::{MonsterTarget, PlayerId, World};

/// An opponent, bound to the life the attack originally named.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    /// One life of a monster.
    Monster(MonsterTarget),
    /// One life of a player.
    Player(PlayerCombatTarget),
}

/// The life of a player that was named by an attack.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlayerCombatTarget {
    /// The player in the world.
    pub player: PlayerId,
    pub(super) life: u64,
}

impl World {
    /// Binds an object number on the current map to the life it names.
    pub fn target_at(&self, observer: PlayerId, number: u16) -> Option<Target> {
        if let Some(target) = self.monster_at(observer, number) {
            return Some(Target::Monster(target));
        }
        let map = self.maps.get(self.player_maps.get(observer)?)?;
        let view = &map.players.get(observer)?.view;
        view.entries().find_map(|subject| {
            let Subject::Player(player) = subject else {
                return None;
            };
            let target = map.players.get(player)?;
            (target.index == number && !target.fallen).then_some(Target::Player(PlayerCombatTarget {
                player,
                life: target.life,
            }))
        })
    }
}
