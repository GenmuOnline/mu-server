//! A skill cast on one target, from the request the world admits to what it costs.

use std::time::Instant;

use game::ammunition::{NoAmmunition, Shot};
use game::durability::Stroke;
use game::recovery::Vitals;
use game::skills::SkillKey;
use game::{
    AttackJudges, Attacker, Cast, CastOutcome, CastRefusal, Caster, Combatants, Fact, PlayerId, PlayerTarget, Target,
    World,
};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::Mana;

use super::arming::{Arming, unless_held, wears_a_bow};
use super::attack::{Actor, AttackRules, Loaded, Struck, WeaponWear, attacker, report, wearing_blow};
use crate::combat::{PlayerCombat, ag_word, resource_word};

// The `27` packet tells the current values apart from the maximums by this byte.
const CURRENT: u8 = 0xff;

/// A skill with a target as the session sends it, naming the target by its object number.
pub struct CastRequest {
    pub player: PlayerId,
    pub player_index: u16,
    /// `None` for a number that names no skill: the request still takes its place in the queue.
    pub skill: Option<SkillKey>,
    pub target: u16,
    /// When the session received it; the pace is measured on arrivals, not on turns.
    pub received: Instant,
}

/// A cast waiting for its turn, already bound to the life it named.
pub(super) struct QueuedCast {
    target: Option<Target>,
    /// The player the same number named, whom only a support aims at.
    pub(super) receiver: Option<PlayerTarget>,
    pub(super) skill: Option<SkillKey>,
    arming: Arming,
    pub(super) received: Instant,
}

impl QueuedCast {
    /// Binds the object number now, so that whoever takes it while this waits is never aimed at.
    pub(super) fn admit(world: &World, request: CastRequest) -> Self {
        Self {
            target: world.target_at(request.player, request.target),
            receiver: world.player_at(request.player, request.player_index, request.target),
            skill: request.skill,
            arming: Arming::bare(),
            received: request.received,
        }
    }

    pub(super) fn armed(mut self, arming: Arming) -> Self {
        self.arming = arming;
        self
    }
}

/// The world checks the cast and shows attempts refused by player combat rules.
pub(super) fn resolve(world: &mut World, actor: Actor<'_>, queued: QueuedCast, facts: &mut Vec<Fact>) {
    // A summon names no monster, so it is taken before a target is required.
    if let Some(skill) = queued
        .skill
        .as_ref()
        .filter(|skill| super::summons::brings_monster(&actor, skill))
    {
        return super::summons::resolve(world, actor, (skill, queued.received), facts);
    }
    let (Some(target), Some(skill), Some(combat), Some(rules)) =
        (queued.target, &queued.skill, actor.combat, &actor.attacks.rules)
    else {
        return;
    };
    let rules = rules.clone();
    let speed = rules.speed;
    let attributes = *combat.attributes();
    let weapons = WeaponWear::of(combat);
    let attacker = attacker(combat.life(), &attributes, rules.reach);
    let vitals = actor.purse.unwrap_or_else(|| combat.vitals());
    let caster = caster((combat, vitals), &attacker, &rules, queued.arming.shot);
    let cast = Cast {
        player: actor.player,
        skill,
        target,
        now: actor.now,
    };
    let worn = attributes.attack_interval_speed;
    let mut paced = actor.attacks.paced(actor.player, speed, worn, queued.received);
    let defenses = target_defenses(world, target, actor.combatants);
    let judges = AttackJudges {
        combatants: actor.combatants,
        dice: actor.dice,
        pace: &mut paced,
    };
    let outcome = match queued.arming.held {
        Some(held) => unless_held(held, world.hold_cast(cast, &caster, judges, facts), || {
            actor.attacks.keep_held(actor.player, Loaded::worn(combat));
        }),
        None => world.cast(cast, &caster, judges, facts).inspect_err(report_cast).ok(),
    };
    let Some(outcome) = outcome else {
        return;
    };
    *actor.paid = Some(Vitals {
        mana: outcome.mana,
        ag: outcome.ag,
        ..caster.vitals
    });
    actor.struck.extend(struck(&outcome, defenses, weapons));
}

