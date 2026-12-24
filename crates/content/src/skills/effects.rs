use std::collections::BTreeMap;

use game::ClassKey;
use game::items::ClassRequirement;
use game::skills::{Quantity, SkillTarget, Terms};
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
}

/// Turns the records of one skill's effect into the rule, checking them against its classes.
pub(super) struct Reading<'a> {
    pub(super) classes: &'a [ClassData],
    pub(super) admitted: &'a [ClassRequirement],
}

impl Reading<'_> {
    /// The effect, or why the server cannot use it.
    pub(super) fn support(&self, effect: &EffectRecord, target: SkillTarget) -> Result<Support, String> {
        let support = self.read(effect)?;
        // Without parties, only a heal and the two raises reach somebody else.
        let reaches = match support {
            Support::Heal(_) | Support::RaiseDefense(_) | Support::RaiseDamage(_) => SkillTarget::Ally,
            _ => SkillTarget::Caster,
        };
        if target != reaches {
            let kind = if reaches == SkillTarget::Ally { "ally" } else { "self" };
            return Err(format!("the effect needs target kind {kind:?}"));
        }
        Ok(support)
    }

    fn read(&self, effect: &EffectRecord) -> Result<Support, String> {
        Ok(match effect {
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
        })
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

    fn seconds(&self, record: &QuantityRecord) -> Result<Quantity, String> {
        let seconds = self.quantity("seconds", record)?;
        let nothing = |terms: Terms| {
            let grows = terms.per_skill_level.is_some()
                || terms.strength_divisor.is_some()
                || terms.agility_divisor.is_some()
                || terms.vitality_divisor.is_some()
                || terms.energy_divisor.is_some();
            !grows && terms.base.unwrap_or_default() == 0
        };
        if self.admitted.iter().any(|class| nothing(seconds.terms_for(&class.key))) {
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
        let above = |class: &ClassRequirement| percent.terms_for(&class.key).base > Some(100);
        if self.admitted.iter().any(above) {
            return Err("percent must not exceed 100".to_owned());
        }
        Ok(Halving {
            percent,
            seconds: self.seconds(seconds)?,
        })
    }

    fn left_hand(&self, percent: &QuantityRecord, seconds: &QuantityRecord) -> Result<CriticalIncrease, String> {
        let percent = self.quantity("percent", percent)?;
        let below = |class: &ClassRequirement| percent.terms_for(&class.key).base < Some(100);
        if self.admitted.iter().any(below) {
            return Err("percent must be at least 100".to_owned());
        }
        Ok(CriticalIncrease {
            percent,
            seconds: self.seconds(seconds)?,
        })
    }
}
