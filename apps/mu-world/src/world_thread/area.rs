//! An area skill's announcement and lists, from the request the world admits to the blows it resolves.

use std::time::Instant;

use game::recovery::Vitals;
use game::skills::SkillKey;
use game::{
    AreaBlow, AreaCast, AreaList, AreaOutcome, AttackJudges, Caster, Cell, Fact, MonsterTarget, PlayerId, World,
};
use tokio::sync::oneshot;

use super::arming::{Arming, unless_held, wears_a_bow};
use super::attack::{Actor, Struck, attacker, report, wearing_blow};
use super::cast::{caster, report_cast};

/// A number that names no monster, so a stale entry keeps its place in the list.
const NOBODY: u16 = u16::MAX;

/// What the client asks of an area skill.
pub enum AreaOrder {
    Announce {
        skill: Option<SkillKey>,
        cell: Cell,
        heading: u8,
    },
    Hits {
        skill: Option<SkillKey>,
        targets: Vec<u16>,
    },
}

/// An area skill as the session sends it.
pub struct AreaRequest {
    pub player: PlayerId,
    pub player_index: u16,
    pub order: AreaOrder,
    pub arming: Arming,
    /// When the session received it; the pace is measured on arrivals, not on turns.
    pub received: Instant,
}

/// A request waiting for its turn, its listed numbers already bound to the monster lives they named.
pub(super) struct QueuedArea {
    order: AreaOrder,
    arming: Arming,
    listed: Vec<Option<MonsterTarget>>,
    pub(super) received: Instant,
}

impl QueuedArea {
    pub(super) fn is_list(&self) -> bool {
        matches!(self.order, AreaOrder::Hits { .. })
    }

    pub(super) fn admit(world: &World, request: AreaRequest) -> Self {
        let listed = match &request.order {
            AreaOrder::Announce { .. } => Vec::new(),
            AreaOrder::Hits { targets, .. } => targets
                .iter()
                .map(|&number| world.monster_at(request.player, number))
                .collect(),
        };
        Self {
            order: request.order,
            arming: request.arming,
            listed,
            received: request.received,
        }
    }
}

/// The world decides what is cast and hit; a refusal tells the client nothing.
pub(super) fn resolve(world: &mut World, mut actor: Actor<'_>, queued: QueuedArea, facts: &mut Vec<Fact>) {
    let (Some(combat), Some(rules)) = (actor.combat, actor.attacks.rules.clone()) else {
        return;
    };
    // Lists paid with the last arrow still hit with what the full quiver gave.
    let attributes = match queued.order {
        AreaOrder::Hits { .. } => actor.attacks.loaded(actor.player, combat),
        AreaOrder::Announce { .. } => *combat.attributes(),
    };
    let attacker = attacker(combat.life(), &attributes, rules.reach);
    let vitals = actor.purse.unwrap_or_else(|| combat.vitals());
    let caster = caster((combat, vitals), &attacker, &rules, queued.arming.shot);
    let blows = match queued.order {
        AreaOrder::Announce {
            skill: Some(skill),
            cell,
            heading,
        } => {
            let cast = AreaCast {
                player: actor.player,
                skill: &skill,
                cell,
                heading,
                now: actor.now,
            };
            let turn = (queued.arming.held, queued.received);
            let Some(outcome) = announce(world, &mut actor, (cast, turn), &caster, facts) else {
                return;
            };
            *actor.paid = Some(paid(&outcome, caster.vitals));
            outcome.blows
        }
        AreaOrder::Hits {
            skill: Some(skill),
            targets,
        } => {
            let targets = still_named(world, actor.player, &targets, &queued.listed);
            let list = AreaList {
                player: actor.player,
                skill: &skill,
                targets: &targets,
                now: actor.now,
            };
            let result = world.area_hits(list, &caster, actor.dice, facts);
            result.inspect_err(report).unwrap_or_default()
        }
        AreaOrder::Announce { skill: None, .. } | AreaOrder::Hits { skill: None, .. } => return,
    };
    actor.struck.extend(blows.iter().filter_map(struck));
}

/// `None` when the announcement is refused or waits for its ammunition.
fn announce(
    world: &mut World,
    actor: &mut Actor<'_>,
    (cast, (held, received)): (AreaCast<'_>, (Option<oneshot::Sender<()>>, Instant)),
    caster: &Caster<'_>,
    facts: &mut Vec<Fact>,
) -> Option<AreaOutcome> {
    let speed = actor.attacks.rules.as_ref()?.speed;
    let worn = actor.combat?.attributes().attack_interval_speed;
    let mut paced = actor.attacks.paced(actor.player, speed, worn, received);
    let judges = AttackJudges {
        combatants: &(),
        dice: &mut *actor.dice,
        pace: &mut paced,
    };
    match held {
        Some(held) => unless_held(held, world.hold_area(cast, caster, judges, facts)),
        None => world
            .cast_area(cast, caster, judges, facts)
            .inspect_err(report_cast)
            .ok(),
    }
}

/// The ammunition is spent, so the held skill has its effect.
pub(super) fn release(world: &mut World, actor: Actor<'_>, facts: &mut Vec<Fact>) {
    let Some(combat) = actor.combat.filter(|combat| wears_a_bow(combat)) else {
        return;
    };
    let vitals = actor.purse.unwrap_or_else(|| combat.vitals());
    let result = world.release(actor.player, (vitals, actor.now), actor.dice, facts);
    let Some(released) = result.inspect_err(report_cast).ok().flatten() else {
        return;
    };
    *actor.paid = Some(Vitals {
        mana: released.mana,
        ag: released.ag,
        ..vitals
    });
    actor.struck.extend(released.blows.iter().filter_map(struck));
}

/// The numbers of a list, without those that no longer name the monster they did on arrival.
fn still_named(world: &World, player: PlayerId, numbers: &[u16], bound: &[Option<MonsterTarget>]) -> Vec<u16> {
    numbers
        .iter()
        .zip(bound)
        .map(|(&number, &bound)| {
            let same = bound.is_some() && world.monster_at(player, number) == bound;
            if same { number } else { NOBODY }
        })
        .collect()
}

fn paid(outcome: &AreaOutcome, before: Vitals) -> Vitals {
    Vitals {
        mana: outcome.mana,
        ag: outcome.ag,
        ..before
    }
}

fn struck(blow: &AreaBlow) -> Option<Struck> {
    wearing_blow(blow.attack).map(|()| Struck {
        defense: blow.defense,
        stroke: blow.stroke,
    })
}
