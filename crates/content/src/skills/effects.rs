use std::collections::BTreeMap;

use game::ClassKey;
use game::items::ClassRequirement;
use game::skills::{Quantity, SkillAction, SkillTarget, Terms};
use game::{Barrier, CriticalIncrease, Fortitude, Halving, Raise, Support};
use serde::Deserialize;

use super::{QuantityRecord, unusable_terms};
use crate::ClassData;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum EffectRecord {
    Heal {
        amount: QuantityRecord,
    },
    RaiseDefense {
        amount: QuantityRecord,
        #[serde(default)]
        receiver_percent: BTreeMap<String, u16>,
        seconds: QuantityRecord,
    },
    RaiseDamage {
        amount: QuantityRecord,
        #[serde(default)]
        receiver_percent: BTreeMap<String, u16>,
        seconds: QuantityRecord,
    },
    RaiseMaximumLife {
        percent: QuantityRecord,
        seconds: QuantityRecord,
    },
    ManaShield {
        percent: QuantityRecord,
        mana_percent: u16,
        seconds: QuantityRecord,
    },
    ReduceDamage {
        percent: QuantityRecord,
        seconds: QuantityRecord,
    },
    RaiseLeftHandDamage {
        percent: QuantityRecord,
        seconds: QuantityRecord,
    },
    Teleport {
        reach: u8,
    },
}

/// Turns the records of one skill's effect into the rule, checking them against its classes.
pub(super) struct Reading<'a> {
    pub(super) classes: &'a [ClassData],
    pub(super) admitted: &'a [ClassRequirement],
}

impl Reading<'_> {
    /// What the effect does, or why the server cannot use it.
    pub(super) fn action(&self, effect: &EffectRecord, target: SkillTarget) -> Result<SkillAction, String> {
        let action = self.read(effect)?;
        // Without parties, only a heal and the two raises reach somebody else.
        let (reaches, kind) = match action {
            SkillAction::Teleport { .. } => (SkillTarget::Cell, "cell"),
            SkillAction::Support(Support::Heal(_) | Support::RaiseDefense(_) | Support::RaiseDamage(_)) => {
                (SkillTarget::Ally, "ally")
            }
            _ => (SkillTarget::Caster, "self"),
        };
        if target != reaches {
            return Err(format!("the effect needs target kind {kind:?}"));
        }
        Ok(action)
    }

    fn read(&self, effect: &EffectRecord) -> Result<SkillAction, String> {
        let support = match effect {
            EffectRecord::Teleport { reach } => return Ok(SkillAction::Teleport { reach: *reach }),
            EffectRecord::Heal { amount } => Support::Heal(self.quantity("amount", amount)?),
            EffectRecord::RaiseDefense {
                amount,
                receiver_percent,
                seconds,
            } => Support::RaiseDefense(self.raise(amount, receiver_percent, seconds)?),
            EffectRecord::RaiseDamage {
                amount,
                receiver_percent,
                seconds,
            } => Support::RaiseDamage(self.raise(amount, receiver_percent, seconds)?),
            EffectRecord::RaiseMaximumLife { percent, seconds } => Support::Fortitude(Fortitude {
                percent: self.quantity("percent", percent)?,
                seconds: self.seconds(seconds)?,
            }),
            EffectRecord::ManaShield {
                percent,
                mana_percent,
                seconds,
            } => Support::Barrier(Barrier {
                percent: self.quantity("percent", percent)?,
                mana_cost_percent: *mana_percent,
                seconds: self.seconds(seconds)?,
            }),
            EffectRecord::ReduceDamage { percent, seconds } => Support::Halving(self.guard(percent, seconds)?),
            EffectRecord::RaiseLeftHandDamage { percent, seconds } => {
                Support::CriticalIncrease(self.left_hand(percent, seconds)?)
            }
        };
        Ok(SkillAction::Support(support))
    }

    fn quantity(&self, field: &str, record: &QuantityRecord) -> Result<Quantity, String> {
        let quantity = record
            .0
            .quantity(self.classes)
            .map_err(|class| format!("unknown class {class:?}"))?;
        match unusable_terms(field, &quantity, self.admitted) {
            Some(problem) => Err(problem),
            None => Ok(quantity),
        }
    }

    /// The terms of each admitted class, or the common ones when the skill has none.
    fn terms_in_use<'q>(&'q self, quantity: &'q Quantity) -> impl Iterator<Item = Terms> + 'q {
        let common = self.admitted.is_empty().then_some(quantity.terms);
        let classes = self.admitted.iter().map(|class| quantity.terms_for(&class.key));
        common.into_iter().chain(classes)
    }

    fn seconds(&self, record: &QuantityRecord) -> Result<Quantity, String> {
        let seconds = self.quantity("seconds", record)?;
        if self.terms_in_use(&seconds).any(|terms| terms.support_ceiling() == 0) {
            return Err("seconds must not be zero".to_owned());
        }
        Ok(seconds)
    }

    fn raise(
        &self,
        amount: &QuantityRecord,
        receiver_percent: &BTreeMap<String, u16>,
        seconds: &QuantityRecord,
    ) -> Result<Raise, String> {
        let declared = |named: &String| self.classes.iter().any(|class| class.key.0 == *named);
        if let Some(class) = receiver_percent.keys().find(|named| !declared(named)) {
            return Err(format!("unknown class {class:?}"));
        }
        let class_percents = receiver_percent
            .iter()
            .map(|(class, &percent)| (ClassKey(class.clone()), percent))
            .collect();
        Ok(Raise {
            amount: self.quantity("amount", amount)?,
            seconds: self.seconds(seconds)?,
            class_percents,
        })
    }

    fn guard(&self, percent: &QuantityRecord, seconds: &QuantityRecord) -> Result<Halving, String> {
        let percent = self.quantity("percent", percent)?;
        if self.terms_in_use(&percent).any(|terms| terms.support_ceiling() > 100) {
            return Err("percent must not exceed 100".to_owned());
        }
        Ok(Halving {
            percent,
            seconds: self.seconds(seconds)?,
        })
    }

    fn left_hand(&self, percent: &QuantityRecord, seconds: &QuantityRecord) -> Result<CriticalIncrease, String> {
        let percent = self.quantity("percent", percent)?;
        if self.terms_in_use(&percent).any(|terms| terms.base < Some(100)) {
            return Err("percent must be at least 100".to_owned());
        }
        Ok(CriticalIncrease {
            percent,
            seconds: self.seconds(seconds)?,
        })
    }
}
