//! A death priced from the balances as stored, which may not fit what a rule can be shown.

use std::ops::RangeInclusive;

use game::{DeathRules, MapNumber, RankPenalty, Reputation};
use muna::{DeathVault, DeathZenLoss};

use super::{DeathZen, death_facts, death_vault, report_failure};

/// What was known of the character and the account when the death is priced.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DeathAccount<'a> {
    pub(crate) level: u16,
    pub(crate) reputation: Reputation,
    pub(crate) map: MapNumber,
    pub(crate) carried: u64,
    /// `None` when they were not asked for or the read failed.
    pub(crate) vaults: Option<ReadVaults<'a>>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ReadVaults<'a> {
    pub(crate) selected: u16,
    /// Position and balance of every vault asked for.
    pub(crate) balances: &'a [(u16, u64)],
}

/// The Zen to take, with one entry per vault read, in ascending position order.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DeathCharge {
    pub(crate) carried: u64,
    pub(crate) vaults: Vec<(u16, u64)>,
}

/// The profile takes from the main vault and its balance is unknown: read it and price again.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MainVaultUnread;

impl DeathZen {
    /// The positions to read before pricing a death, if any.
    pub(crate) fn vaults_to_read(&self, penalty: &RankPenalty, level: u16) -> Option<RangeInclusive<u16>> {
        if self.is_scripted() {
            Some(0..=self.extra_count)
        } else {
            takes_from_main(penalty, level).then_some(0..=0)
        }
    }

    /// The rule runs only when this returns `Ok`, so a death that has to be read again never asked it.
    pub(crate) async fn charge(
        &self,
        rules: &DeathRules,
        account: DeathAccount<'_>,
    ) -> Result<DeathCharge, MainVaultUnread> {
        let penalty = rules.penalty(account.reputation);
        if takes_from_main(penalty, account.level) && main_balance(account.vaults).is_none() {
            return Err(MainVaultUnread);
        }
        if !self.is_scripted() {
            return Ok(self.configured_charge(penalty, account));
        }
        match lend(rules, account) {
            Ok((death, vaults)) => {
                let losses = self.losses(death, vaults).await;
                Ok(DeathCharge {
                    carried: u64::from(losses.carried),
                    vaults: losses
                        .vaults
                        .into_iter()
                        .map(|(position, loss)| (position, u64::from(loss)))
                        .collect(),
                })
            }
            Err(problem) => {
                let death = death_facts(rules, account.level, account.reputation, account.map, 0);
                let count = account.vaults.map_or(0, |read| read.balances.len());
                report_failure(problem, self.module_name(), death, count);
                Ok(self.configured_charge(penalty, account))
            }
        }
    }

    fn configured_charge(&self, penalty: &RankPenalty, account: DeathAccount<'_>) -> DeathCharge {
        let level = account.level;
        let read = account.vaults.iter().flat_map(|read| read.balances);
        let allowed = read.filter(|(position, _)| *position <= self.extra_count);
        let mut vaults: Vec<(u16, u64)> = allowed
            .map(|&(position, balance)| {
                let left = if position == 0 {
                    penalty.main_vault_zen_after_death(level, balance)
                } else {
                    balance
                };
                (position, balance - left)
            })
            .collect();
        vaults.sort_unstable();
        vaults.dedup_by_key(|(position, _)| *position);
        DeathCharge {
            carried: account.carried - penalty.carried_zen_after_death(level, account.carried),
            vaults,
        }
    }
}

// Losses are whole hundredths, so a tier that takes anything takes it from a hundred.
fn takes_from_main(penalty: &RankPenalty, level: u16) -> bool {
    penalty.main_vault_zen_after_death(level, 100) < 100
}

fn main_balance(vaults: Option<ReadVaults<'_>>) -> Option<u64> {
    let mut main = vaults?.balances.iter().filter(|(position, _)| *position == 0);
    match (main.next(), main.next()) {
        (Some(&(_, balance)), None) => Some(balance),
        _ => None,
    }
}

// What the rule is shown, or why it cannot be shown the whole account.
fn lend(rules: &DeathRules, account: DeathAccount<'_>) -> Result<(DeathZenLoss, Vec<DeathVault>), &'static str> {
    let read = account.vaults.ok_or("the vaults could not be read")?;
    let penalty = rules.penalty(account.reputation);
    let vaults: Option<Vec<_>> = read
        .balances
        .iter()
        .map(|&(position, balance)| {
            let selected = position == read.selected;
            death_vault(penalty, account.level, position, balance, selected)
        })
        .collect();
    let (Ok(carried), Some(vaults)) = (u32::try_from(account.carried), vaults) else {
        return Err("a balance is too large for the rule");
    };
    let death = death_facts(rules, account.level, account.reputation, account.map, carried);
    Ok((death, vaults))
}
