//! An area skill's announcement and lists, from the request the world admits to the blows it resolves.

use std::time::Instant;

use game::recovery::Vitals;
use game::skills::SkillKey;
use game::{
    AreaBlow, AreaCast, AreaHits, AreaList, AreaOutcome, Cell, CombatAttributes, Fact, PlayerId, Target, World,
};

use super::arming::{Arming, unless_held};
use super::attack::{Loaded, Quiver, Struck, WeaponWear, attacker, report, wearing_blow};
use super::cast::{caster, report_cast};
use super::{Moved, Simulation, experience, versus::Fighters};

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

/// A request waiting for its turn, with each listed number already bound to a life.
pub(super) struct QueuedArea {
    order: AreaOrder,
    arming: Arming,
    listed: Vec<Option<Target>>,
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
                .map(|&number| world.target_at(request.player, number))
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

fn struck(blow: &AreaBlow, weapons: WeaponWear) -> Option<Struck> {
    wearing_blow(blow.attack).map(|()| Struck {
        defense: blow.defense,
        stroke: blow.stroke,
        weapons,
    })
}

impl Simulation {
    pub(super) fn settle_area(&mut self, player: PlayerId, queued: QueuedArea, moved: &mut Moved) {
        match queued.order {
            AreaOrder::Announce {
                skill: Some(skill),
                cell,
                heading,
            } => {
                let cast = AreaCast {
                    player,
                    skill: &skill,
                    cell,
                    heading,
                    now: self.now,
                };
                let mut facts = Vec::new();
                let outcome = self.announce_area(cast, (queued.arming, queued.received), &mut facts);
                let (paid, hits) = outcome.map_or((None, None), |(paid, hits)| (Some(paid), hits));
                self.keep_payments(paid.map(|left| (player, left)));
                self.finish_area_step(facts, (player, paid, true), moved);
                if let Some(hits) = hits {
                    let weapons = self.combat_of(player).map(WeaponWear::of).unwrap_or_default();
                    self.land_area_hits(player, hits, (weapons, None), moved);
                }
            }
            AreaOrder::Hits { skill: Some(skill), .. } => {
                let list = AreaList {
                    player,
                    skill: &skill,
                    targets: &queued.listed,
                    now: self.now,
                };
                if let Some(hits) = self.begin_list(list, queued.arming) {
                    let weapons = self.combat_of(player).map(WeaponWear::of).unwrap_or_default();
                    let paid = self.list_attributes(player);
                    self.land_area_hits(player, hits, (weapons, paid), moved);
                }
            }
            AreaOrder::Announce { skill: None, .. } | AreaOrder::Hits { skill: None, .. } => {}
        }
    }

    fn announce_area(
        &mut self,
        cast: AreaCast<'_>,
        (arming, received): (Arming, Instant),
        facts: &mut Vec<Fact>,
    ) -> Option<(Vitals, Option<AreaHits>)> {
        let combat = self.clients.get(&cast.player)?.combat.as_ref()?;
        let rules = self.attacks.rules.clone()?;
        let attributes = combat.attributes();
        let player = cast.player;
        let attacker = attacker(combat.life(), attributes, rules.reach);
        let before = combat.vitals();
        let caster = caster((combat, before), &attacker, &rules, arming.shot);
        let mut pace = self
            .attacks
            .paced(cast.player, rules.speed, attributes.attack_interval_speed, received);
        let fighters = Fighters::new(&self.clients, self.parties.as_ref());
        let judges: (&mut dyn game::SwingPace, &dyn game::Combatants) = (&mut pace, &fighters);
        let (outcome, hits) = match arming.held {
            Some(held) => unless_held(held, self.world.begin_held_area(cast, &caster, judges, facts), || {
                self.attacks.keep_held(player, Loaded::worn(combat));
            })?,
            None => self
                .world
                .begin_area_cast(cast, &caster, judges, facts)
                .inspect_err(report_cast)
                .ok()?,
        };
        Some((paid(&outcome, before), hits))
    }

    fn begin_list(&mut self, list: AreaList<'_>, arming: Arming) -> Option<AreaHits> {
        let combat = self.clients.get(&list.player)?.combat.as_ref()?;
        let rules = self.attacks.rules.as_ref()?;
        let attributes = self.list_attributes(list.player)?;
        let attacker = attacker(combat.life(), &attributes, rules.reach);
        let caster = caster((combat, combat.vitals()), &attacker, rules, arming.shot);
        self.world
            .begin_area_hits(list, &caster)
            .inspect_err(report)
            .ok()
            .flatten()
    }