// A killing blow removes the creature before wear is applied.
fn target_defenses(world: &World, target: Target, combatants: &dyn Combatants) -> (Option<u32>, Option<u32>) {
    let creature = match target {
        Target::Monster(target) => target,
        Target::Summon(target) => target.life,
        Target::Player(target) => {
            let defense = combatants.defense(target.player).map(|value| value.defender.defense);
            return (defense, defense);
        }
    };
    (world.monster_defense(creature), world.monster_magic_defense(creature))
}

pub(super) fn report_cast(refusal: &CastRefusal) {
    match refusal {
        CastRefusal::Attack(refusal) => report(refusal),
        refusal => tracing::debug!(%refusal, "skill refused"),
    }
}

/// Who casts, as the world judges a skill.
pub(super) fn caster<'a>(
    (combat, vitals): (&'a PlayerCombat, Vitals),
    attacker: &'a Attacker,
    rules: &'a AttackRules,
    shot: Result<Option<Shot>, NoAmmunition>,
) -> Caster<'a> {
    Caster {
        attacker,
        wizardry: combat.wizardry(),
        energy: combat.attributes().energy,
        vitals,
        book: combat.skills(),
        skills: &rules.skills,
        limits: rules.area_skills,
        shot: if wears_a_bow(combat) { shot } else { Ok(None) },
    }
}

/// A staff wears against the magic defense, a weapon against the physical one.
fn struck(outcome: &CastOutcome, (physical, magic): (Option<u32>, Option<u32>), weapons: WeaponWear) -> Option<Struck> {
    let defense = match outcome.stroke {
        Stroke::Physical => physical,
        Stroke::Magical => magic,
    };
    wearing_blow(outcome.attack).and(defense).map(|defense| Struck {
        defense,
        stroke: outcome.stroke,
        weapons,
    })
}

/// The mana and AG a paid skill leaves, as its owner is told.
pub(super) fn mana_left(left: Vitals) -> Result<Packet, WriteError> {
    Mana {
        kind: CURRENT,
        mana: resource_word(left.mana.to_single()),
        ag: ag_word(left.ag.units()),
    }
    .write()
}

#[cfg(test)]
mod tests {
    use game::durability::Stroke;
    use game::{AttackOutcome, CastOutcome, Hit, Pace};

    use super::struck;
    use game::recovery::Amount;

    fn landed(stroke: Stroke, base_damaged: bool) -> CastOutcome {
        CastOutcome {
            attack: AttackOutcome {
                pace: Pace::OnTime,
                hit: Hit::Damaged {
                    amount: 5,
                    critical: false,
                    excellent: false,
                    ignored_defense: false,
                },
                base_damaged,
                spell: None,
                ailment: None,
                life_left: 100.0,
                provokes: true,
            },
            mana: Amount::from_units(10),
            ag: Amount::from_units(10),
            stroke,
            shot: None,
        }
    }

    #[test]
    fn a_staff_wears_against_the_magic_defense_and_a_weapon_against_the_physical_one() {
        let defenses = (Some(6), Some(9));

        let magic = struck(&landed(Stroke::Magical, true), defenses, Default::default()).expect("wears");
        let physical = struck(&landed(Stroke::Physical, true), defenses, Default::default()).expect("wears");

        assert_eq!((magic.defense, magic.stroke), (9, Stroke::Magical));
        assert_eq!((physical.defense, physical.stroke), (6, Stroke::Physical));
    }

    #[test]
    fn a_blow_that_did_not_beat_the_defense_or_a_monster_that_died_wears_nothing() {
        let defenses = (Some(6), Some(9));

        assert!(struck(&landed(Stroke::Magical, false), defenses, Default::default()).is_none());
        assert!(struck(&landed(Stroke::Magical, true), (None, None), Default::default()).is_none());
    }
}
