use crate::skills::SkillKey;
use std::collections::BTreeMap;
use std::ops::Range;

use crate::{Cell, ClassKey, Direction, GroundIdentity, Hit, PlayerId};

/// Controls when visibility is updated for scheduled steps with the same deadline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisibilityUpdate {
    /// Reports visibility changes once all steps due at the same time have been applied.
    Simultaneous,
    /// Reports visibility changes after each step in scheduler order.
    Sequential,
}

/// The public state of a player who has come into view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Sighting {
    /// Visible player's identity.
    pub player: PlayerId,
    /// Visible player's name.
    pub name: String,
    /// Visible player's class.
    pub class: ClassKey,
    /// Current position.
    pub cell: Cell,
    /// End of the current walk, or the current position when standing.
    pub target: Cell,
    /// Current facing.
    pub facing: Direction,
}

/// A confirmed ground placement visible to a player.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GroundSighting {
    /// Map-local wire key.
    pub key: u16,
    /// Ground cell.
    pub cell: Cell,
    /// Stable item identity supplied by the caller.
    pub item: GroundIdentity,
}

/// Target of a shown skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastTarget {
    /// A monster, whose object number is the same for everyone.
    Monster(u16),
    /// A player, whom each recipient may know by a different object number.
    Player(PlayerId),
}

/// A movement or visibility change addressed to a player.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Fact {
    /// A monster in the recipient's view swung at somebody.
    MonsterAttacked {
        /// Recipient of the change.
        to: PlayerId,
        /// Object number of the attacking monster.
        key: u16,
        /// Which monster it is, as the data numbers them.
        number: u16,
        /// Map it swings on.
        map: crate::MapNumber,
        /// Direction the monster swings in.
        facing: Direction,
        /// Cell it stands on, given with its first swing after a march so clients can stop it there.
        align_at: Option<Cell>,
    },
    /// A monster's blow is due. It addresses no player: the game resolves it with `World::monster_strike`.
    MonsterStrike {
        /// Attacking monster.
        monster: crate::MonsterId,
        /// Player it swung at.
        player: PlayerId,
    },
    /// A monster's blow landed or missed; the game takes the damage from the recipient's life.
    PlayerDamaged {
        /// The victim.
        to: PlayerId,
        /// How the blow ended.
        hit: Hit,
    },
    /// A player attack resolved and awaits settlement on the named life.
    PlayerBlow {
        /// The player who gets credit for the blow.
        attacker: PlayerId,
        /// The life that was attacked.
        target: crate::PlayerCombatTarget,
        /// Object number shown to the attacker.
        index: u16,
        /// Attacker’s physical damage minimum for armor wear.
        attacker_min_damage: u32,
        /// Result before the host applies the life change.
        hit: Hit,
    },
    /// A player in view swung at something.
    Attacked {
        /// Recipient of the change.
        to: PlayerId,
        /// Attacking player.
        who: PlayerId,
        /// Direction the attacker turned to.
        facing: Direction,
        /// Animation the client asked for.
        action: u8,
    },
    /// A player in view used a skill on a monster or a player; also told to the caster.
    SkillCast {
        /// Recipient of the change.
        to: PlayerId,
        /// Casting player.
        who: PlayerId,
        /// The skill shown, which an equipment's spell may have put in place of the one asked for.
        skill: SkillKey,
        /// Who the skill was used on.
        target: CastTarget,
        /// Off only when a resistance or a running state stopped its effect; a miss leaves it on.
        succeeded: bool,
    },
    /// A player in view announced an area skill on a cell; also told to the caster.
    AreaSkillCast {
        /// Recipient of the change.
        to: PlayerId,
        /// Casting player.
        who: PlayerId,
        /// Skill announced.
        skill: SkillKey,
        /// Announced cell.
        cell: Cell,
        /// Direction byte of the announcement, shown unchanged.
        heading: u8,
    },
    /// The outcome of the recipient's own swing on a monster that survived it.
    AttackResult {
        /// The attacker.
        to: PlayerId,
        /// Object number of the target.
        target: u16,
        /// How the swing ended.
        hit: Hit,
    },
    /// A monster in view has set off towards a cell.
    MonsterWalking {
        /// Recipient of the update.
        to: PlayerId,
        /// Object number of the monster.
        key: u16,
        /// Destination of the walk.
        target: Cell,
        /// Facing on arrival.
        facing: Direction,
    },
    /// Monsters newly admitted to the recipient's view.
    MonstersAppeared {
        /// Recipient of the change.
        to: PlayerId,
        /// Admitted monsters in object number order.
        monsters: Vec<crate::MonsterSighting>,
    },
    /// A monster died. It addresses no player: the game resolves its rewards.
    MonsterKilled(crate::Kill),
    /// A positive player blow against a summon counts as aggression toward its owner.
    SummonAggression {
        /// The player who landed the blow.
        attacker: PlayerId,
        /// The player whose summon was hit.
        owner: PlayerId,
    },
    /// A player killed a foreign summon without a monster reward.
    SummonKilled {
        /// The player who landed the killing blow.
        attacker: PlayerId,
        /// The number used to look up the recovery level when it is due.
        index: u16,
        /// The creature's level when it died, for reputation.
        level: u16,
    },
    /// A monster in the recipient's view died.
    MonsterDied {
        /// Recipient of the change.
        to: PlayerId,
        /// Object number of the dead monster.
        key: u16,
    },
    /// Monsters that left the recipient's view.
    MonstersDisappeared {
        /// Recipient of the change.
        to: PlayerId,
        /// Object numbers to remove.
        keys: Vec<u16>,
    },
    /// Stationary NPCs entered the recipient's view.
    NpcsAppeared {
        /// Recipient of the change.
        to: PlayerId,
        /// Object indexes of NPCs.
        npcs: Vec<u16>,
    },
    /// A stationary NPC left interaction range during movement.
    NpcRangeLost {
        /// Recipient of the change.
        to: PlayerId,
        /// Object indexes that are no longer reachable.
        keys: Vec<u16>,
    },
    /// Stationary NPCs left the recipient's view.
    NpcsDisappeared {
        /// Recipient of the change.
        to: PlayerId,
        /// Object indexes of NPCs.
        keys: Vec<u16>,
    },
    /// Ground placements have entered the recipient's viewport.
    GroundAppeared {
        /// Recipient of the sightings.
        to: PlayerId,
        /// Confirmed placements.
        items: Vec<GroundSighting>,
        /// The items were just dropped.
        new: bool,
    },
    /// Ground placements have left the recipient's viewport.
    GroundDisappeared {
        /// Recipient of the change.
        to: PlayerId,
        /// Map-local keys.
        keys: Vec<u16>,
    },
    /// Players have come into view.
    Appeared {
        /// Recipient of the sightings.
        to: PlayerId,
        /// Players newly visible to the recipient.
        who: Vec<Sighting>,
    },
    /// Players have left view.
    Disappeared {
        /// Recipient of the change.
        to: PlayerId,
        /// Players no longer visible to the recipient.
        who: Vec<PlayerId>,
    },
    /// A visible player has started a walk, turned, or stopped.
    Walking {
        /// Recipient of the update.
        to: PlayerId,
        /// Player whose movement changed.
        who: PlayerId,
        /// Destination of the walk, or the current cell when stopped.
        target: Cell,
        /// Facing to display.
        facing: Direction,
    },
    /// A standing player has changed facing without moving.
    Turned {
        /// Observer of the player.
        to: PlayerId,
        /// Player whose facing changed.
        who: PlayerId,
        /// Facing to display.
        facing: Direction,
    },
    /// The recipient earned experience from a death.
    ExperienceGained {
        /// Recipient of the experience.
        to: PlayerId,
        /// The death that paid it.
        kill: crate::KillId,
        /// Object number the monster had.
        monster: u16,
        /// Amount added to the character.
        experience: u64,
        /// Damage of the last blow, as this recipient is told it.
        finishing_damage: u32,
    },
    /// A death closed for waiting too long, told once whether a pulse, a blow or a late answer noticed it.
    ExperienceExpired(crate::KillId),
    /// The recipient reached a new level; the host has to refill life and mana.
    LeveledUp {
        /// The character who leveled.
        to: PlayerId,
        /// Level reached.
        level: u16,
        /// Free points after adding the ones of this level.
        unspent_stat_points: u16,
    },
    /// A walk was rejected.
    WalkRefused {
        /// Player who requested the walk.
        player: PlayerId,
        /// Their authoritative position.
        at: Cell,
    },
    /// Life left of the player's summon, in percent; zero means there is none any more.
    SummonLife {
        /// The owner.
        to: PlayerId,
        /// From 0 to 100.
        percent: u8,
    },
    /// A summon is ready to hit the player its owner targeted.
    SummonPlayerStrike {
        /// The striking summon.
        summon: crate::MonsterId,
        /// The life the owner targeted.
        target: crate::PlayerCombatTarget,
    },
    /// A summon ordered a blow, for the caller to land with what its owner is now.
    SummonStrike {
        /// The striking summon.
        summon: crate::MonsterId,
        /// The struck monster.
        target: crate::MonsterTarget,
    },
}

