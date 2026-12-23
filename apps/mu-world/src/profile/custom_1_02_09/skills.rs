use game::skills::{SkillChange, SkillPlace};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::ListedSkill;
use protocol::profiles::custom_1_02_09::game::SkillList;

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
        SkillChange::Removed(place) => SkillList::Removed {
            position: place.position,
            skill: place.number,
        }
        .write(),
    }
}
