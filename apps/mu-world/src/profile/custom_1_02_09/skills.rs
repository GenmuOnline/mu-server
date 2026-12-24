use game::skills::{SkillChange, SkillPlace};
use game::{Fact, PlayerId};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::ListedSkill;
use protocol::profiles::custom_1_02_09::game::{SkillList, SkillShown};

fn listed(place: SkillPlace) -> ListedSkill {
    ListedSkill {
        position: place.position,
        skill: place.number,
        level: place.level,
    }
}

pub(crate) fn skill_list(places: &[SkillPlace]) -> Result<Packet, WriteError> {
    SkillList::Full(places.iter().copied().map(listed).collect()).write()
}

pub(crate) fn skill_addition(place: SkillPlace) -> Result<Packet, WriteError> {
    SkillList::Added(listed(place)).write()
}

pub(crate) fn skill_change(change: SkillChange) -> Result<Packet, WriteError> {
    match change {
        SkillChange::Added(place) => skill_addition(place),
        SkillChange::Removed(place) => SkillList::Removed(listed(place)).write(),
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
