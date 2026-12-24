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
        SkillChange::Removed(place) => SkillList::Removed(listed(place)).write(),
    }
}

#[cfg(test)]
mod tests {
    use game::skills::{SkillChange, SkillPlace};

    #[test]
    fn a_removed_skill_keeps_the_level_it_had() {
        let removed = SkillChange::Removed(SkillPlace {
            position: 4,
            number: 22,
            level: 13,
        });
        let packet = super::skill_change(removed).unwrap();
        assert_eq!(packet.as_bytes(), [0xC1, 8, 0xF3, 0x11, 0xFF, 4, 22, 0x68]);
    }
}