#[derive(Default)]
pub(crate) struct Grid<K> {
    rows: BTreeMap<u8, Vec<(u8, K)>>,
}

impl<K: Copy + Ord> Grid<K> {
    pub(crate) fn insert(&mut self, cell: Cell, player: K) {
        let row = self.rows.entry(cell.y).or_default();
        let entry = (cell.x, player);
        let index = row.partition_point(|&other| other < entry);
        row.insert(index, entry);
    }

    pub(crate) fn remove(&mut self, cell: Cell, player: K) {
        if let Some(row) = self.rows.get_mut(&cell.y)
            && let Ok(index) = row.binary_search(&(cell.x, player))
        {
            row.remove(index);
            if row.is_empty() {
                self.rows.remove(&cell.y);
            }
        }
    }

    pub(crate) fn in_view(&self, center: Cell, radius: u8) -> impl Iterator<Item = K> {
        self.candidates(center, radius, None).map(|(player, _)| player)
    }

    pub(crate) fn near_boundary(&self, center: Cell, radius: u8, displacement: u8) -> impl Iterator<Item = (K, Cell)> {
        self.candidates(
            center,
            radius.saturating_add(displacement),
            radius.checked_sub(displacement),
        )
    }

    fn candidates(&self, center: Cell, outer: u8, inner: Option<u8>) -> impl Iterator<Item = (K, Cell)> {
        self.rows
            .range(center.y.saturating_sub(outer)..=center.y.saturating_add(outer))
            .flat_map(move |(&y, row)| {
                let slice = &row[columns(row, center.x, outer)];
                let skip = inner
                    .filter(|&radius| center.y.abs_diff(y) <= radius)
                    .map_or(0..0, |radius| columns(slice, center.x, radius));
                slice[..skip.start]
                    .iter()
                    .chain(&slice[skip.end..])
                    .map(move |&(x, player)| (player, Cell { x, y }))
            })
    }
}

fn columns<K>(row: &[(u8, K)], center: u8, radius: u8) -> Range<usize> {
    let first = row.partition_point(|&(x, _)| x < center.saturating_sub(radius));
    let end = row.partition_point(|&(x, _)| x <= center.saturating_add(radius));
    first..end
}
