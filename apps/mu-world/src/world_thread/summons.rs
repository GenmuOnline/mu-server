//! An elf's summon as the thread drives it: the request, what is shown of it and the blows it lands.

use std::collections::BTreeMap;
use std::time::Instant;

use game::recovery::Vitals;
use game::skills::{SkillAction, SkillCatalog, SkillKey};
use game::{
    Caster, Fact, MonsterId, MonsterSighting, MonsterTarget, PlayerId, ShareMode, SummonBlow, SummonOrder,
    SummonOutcome, World,
};
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{SummonLife, SummonsAppear, SummonsAppearSummon};
use protocol::{Packet, TextEncoding};

use super::attack::{Actor, attacker};
use super::cast::CastRequest;
use super::{Client, Simulation, monsters};

const APPEAR_COUNT_LIMIT: usize = 255;

/// A summon skill waiting for its turn; it names no monster.
pub(super) struct QueuedSummon {
    skill: SkillKey,
    pub(super) received: Instant,
}

impl QueuedSummon {
    /// Only a request for a skill that brings a monster.
    pub(super) fn admit(skills: &SkillCatalog, request: &CastRequest) -> Option<Self> {
        let skill = request.skill.as_ref()?;
        matches!(skills.get(&skill.0)?.action, SkillAction::Summon { .. }).then(|| Self {
            skill: skill.clone(),
            received: request.received,
        })
    }
}

/// The world decides whether a monster arrives or leaves; only an arrival is paid.
pub(super) fn resolve(world: &mut World, actor: Actor<'_>, queued: QueuedSummon, facts: &mut Vec<Fact>) {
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
        skill: &queued.skill,
        now: actor.now,
    };
    let worn = attributes.attack_interval_speed;
    let mut paced = actor.attacks.paced(actor.player, speed, worn, queued.received);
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

impl Simulation {
    /// Lands each blow for its owner and returns what happened, deaths included.
    pub(super) fn land_summon_blows(&mut self, orders: Vec<(MonsterId, MonsterTarget)>) -> Vec<Fact> {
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
                // Parties do not exist yet, so every kill is divided by damage.
                mode: ShareMode::Individual,
                now: self.now,
            };
            self.world.summon_strike(blow, &mut self.dice, &mut facts);
        }
        self.send_facts(facts.clone(), None);
        facts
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
        Fact::MonstersAppeared { monsters, .. } => Some(appearances(monsters, world, clients, encoding)),
        _ => None,
    }
}

/// One view may admit wild monsters and summons together; each kind has its own message.
fn appearances(
    seen: &[MonsterSighting],
    world: &World,
    clients: &BTreeMap<PlayerId, Client>,
    encoding: TextEncoding,
) -> Vec<Result<Packet, WriteError>> {
    let mut wild = Vec::new();
    let mut summons = Vec::new();
    for sighting in seen {
        match world.summoner(sighting.monster) {
            Some(owner) => summons.extend(clients.get(&owner).map(|owner| record(sighting, &owner.name))),
            // A summon that left after this fact was written is gone from the world.
            None if world.monster_kind(sighting.monster).is_some() => wild.push(*sighting),
            None => {}
        }
    }
    let mut packets = monsters::appearances(&wild);
    packets.extend(summons.chunks(APPEAR_COUNT_LIMIT).map(|chunk| {
        SummonsAppear {
            summons: chunk.to_vec(),
        }
        .write(encoding)
    }));
    packets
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
