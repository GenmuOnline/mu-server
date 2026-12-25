use game::skills::{SkillCatalog, SkillChange, SkillKey, SkillPlace};
use game::{Buffs, CastTarget, Fact, PlayerId};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::ListedSkill;
use protocol::profiles::custom_1_02_09::game::{AreaSkillShown, SkillCancelled, SkillList, SkillShown};

// The client's numbers of the two skills it does not treat like the rest.
const SHIELD_DEFENSE: u8 = 18;
const CRITICAL_INCREASE: u8 = 64;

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

/// An item's spell the catalog lacks keeps its 1.02i number, unless another skill took it.
fn shown_number(catalog: &SkillCatalog, key: &SkillKey) -> Option<u8> {
    if let Some(kind) = catalog.get(&key.0) {
        return Some(kind.client.number);
    }
    let original = match key.0.as_str() {
        "poison" => 1,
        "ice" => 7,
        _ => return None,
    };
    catalog.by_client_number(original).is_none().then_some(original)
}

/// The bit the client reads in an appearance for each skill that stays on a player.
fn effect_mark(number: u8) -> u32 {
    match number {
        16 => 0x100,
        27 => 0x8,
        28 => 0x4,
        48 => 0x10,
        CRITICAL_INCREASE => 0x800,
        _ => 0,
    }
}

/// The marks of everything active on a player who comes into view.
pub(super) fn effect_marks(catalog: &SkillCatalog, buffs: &Buffs) -> u32 {
    buffs
        .active()
        .filter_map(|key| shown_number(catalog, key))
        .fold(0, |marks, number| marks | effect_mark(number))
}

/// The notices that end these skills on the player the client knows by `key`.
pub(crate) fn cancellations(catalog: &SkillCatalog, ended: &[SkillKey], key: u16) -> Vec<Result<Packet, WriteError>> {
    ended
        .iter()
        .filter_map(|skill| shown_number(catalog, skill))
        // The client ends the shield defense by itself.
        .filter(|&skill| skill != SHIELD_DEFENSE)
        .map(|skill| SkillCancelled { skill, key }.write())
        .collect()
}

/// Whether the cast is a shield defense, which the client shows as an action and not as a skill.
pub(super) fn raises_shield(catalog: &SkillCatalog, skill: &SkillKey) -> bool {
    shown_number(catalog, skill) == Some(SHIELD_DEFENSE)
}

/// The echo of a cast; the high bit of the target says that the skill was not resisted.
pub(super) fn skill_shown(
    fact: &Fact,
    catalog: &SkillCatalog,
    appearance: impl Fn(PlayerId) -> Option<(u16, [u8; 17])>,
) -> Vec<Result<Packet, WriteError>> {
    let Fact::SkillCast {
        to,
        who,
        skill,
        target,
        succeeded,
        ..
    } = fact
    else {
        return Vec::new();
    };
    let (who, target, succeeded) = (*who, *target, *succeeded);
    let Some(skill) = shown_number(catalog, skill) else {
        return Vec::new();
    };
    // Only its receiver gets the success bit, so that the animation plays once.
    let marked = succeeded && (skill != CRITICAL_INCREASE || *to == who);
    let success = if marked { 0x8000 } else { 0 };
    let target = match target {
        CastTarget::Monster(number) => Some(number),
        CastTarget::Player(player) => appearance(player).map(|(number, _)| number),
    };
    appearance(who)
        .zip(target)
        .map(|((source, _), target)| {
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

/// The announcement of an area skill, for its caster and for those who see them.
pub(super) fn area_skill_shown(
    fact: &Fact,
    catalog: &SkillCatalog,
    appearance: impl Fn(PlayerId) -> Option<(u16, [u8; 17])>,
) -> Vec<Result<Packet, WriteError>> {
    let Fact::AreaSkillCast {
        who,
        skill,
        cell,
        heading,
        ..
    } = fact
    else {
        return Vec::new();
    };
    let Some(skill) = shown_number(catalog, skill) else {
        return Vec::new();
    };
    appearance(*who)
        .map(|(source, _)| {
            AreaSkillShown {
                skill,
                source,
                x: cell.x,
                y: cell.y,
                heading: *heading,
            }
            .write()
        })
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::skill_shown;
    use game::items::ClassRequirement;
    use game::skills::{
        ClientSkill, SkillAction, SkillCatalog, SkillChange, SkillDamage, SkillKey, SkillKind, SkillPlace,
        SkillRequirements, SkillTarget,
    };
    use game::{CastTarget, ClassKey, Fact, PlayerId};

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
                action: SkillAction::Damage(SkillDamage::Magic { base: 0, element: None }),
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

    /// The number in the echo of a cast that shows this key.
    fn echoed(catalog: &SkillCatalog, key: &str) -> Option<u8> {
        let fact = Fact::SkillCast {
            to: PlayerId::default(),
            who: PlayerId::default(),
            skill: SkillKey(key.to_owned()),
            target: CastTarget::Monster(5),
            succeeded: true,
        };
        let packets = skill_shown(&fact, catalog, |_| Some((1, [0; 17])));
        let packet = packets.into_iter().next()?.expect("a writable echo");
        Some(packet.as_bytes()[3])
    }

    fn numbered(skills: &[(&str, u8)]) -> SkillCatalog {
        let mut numbered = SkillCatalog::default();
        let cyclone = catalog().get("cyclone").expect("cyclone").clone();
        for &(key, number) in skills {
            let kind = SkillKind {
                key: SkillKey(key.to_owned()),
                client: ClientSkill { number },
                ..cyclone.clone()
            };
            numbered.insert(kind).expect("distinct skills");
        }
        numbered
    }

    #[test]
    fn a_cast_skill_is_shown_by_its_number_in_the_catalog() {
        assert_eq!(echoed(&numbered(&[("cyclone", 90)]), "cyclone"), Some(90));
    }

    #[test]
    fn the_spell_of_an_item_takes_the_number_the_catalog_gives_it() {
        let catalog = numbered(&[("poison", 90), ("ice", 91)]);
        assert_eq!(
            (echoed(&catalog, "poison"), echoed(&catalog, "ice")),
            (Some(90), Some(91))
        );
    }

    #[test]
    fn a_spell_the_catalog_lacks_keeps_its_1_02i_number() {
        let catalog = numbered(&[("cyclone", 22)]);
        assert_eq!(
            (echoed(&catalog, "poison"), echoed(&catalog, "ice")),
            (Some(1), Some(7))
        );
    }

    #[test]
    fn a_spell_is_not_shown_with_the_number_another_skill_took() {
        let catalog = numbered(&[("cyclone", 7)]);
        assert_eq!(echoed(&catalog, "ice"), None);
    }
}
