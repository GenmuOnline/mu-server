//! What the deaths of monsters leave on the floor, priced once their experience is known.

use std::fmt::Display;
use std::num::NonZeroU32;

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
    zen_unpaid: u64,
    drops_lost: u64,
}

impl MonsterLoot {
    pub(crate) fn new(rules: MonsterDropRules, zen: LootRule, vip: VipCatalog) -> Self {
        Self {
            rules,
            zen,
            vip,
            tables: MonsterDropTables::default(),
            zen_unpaid: 0,
            drops_lost: 0,
        }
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
}

/// The Zen one death drew, with everything but its base as it was at the death.
pub(super) struct ZenDraw {
    kill: KillId,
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
    /// Draws once, in the turn of the death; only the amounts wait for its experience.
    pub(super) fn draw_zen(&mut self, kill: &Kill) -> Option<ZenDraw> {
        let loot = self.monster_loot.as_ref()?;
        let owner = kill.top_damager.and_then(|player| self.gear.get(&player));
        let death = LootDeath {
            monster: self.world.monster_kind(kill.monster)?,
            rates: kill.rates,
            vip_drop_bonus_percent: owner.map_or(0, |gear| gear.inventory.live.item_drop_bonus_percent(&loot.vip)),
            tables: &loot.tables,
        };
        let zen = roll(&death, &loot.rules, &mut self.dice).zen;
        (zen.ordinary || zen.extra_offsets.is_some()).then(|| ZenDraw {
            kill: kill.id,
            roll: zen,
            rates: kill.rates,
            percent: ExactDecimal::from(kill.finisher.zen_bonus_percent),
            map: kill.map,
            cell: kill.cell,
            owner: kill.top_damager,
        })
    }

    /// Leaves the Zen of every death closed since the last call.
    pub(super) fn drop_zen(&mut self) {
        let settled = self.experience.as_mut().map(Experience::take_settled_zen);
        for SettledZen { draw, proposal } in settled.unwrap_or_default() {
            match proposal {
                Some(proposal) => self.drop_piles(&draw, &proposal),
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

    fn drop_piles(&mut self, draw: &ZenDraw, proposal: &ExperienceProposal) {
        let Some(loot) = &mut self.monster_loot else {
            return;
        };
        let amounts = zen_amount(&draw.roll, proposal, draw.rates, &loot.rules, draw.percent);
        if let Some(fault) = unpriceable(amounts) {
            return loot.lose_drop(draw.kill, &told(Priced::Death, fault, draw, proposal));
        }
        let priced = Priced::Ordinary {
            fixed: loot.rules.zen_extra(),
        };
        let ordinary = amounts
            .ordinary
            .map(|amount| amount.map_err(|loss| told(priced, loss, draw, proposal)));
        let extra = amounts
            .extra
            .map(|amount| amount.map_err(|loss| told(Priced::Extra, loss, draw, proposal)));
        if let Some(ordinary) = ordinary {
            self.drop_pile(draw, Some(draw.cell), ordinary);
        }
        if let (Some(extra), Some(offsets)) = (extra, draw.roll.extra_offsets) {
            for offset in offsets {
                self.drop_pile(draw, offset.from_cell(draw.cell), extra.clone());
            }
        }
    }

    fn drop_pile(&mut self, draw: &ZenDraw, cell: Option<Cell>, amount: Result<NonZeroU32, String>) {
        let Some(rule) = self.monster_loot.as_ref().map(|loot| loot.zen) else {
            return;
        };
        let lost = match (amount, cell) {
            (Err(loss), _) => loss,
            (Ok(_), None) => "the cell is outside the map".to_owned(),
            (Ok(amount), Some(cell)) => {
                let pile = LootDrop {
                    map: draw.map,
                    cell,
                    owner: draw.owner,
                    access: rule.access(),
                    priority: rule.priority(),
                    lifetime: rule.lifetime(),
                    goods: LootGoods::Zen(amount),
                };
                match self.place_loot(pile) {
                    Ok(_) => return,
                    Err(refusal) => refusal.to_string(),
                }
            }
        };
        if let Some(loot) = &mut self.monster_loot {
            loot.lose_drop(draw.kill, &lost);
        }
    }
}
