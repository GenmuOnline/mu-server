//! What the deaths of monsters leave on the floor, priced once their experience is known.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::num::{NonZeroU32, NonZeroUsize};
use std::time::Duration;

use content::{LootRule, VipCatalog};
use game::loot::{LootDeath, MonsterDropRules, MonsterDropTables, ZenAmounts, ZenLoss, ZenRoll, roll, zen_amount};
use game::{Cell, ExactDecimal, ExperienceProposal, Kill, KillId, KillRates, MapNumber, PlayerId};
use tracing::warn;

use super::{Experience, LootDrop, LootGoods, Simulation};

/// How this world drops what its monsters leave, and what it could not drop.
pub(crate) struct MonsterLoot {
    rules: MonsterDropRules,
    /// Periods and access of a Zen pile.
    zen: LootRule,
    vip: VipCatalog,
    /// Empty until the equipment they would give can be used.
    tables: MonsterDropTables,
    pending: BTreeMap<(Duration, KillId), Vec<LootDrop>>,
    pending_capacity: NonZeroUsize,
    zen_unpaid: u64,
    drops_lost: u64,
}

impl MonsterLoot {
    pub(crate) fn new(rules: MonsterDropRules, zen: LootRule, vip: VipCatalog, pending_capacity: NonZeroUsize) -> Self {
        Self {
            rules,
            zen,
            vip,
            tables: MonsterDropTables::default(),
            pending: BTreeMap::new(),
            pending_capacity,
            zen_unpaid: 0,
            drops_lost: 0,
        }
    }

    #[cfg(test)]
    pub(super) fn set_tables(&mut self, tables: MonsterDropTables) {
        self.tables = tables;
    }

    /// Deaths whose Zen had no proposal, and drops that did not appear.
    pub(super) fn losses(&self) -> (u64, u64) {
        (self.zen_unpaid, self.drops_lost)
    }

    /// For a world where nothing pays experience, which was already said at start.
    pub(super) fn count_unpaid_zen(&mut self) {
        self.zen_unpaid += 1;
    }

    fn lose_zen(&mut self, kill: KillId) {
        self.count_unpaid_zen();
        warn!(?kill, "Zen of a death lost without an experience proposal");
    }

    fn lose_drop(&mut self, kill: KillId, reason: &dyn Display) {
        self.drops_lost += 1;
        warn!(?kill, %reason, "drop of a death lost");
    }

    fn hold(&mut self, draw: &ZenDraw, piles: Vec<LootDrop>) {
        if self.pending.len() >= self.pending_capacity.get() {
            self.lose_drop(draw.kill, &"too many deaths awaiting Zen appearance");
            return;
        }
        self.pending.insert((draw.appears_at, draw.kill), piles);
    }

    fn take_due(&mut self, now: Duration) -> Option<(KillId, Vec<LootDrop>)> {
        let (&(appears_at, _), _) = self.pending.first_key_value()?;
        if appears_at > now {
            return None;
        }
        self.pending.pop_first().map(|((_, kill), piles)| (kill, piles))
    }
}

/// The Zen one death drew, with everything but its base as it was at the death.
pub(super) struct ZenDraw {
    kill: KillId,
    appears_at: Duration,
    roll: ZenRoll,
    rates: KillRates,
    /// What the finisher wore adds to the ordinary pile.
    percent: ExactDecimal,
    map: MapNumber,
    cell: Cell,
    owner: Option<PlayerId>,
}

/// A draw whose death was closed, with the proposal it was paid with, if any.
pub(super) struct SettledZen {
    pub(super) draw: ZenDraw,
    pub(super) proposal: Option<ExperienceProposal>,
}

// The pile the whole death shares a fault with, which loses all of its Zen at once.
fn unpriceable(amounts: ZenAmounts) -> Option<ZenLoss> {
    let mut faults = [amounts.ordinary, amounts.extra].into_iter().flatten();
    faults.find_map(|amount| {
        amount
            .err()
            .filter(|loss| matches!(loss, ZenLoss::BaseOverflow | ZenLoss::ProductOverflow { .. }))
    })
}

/// What a failed sum was for.
#[derive(Clone, Copy)]
enum Priced {
    Death,
    Ordinary { fixed: ExactDecimal },
    Extra,
}

// What was computed and from what, so the operator can redo the sum.
fn told(priced: Priced, loss: ZenLoss, draw: &ZenDraw, proposal: &ExperienceProposal) -> String {
    let shares: Vec<_> = proposal.shares.iter().map(|share| share.base_experience).collect();
    let (pile, fixed) = match priced {
        Priced::Death => ("whole death", String::new()),
        Priced::Ordinary { fixed } => ("ordinary pile", format!(", fixed extra {fixed}")),
        Priced::Extra => ("extra pile", String::new()),
    };
    // The same writing as the console; rates are never negative, so the plain one is never needed.
    let rate = draw.rates.zen_amount_multiplier();
    let rate = ExactDecimal::canonical(rate).map_or_else(|| rate.to_string(), |rate| rate.to_string());
    format!(
        "{pile}: {loss} (shares {shares:?}, party total {:?}, Zen rate {rate}, finisher percent {}{fixed})",
        proposal.party_total, draw.percent
    )
}

