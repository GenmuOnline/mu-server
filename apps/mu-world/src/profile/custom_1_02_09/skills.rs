use game::skills::{SkillCatalog, SkillChange, SkillKey, SkillPlace};
use game::{Fact, PlayerId};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::ListedSkill;
use protocol::profiles::custom_1_02_09::game::{SkillList, SkillShown};

#[derive(Debug, thiserror::Error)]
pub(crate) enum SkillPacketError {
    #[error("skill {} has no client number", .0.0)]
    Unnumbered(SkillKey),
    #[error(transparent)]
    Write(#[from] WriteError),
}

fn listed(catalog: &SkillCatalog, place: &SkillPlace) -> Result<ListedSkill, SkillPacketError> {
    let kind = catalog
        .get(&place.skill.0)
        .ok_or_else(|| SkillPacketError::Unnumbered(place.skill.clone()))?;
    Ok(ListedSkill {
        position: place.position,
        skill: kind.client.number,
        level: place.level,
    })
}

pub(crate) fn skill_list(catalog: &SkillCatalog, places: &[SkillPlace]) -> Result<Packet, SkillPacketError> {
    let entries = places
        .iter()
        .map(|place| listed(catalog, place))
        .collect::<Result<_, _>>()?;
    Ok(SkillList::Full(entries).write()?)
}

pub(crate) fn skill_addition(catalog: &SkillCatalog, place: &SkillPlace) -> Result<Packet, SkillPacketError> {
    Ok(SkillList::Added(listed(catalog, place)?).write()?)
}

pub(crate) fn skill_change(catalog: &SkillCatalog, change: &SkillChange) -> Result<Packet, SkillPacketError> {
    match change {
        SkillChange::Added(place) => skill_addition(catalog, place),
        SkillChange::Removed(place) => Ok(SkillList::Removed(listed(catalog, place)?).write()?),
    }
}

/// The echo of a cast; the high bit of the target says that the skill was not resisted.
pub(super) fn skill_shown(
    fact: &Fact,
    appearance: impl Fn(PlayerId) -> Option<(u16, [u8; 17])>,
) -> Vec<Result<Packet, WriteError>> {
    let Fact::SkillCast {
        who,
        skill,
        target,
        succeeded,
        ..
    } = *fact
    else {
        return Vec::new();
    };
    let success = if succeeded { 0x8000 } else { 0 };
    appearance(who)
        .map(|(source, _)| {
            SkillShown {
                skill,
                source,
                target: target | success,
            }
            .write()
        })
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use game::ClassKey;
    use game::items::ClassRequirement;
    use game::skills::{
        ClientSkill, SkillCatalog, SkillChange, SkillDamage, SkillKey, SkillKind, SkillPlace, SkillRequirements,
        SkillTarget,
    };

    fn catalog() -> SkillCatalog {
        let mut catalog = SkillCatalog::default();
        catalog
            .insert(SkillKind {
                key: SkillKey("cyclone".to_owned()),
                client: ClientSkill { number: 22 },
                requires: SkillRequirements::default(),
                mana: 0,
                ag: 0,
                range: 2,
                classes: vec![ClassRequirement {
                    key: ClassKey("dark_knight".to_owned()),
                    promoted: false,
                }],
                target: SkillTarget::Enemy,
                damage: SkillDamage::Magic { base: 0, element: None },
            })
            .unwrap();
        catalog
    }

    fn place(key: &str) -> SkillPlace {
        SkillPlace {
            position: 4,
            skill: SkillKey(key.to_owned()),
            level: 13,
        }
    }

    #[test]
    fn a_removed_skill_keeps_the_level_it_had() {
        let removed = SkillChange::Removed(place("cyclone"));
        let packet = super::skill_change(&catalog(), &removed).unwrap();
        assert_eq!(packet.as_bytes(), [0xC1, 8, 0xF3, 0x11, 0xFF, 4, 22, 0x68]);
    }

    #[test]
    fn a_skill_without_a_client_number_is_an_error_and_never_left_out() {
        let listed = super::skill_list(&catalog(), &[place("cyclone"), place("nova")]);
        assert!(
            matches!(&listed, Err(super::SkillPacketError::Unnumbered(key)) if key.0 == "nova"),
            "{listed:?}"
        );
    }
}
