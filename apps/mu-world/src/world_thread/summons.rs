//! An elf's summon as the thread drives it: the request, what is shown of it and the blows it lands.

use game::PlayerCombatTarget;

use std::collections::BTreeMap;
use std::time::Instant;

use game::recovery::Vitals;
use game::skills::{SkillAction, SkillKey};
use game::{
    Caster, Fact, MonsterId, MonsterSighting, MonsterTarget, PlayerId, ShareMode, SummonBlow, SummonOrder,
    SummonOutcome, World,
};
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{SummonLife, SummonsAppear, SummonsAppearSummon};
use protocol::{Packet, TextEncoding};
use tracing::warn;

use super::attack::{Actor, attacker};
use super::{Client, Moved, Simulation, experience, monsters};
use crate::profile::name_fits;

const APPEAR_COUNT_LIMIT: usize = 255;

pub(super) fn brings_monster(actor: &Actor<'_>, skill: &SkillKey) -> bool {
    let kind = actor
        .attacks
        .rules
        .as_ref()
        .and_then(|rules| rules.skills.get(&skill.0));
    kind.is_some_and(|kind| matches!(kind.action, SkillAction::Summon { .. }))
}

/// The world decides whether a monster arrives or leaves; only an arrival is paid.
pub(super) fn resolve(
    world: &mut World,
    actor: Actor<'_>,
    (skill, received): (&SkillKey, Instant),
    facts: &mut Vec<Fact>,
) {
    let (Some(combat), Some(rules)) = (actor.combat, &actor.attacks.rules) else {
        return;
    };
    let (speed, reach, skills, limits) = (rules.speed, rules.reach, rules.skills.clone(), rules.area_skills);
    let attributes = *combat.attributes();
    let attacker = attacker(combat.life(), &attributes, reach);
    let caster = Caster {
        attacker: &attacker,
        wizardry: combat.wizardry(),
        energy: attributes.energy,
        vitals: actor.purse.unwrap_or_else(|| combat.vitals()),
        book: combat.skills(),
        skills: &skills,
        limits,
        shot: Ok(None),
    };
    let order = SummonOrder {
        player: actor.player,
        skill,
        now: actor.now,
    };
    let worn = attributes.attack_interval_speed;
    let mut paced = actor.attacks.paced(actor.player, speed, worn, received);
    match world.summon(order, &caster, &mut paced, facts) {
        Ok(SummonOutcome::Arrived { mana, ag, .. }) => {
            *actor.paid = Some(Vitals {
                mana,
                ag,
                ..caster.vitals
            });
        }
        Ok(SummonOutcome::Dismissed) => {}
        Err(refusal) => tracing::debug!(%refusal, "summon refused"),
    }
}

/// The blows the summons ordered in this pulse.
pub(super) fn blows_in(facts: &[Fact]) -> Vec<(MonsterId, MonsterTarget)> {
    facts
        .iter()
        .filter_map(|fact| match *fact {
            Fact::SummonStrike { summon, target } => Some((summon, target)),
            _ => None,
        })
        .collect()
}

pub(super) fn player_blows_in(facts: &[Fact]) -> Vec<(MonsterId, PlayerCombatTarget)> {
    facts
        .iter()
        .filter_map(|fact| match *fact {
            Fact::SummonPlayerStrike { summon, target } => Some((summon, target)),
            _ => None,
        })
        .collect()
}

impl Simulation {
    pub(super) fn land_summon_player_blows(&mut self, orders: Vec<(MonsterId, PlayerCombatTarget)>) {
        for (summon, target) in orders {
            let Some(level) = self.world.summoner(summon).and_then(|owner| self.level_of(owner)) else {
                continue;
            };
            let combatants = super::versus::Fighters::new(&self.clients, self.parties.as_ref());
            if let Some(minimum) = self.world.monster_min_damage(summon)
                && let Some((owner, index, hit)) =
                    self.world
                        .summon_player_strike((summon, target), (level, &combatants), &mut self.dice)
            {
                self.land_player_blow(
                    (owner, index, minimum),
                    target.player,
                    hit,
                    super::versus::BlowOrigin::Summon,
                );
            }
        }
    }

    /// Takes the owner's summon out at once: a return before the next pulse would keep it.
    pub(super) fn retire_summon(&mut self, owner: PlayerId) {
        let mut facts = Vec::new();
        self.world.dismiss(owner, &mut facts);
        self.send_facts(facts, None);
    }