impl Simulation {
    /// Draws once in the turn of the death and accounts for any item before awaiting experience.
    pub(super) fn draw_zen(&mut self, kill: &Kill) -> Option<ZenDraw> {
        let loot = self.monster_loot.as_mut()?;
        let owner = kill.top_damager.and_then(|player| self.gear.get(&player));
        let death = LootDeath {
            monster: self.world.monster_kind(kill.monster)?,
            rates: kill.rates,
            vip_drop_bonus_percent: owner.map_or(0, |gear| gear.inventory.live.item_drop_bonus_percent(&loot.vip)),
            tables: &loot.tables,
        };
        let rolled = roll(&death, &loot.rules, &mut self.dice);
        if let Some(item) = rolled.item {
            loot.lose_drop(
                kill.id,
                &format_args!("rolled item {} +{} cannot be placed", item.definition.0, item.level),
            );
        }
        let zen = rolled.zen;
        (zen.ordinary || zen.extra_offsets.is_some()).then(|| ZenDraw {
            kill: kill.id,
            appears_at: kill.at.saturating_add(loot.zen.drop_delay()),
            roll: zen,
            rates: kill.rates,
            percent: ExactDecimal::from(kill.finisher.zen_bonus_percent),
            map: kill.map,
            cell: kill.cell,
            owner: kill.top_damager,
        })
    }

    /// Places Zen once its experience is known and the profile's delay has elapsed.
    pub(super) fn drop_zen(&mut self) {
        let now = self.now;
        while let Some((kill, piles)) = self.monster_loot.as_mut().and_then(|loot| loot.take_due(now)) {
            self.place_piles(kill, piles);
        }
        let settled = self.experience.as_mut().map(Experience::take_settled_zen);
        for SettledZen { draw, proposal } in settled.unwrap_or_default() {
            match proposal {
                Some(proposal) => self.prepare_zen(&draw, &proposal),
                None => self.lose_zen(&draw),
            }
        }
    }

    /// For a death that the worker left without a proposal.
    fn lose_zen(&mut self, draw: &ZenDraw) {
        if let Some(loot) = &mut self.monster_loot {
            loot.lose_zen(draw.kill);
        }
    }

    fn prepare_zen(&mut self, draw: &ZenDraw, proposal: &ExperienceProposal) {
        let Some(loot) = &mut self.monster_loot else {
            return;
        };
        let piles = loot.price_piles(draw, proposal);
        if piles.is_empty() {
            return;
        }
        if self.now < draw.appears_at {
            loot.hold(draw, piles);
        } else {
            self.place_piles(draw.kill, piles);
        }
    }

    fn place_piles(&mut self, kill: KillId, piles: Vec<LootDrop>) {
        for pile in piles {
            if let Err(refusal) = self.place_loot(pile)
                && let Some(loot) = &mut self.monster_loot
            {
                loot.lose_drop(kill, &refusal);
            }
        }
    }
}

impl MonsterLoot {
    fn price_piles(&mut self, draw: &ZenDraw, proposal: &ExperienceProposal) -> Vec<LootDrop> {
        let amounts = zen_amount(&draw.roll, proposal, draw.rates, &self.rules, draw.percent);
        if let Some(fault) = unpriceable(amounts) {
            self.lose_drop(draw.kill, &told(Priced::Death, fault, draw, proposal));
            return Vec::new();
        }
        let priced = Priced::Ordinary {
            fixed: self.rules.zen_extra(),
        };
        let ordinary = amounts
            .ordinary
            .map(|amount| amount.map_err(|loss| told(priced, loss, draw, proposal)));
        let extra = amounts
            .extra
            .map(|amount| amount.map_err(|loss| told(Priced::Extra, loss, draw, proposal)));
        let mut piles = Vec::new();
        if let Some(ordinary) = ordinary {
            piles.extend(self.price_pile(draw, Some(draw.cell), ordinary));
        }
        if let (Some(extra), Some(offsets)) = (extra, draw.roll.extra_offsets) {
            for offset in offsets {
                piles.extend(self.price_pile(draw, offset.from_cell(draw.cell), extra.clone()));
            }
        }
        piles
    }

    fn price_pile(
        &mut self,
        draw: &ZenDraw,
        cell: Option<Cell>,
        amount: Result<NonZeroU32, String>,
    ) -> Option<LootDrop> {
        let lost = match (amount, cell) {
            (Err(loss), _) => loss,
            (Ok(_), None) => "the cell is outside the map".to_owned(),
            (Ok(amount), Some(cell)) => {
                return Some(LootDrop {
                    map: draw.map,
                    cell,
                    owner: draw.owner,
                    access: self.zen.access(),
                    priority: self.zen.priority(),
                    lifetime: self.zen.lifetime(),
                    goods: LootGoods::Zen(amount),
                });
            }
        };
        self.lose_drop(draw.kill, &lost);
        None
    }
}