    fn list_attributes(&self, player: PlayerId) -> Option<CombatAttributes> {
        let combat = self.combat_of(player)?;
        self.attacks.loaded(player, self.world.area_window(player), combat)
    }

    /// The ammunition has been spent. Settle any targets of that paid cast in order.
    pub(super) fn settle_release(
        &mut self,
        player: PlayerId,
        (announced, projectile): (bool, super::PaidProjectile),
        moved: &mut Moved,
    ) {
        let held = self.attacks.released_gear(player);
        let Some((combat, rules)) = self.combat_of(player).zip(self.attacks.rules.as_ref()) else {
            return;
        };
        let worn = Loaded::worn(combat);
        let Some(loaded) = held.and_then(|held| Quiver::confirmed(projectile, held, worn)) else {
            self.world.cancel_held_shot(player);
            return;
        };
        let before = combat.vitals();
        let weapon = combat.attributes().reach;
        let window = self.world.area_window(player);
        let weapons = WeaponWear::of(combat);
        let ammunition = Loaded::or_worn(Some(loaded), combat);
        let caster = attacker(combat.life(), &ammunition, rules.reach);
        let mut facts = Vec::new();
        let fighters = Fighters::new(&self.clients, self.parties.as_ref());
        let result = self.world.begin_release(
            player,
            (before, self.now, weapon),
            (&mut self.dice, &fighters, Some(&caster)),
            &mut facts,
        );
        let Some((release, hits)) = result.inspect_err(report_cast).ok().flatten() else {
            self.finish_area_step(facts, (player, None, announced), moved);
            return;
        };
        if let Some(opened) = self.world.area_window(player).filter(|&opened| Some(opened) != window) {
            self.attacks.keep_loaded(player, opened, Quiver::Loaded(loaded));
        }
        let paid = release.paid_skill.then_some(Vitals {
            mana: release.mana,
            ag: release.ag,
            ..before
        });
        self.keep_payments(paid.map(|left| (player, left)));
        self.wear_before_telling(
            player,
            release.blows.iter().filter_map(|blow| struck(blow, weapons)),
            &mut facts,
            Some(&ammunition),
        );
        self.finish_area_step(facts, (player, paid, announced), moved);
        if let Some(hits) = hits {
            self.land_area_hits(player, hits, (weapons, Some(ammunition)), moved);
        }
    }

    fn land_area_hits(
        &mut self,
        player: PlayerId,
        mut hits: AreaHits,
        (mut weapons, paid): (WeaponWear, Option<CombatAttributes>),
        moved: &mut Moved,
    ) {
        loop {
            let mut facts = Vec::new();
            let fighters = Fighters::new(&self.clients, self.parties.as_ref());
            let result = self
                .world
                .next_area_hit(&mut hits, (&mut self.dice, &fighters), &mut facts);
            let Some(blow) = result.inspect_err(report).ok().flatten() else {
                break;
            };
            if let Some(attributes) =
                self.wear_before_telling(player, struck(&blow, weapons), &mut facts, paid.as_ref())
            {
                self.refit_paid_area(player, &mut hits, &attributes);
                weapons = self.combat_of(player).map(WeaponWear::of).unwrap_or_default();
            }
            self.finish_area_step(facts, (player, None, false), moved);
        }
    }

    fn refit_paid_area(&mut self, player: PlayerId, hits: &mut AreaHits, attributes: &CombatAttributes) {
        let Some(combat) = self.clients.get(&player).and_then(|client| client.combat.as_ref()) else {
            return;
        };
        let Some(rules) = self.attacks.rules.as_ref() else {
            return;
        };
        let attacker = attacker(combat.life(), attributes, rules.reach);
        let caster = caster((combat, combat.vitals()), &attacker, rules, Ok(None));
        self.world.refit_area(hits, &caster);
    }

    fn finish_area_step(&mut self, facts: Vec<Fact>, payment: (PlayerId, Option<Vitals>, bool), moved: &mut Moved) {
        moved.deaths.extend(self.confirm_deaths(experience::kills_in(&facts)));
        moved.expired.extend(experience::expired_in(&facts));
        self.tell_player_battle(facts, payment);
    }
}

fn paid(outcome: &AreaOutcome, before: Vitals) -> Vitals {
    Vitals {
        mana: outcome.mana,
        ag: outcome.ag,
        ..before
    }
}