    /// Lands each blow for its owner; the deaths start what this turn's movements add to.
    pub(super) fn land_summon_blows(&mut self, orders: Vec<(MonsterId, MonsterTarget)>) -> Moved {
        let mut facts = Vec::new();
        for (summon, target) in orders {
            let owner = self.world.summoner(summon);
            let Some(level) = owner.and_then(|owner| self.level_of(owner)) else {
                continue;
            };
            let blow = SummonBlow {
                summon,
                target,
                level,
                // Provisional: the division is decided when the death is confirmed.
                mode: ShareMode::Individual,
                now: self.now,
            };
            self.world.summon_strike(blow, &mut self.dice, &mut facts);
        }
        let mut felled = Moved::default();
        felled.deaths.extend(self.confirm_deaths(experience::kills_in(&facts)));
        felled.expired.extend(experience::expired_in(&facts));
        self.send_facts(facts, None);
        felled
    }
}

/// What differs for a summon: its life, told to its owner, and how it appears.
pub(super) fn packets(
    fact: &Fact,
    world: &World,
    clients: &BTreeMap<PlayerId, Client>,
    encoding: TextEncoding,
) -> Option<Vec<Result<Packet, WriteError>>> {
    match fact {
        Fact::SummonLife { percent, .. } => Some(vec![SummonLife { percent: *percent }.write()]),
        // A view of wild monsters alone takes the ordinary route.
        Fact::MonstersAppeared { monsters, to } if !monsters.iter().all(|seen| is_wild(world, seen)) => {
            Some(appearances(monsters, world, clients, (*to, encoding)))
        }
        _ => None,
    }
}

/// A summon that left after the fact was written is neither: the world no longer has it.
fn is_wild(world: &World, seen: &MonsterSighting) -> bool {
    world.summoner(seen.monster).is_none() && world.monster_kind(seen.monster).is_some()
}

/// One view may admit wild monsters and summons together; each kind has its own message.
fn appearances(
    seen: &[MonsterSighting],
    world: &World,
    clients: &BTreeMap<PlayerId, Client>,
    (to, encoding): (PlayerId, TextEncoding),
) -> Vec<Result<Packet, WriteError>> {
    let mut wild = Vec::new();
    let mut owned = Vec::new();
    for sighting in seen {
        match world.summoner(sighting.monster) {
            Some(owner) if owner != to && world.is_hidden(owner) => owned.push((*sighting, "")),
            Some(owner) => owned.extend(clients.get(&owner).map(|owner| (*sighting, owner.name.as_str()))),
            None if is_wild(world, sighting) => wild.push(*sighting),
            None => {}
        }
    }
    let mut packets = monsters::appearances(&wild);
    packets.extend(summon_appearances(&owned, encoding));
    packets
}

/// An owner whose name cannot be sent hides their own summon and no other.
fn summon_appearances(owned: &[(MonsterSighting, &str)], encoding: TextEncoding) -> Vec<Result<Packet, WriteError>> {
    let records: Vec<_> = owned
        .iter()
        .filter(|(_, owner)| sendable(owner, encoding))
        .map(|(summon, owner)| record(summon, owner))
        .collect();
    records
        .chunks(APPEAR_COUNT_LIMIT)
        .map(|chunk| {
            SummonsAppear {
                summons: chunk.to_vec(),
            }
            .write(encoding)
        })
        .collect()
}

fn sendable(owner: &str, encoding: TextEncoding) -> bool {
    let fits = owner.is_empty() || name_fits(owner, encoding);
    if !fits {
        warn!(%encoding, "cannot show a summon whose owner's name cannot be sent");
    }
    fits
}

fn record(summon: &MonsterSighting, owner: &str) -> SummonsAppearSummon {
    SummonsAppearSummon {
        key: monsters::wire_key(summon),
        class: summon.number,
        effects: 0,
        x: summon.cell.x,
        y: summon.cell.y,
        target_x: summon.target.x,
        target_y: summon.target.y,
        facing_and_pk: summon.facing << 4,
        owner: owner.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use game::Cell;

    use super::*;

    fn summon(index: u16) -> MonsterSighting {
        MonsterSighting {
            monster: MonsterId::default(),
            index,
            number: 26,
            cell: Cell { x: 1, y: 2 },
            target: Cell { x: 1, y: 2 },
            facing: 2,
            newborn: false,
        }
    }

    #[test]
    fn an_owner_whose_name_cannot_be_sent_hides_only_their_own_summon() {
        let owned = [(summon(7), "\u{410}\u{43d}\u{44f}"), (summon(8), "Hero")];

        let packets: Vec<_> = summon_appearances(&owned, TextEncoding::Windows1252)
            .into_iter()
            .map(|packet| packet.expect("a writable appearance"))
            .collect();

        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].as_bytes()[4..7], [1, 0, 8]);
    }
}
