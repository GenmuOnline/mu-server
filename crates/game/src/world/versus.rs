use super::viewport::Subject;
use super::{AttackRefusal, MonsterTarget, PlayerId, SummonTarget, World};
use crate::{Cell, Defender, Fact, Hit, MapNumber, VersusRules};

/// An opponent, bound to the life the attack originally named.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    /// One life of a monster.
    Monster(MonsterTarget),
    /// One life of a summon, with its original owner.
    Summon(SummonTarget),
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
    /// Installs the reputation confirmed by the host.
    pub fn set_reputation(&mut self, player: PlayerId, rank: crate::Reputation) {
        if let Some(player) = self.player_mut(player) {
            player.reputation = Some(rank);
        }
    }

    /// The rank to show in appearances.
    pub fn reputation(&self, player: PlayerId) -> Option<crate::Reputation> {
        self.maps
            .get(self.player_maps.get(player)?)?
            .players
            .get(player)?
            .reputation
    }

    /// Binds an object number on the current map to the life it names.
    pub fn target_at(&self, observer: PlayerId, number: u16) -> Option<Target> {
        let map = self.maps.get(self.player_maps.get(observer)?)?;
        let view = &map.players.get(observer)?.view;
        if let Some(life) = self.monster_at(observer, number) {
            let Some(owner) = self.summoner(life.monster) else {
                return Some(Target::Monster(life));
            };
            return view
                .contains(Subject::Monster(number))
                .then_some(Target::Summon(SummonTarget { life, owner }));
        }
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

/// The values a player opposes to damage, read at resolution.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlayerDefense {
    /// Effective character level.
    pub level: u16,
    /// Dodge, defense and resistances.
    pub defender: Defender,
    /// The percentage of damage removed by the player's equipment.
    pub reduction: u32,
}

/// The current player data the host lends for one attack.
pub trait Combatants {
    /// Defense of a living character who can still be hit.
    fn defense(&self, player: PlayerId) -> Option<PlayerDefense>;

    /// Whether the two players currently share a party.
    fn same_party(&self, attacker: PlayerId, target: PlayerId) -> bool;
}

impl Combatants for () {
    fn defense(&self, _: PlayerId) -> Option<PlayerDefense> {
        None
    }

    fn same_party(&self, _: PlayerId, _: PlayerId) -> bool {
        false
    }
}

impl World {
    /// Whether this world admits combat between players.
    pub fn pvp_enabled(&self) -> bool {
        self.versus.is_some()
    }

    /// Installs the rules of an enabled world, or disables player combat.
    pub fn set_versus_rules(&mut self, rules: Option<VersusRules>) {
        self.versus = rules;
    }

    pub(super) fn can_fight(&self, player: PlayerId) -> bool {
        self.player_maps
            .get(player)
            .and_then(|at| self.maps.get(at))
            .and_then(|map| map.players.get(player))
            .is_some_and(|player| player.connected && !player.fallen)
    }

    /// Checks the bound life and both ends of the attack before reading the combatants.
    pub(super) fn visible_opponent(
        &self,
        attacker: PlayerId,
        target: PlayerCombatTarget,
    ) -> Result<(MapNumber, u16, Cell), AttackRefusal> {
        let &at = self.player_maps.get(target.player).ok_or(AttackRefusal::TargetDead)?;
        let map = self.maps.get(&at).ok_or(AttackRefusal::TargetDead)?;
        let victim = map.players.get(target.player).ok_or(AttackRefusal::TargetDead)?;
        if victim.fallen || victim.life != target.life {
            return Err(AttackRefusal::TargetDead);
        }
        let player = map.players.get(attacker).ok_or(AttackRefusal::OutOfView)?;
        if !player.view.contains(Subject::Player(target.player)) {
            return Err(AttackRefusal::OutOfView);
        }
        if map.rules.terrain.is_safe(player.cell) || map.rules.terrain.is_safe(victim.cell) {
            return Err(AttackRefusal::SafeZone);
        }
        Ok((at, victim.index, victim.cell))
    }

    pub(super) fn opponent_defense(
        &self,
        (attacker, level): (PlayerId, u16),
        target: PlayerCombatTarget,
        combatants: &dyn Combatants,
    ) -> Result<PlayerDefense, AttackRefusal> {
        let rules = self.versus.ok_or(AttackRefusal::PvpDisabled)?;
        let defense = combatants.defense(target.player).ok_or(AttackRefusal::TargetDead)?;
        self.check_pvp_levels((attacker, level), (target.player, defense.level), (rules, combatants))?;
        Ok(defense)
    }

    pub(super) fn check_pvp_levels(
        &self,
        (attacker, level): (PlayerId, u16),
        (target, target_level): (PlayerId, u16),
        (rules, combatants): (VersusRules, &dyn Combatants),
    ) -> Result<(), AttackRefusal> {
        let level = self.progress(attacker).map_or(level, |progress| progress.level);
        if level.min(target_level) < rules.minimum_level.get() {
            return Err(AttackRefusal::LevelTooLow);
        }
        if combatants.same_party(attacker, target) {
            return Err(AttackRefusal::SameParty);
        }
        Ok(())
    }
}

pub(super) fn player_blow(
    (attacker, attacker_min_damage): (PlayerId, u32),
    target: PlayerCombatTarget,
    index: u16,
    hit: Hit,
    facts: &mut Vec<Fact>,
) {
    facts.push(Fact::PlayerBlow {
        attacker,
        attacker_min_damage,
        target,
        index,
        hit,
    });
}
