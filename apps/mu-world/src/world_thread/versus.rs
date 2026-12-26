//! Defense and settlement for blows exchanged by players.

use std::collections::BTreeMap;

use game::party::Parties;
use game::recovery::Vitals;
use game::{Ailments, Combatants, Defender, Fact, Hit, PlayerDefense, PlayerId, Resistances};

use super::{Attachment, Client, Deliveries, Simulation, tell};
use crate::death::DeathCause;

pub(super) struct Fighters<'a> {
    clients: &'a BTreeMap<PlayerId, Client>,
    parties: Option<&'a Parties>,
    payments: &'a [(PlayerId, Vitals)],
}

impl<'a> Fighters<'a> {
    pub(super) fn new(clients: &'a BTreeMap<PlayerId, Client>, parties: Option<&'a Parties>) -> Self {
        Self {
            clients,
            parties,
            payments: &[],
        }
    }

    pub(super) fn with_payments(mut self, payments: &'a [(PlayerId, Vitals)]) -> Self {
        self.payments = payments;
        self
    }
}

impl Combatants for Fighters<'_> {
    fn defense(&self, player: PlayerId) -> Option<PlayerDefense> {
        let client = self.clients.get(&player)?;
        if client.fallen.is_some() || client.death.is_none() || matches!(client.attachment, Attachment::Leaving(_)) {
            return None;
        }
        let attributes = client.combat.as_ref()?.attributes();
        let [ice, poison, ..] = attributes.resistances;
        Some(PlayerDefense {
            level: attributes.level,
            defender: Defender {
                evasion: attributes.dodge,
                defense: attributes.defense,
                resistances: Resistances { ice, poison },
                running: Ailments::default(),
            },
            reduction: attributes.damage_reduction,
        })
    }

    fn vitals(&self, player: PlayerId) -> Option<Vitals> {
        let mut vitals = self.clients.get(&player)?.combat.as_ref()?.vitals();
        if let Some((_, payment)) = self.payments.iter().rev().find(|(id, _)| *id == player) {
            vitals.mana = payment.mana;
        }
        Some(vitals)
    }

    fn same_party(&self, attacker: PlayerId, target: PlayerId) -> bool {
        self.parties
            .and_then(|table| table.slots_of(attacker))
            .is_some_and(|party| party.contains(&Some(target)))
    }
}

impl Simulation {
    pub(super) fn tell_player_battle(&mut self, facts: Vec<Fact>, payment: (PlayerId, Option<Vitals>, bool)) {
        let (player, paid, cost_first) = payment;
        if cost_first {
            self.tell_movement_facts(Vec::new(), payment);
        }
        let mut pending = Vec::new();
        for fact in facts {
            if let Fact::PlayerBlow {
                attacker,
                attacker_min_damage,
                target,
                index,
                hit,
            } = fact
            {
                self.send_facts(std::mem::take(&mut pending), None);
                self.land_player_blow((attacker, index, attacker_min_damage), target.player, hit);
            } else {
                pending.push(fact);
            }
        }
        self.tell_movement_facts(pending, (player, paid.filter(|_| !cost_first), false));
    }

    fn tell_movement_facts(&self, facts: Vec<Fact>, payment: (PlayerId, Option<Vitals>, bool)) {
        let mut deliveries = Deliveries::new(
            &self.clients,
            &self.ground_items,
            self.limits.text_encoding,
            self.skills(),
        );
        tell(&mut deliveries, &self.world, facts, payment);
    }

    fn barrier(&self, victim: PlayerId, amount: u32) -> super::combat::Softened {
        let mana = self.combat_of(victim).zip(self.world.buffs(victim));
        match mana.map(|(combat, buffs)| buffs.barrier(amount, combat.vitals().mana)) {
            Some((amount, mana)) => super::combat::Softened {
                amount,
                mana: Some(mana),
            },
            None => super::combat::Softened { amount, mana: None },
        }
    }

    pub(super) fn land_player_blow(
        &mut self,
        (attacker, index, attacker_min_damage): (PlayerId, u16, u32),
        victim: PlayerId,
        hit: Hit,
    ) {
        if Fighters::new(&self.clients, self.parties.as_ref())
            .defense(victim)
            .is_none()
        {
            return;
        }
        let mut hit = hit;
        let softened = if let Hit::Damaged { amount, .. } = &mut hit {
            let blow = self.barrier(victim, *amount);
            *amount = blow.amount;
            Some(blow)
        } else {
            None
        };
        self.send_facts(
            vec![
                Fact::AttackResult {
                    to: attacker,
                    target: index,
                    hit,
                },
                Fact::PlayerDamaged { to: victim, hit },
            ],
            None,
        );
        if let Some(blow) = softened {
            self.take_blow(victim, blow, DeathCause::Player(attacker));
            if blow.amount > 0 {
                self.wear_received_hit(victim, attacker_min_damage);
            }
        }
    }
}
