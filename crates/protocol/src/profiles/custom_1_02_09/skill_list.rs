use crate::Packet;
use crate::profiles::WriteError;
use crate::profiles::wire::count;

const CODE: u8 = 0xF3;
const SUBCODE: u8 = 0x11;
const ADDED: u8 = 0xFE;
const REMOVED: u8 = 0xFF;
// The level shares its byte with three bits of the skill number.
const HIGHEST_LEVEL: u8 = 31;

/// One occupied place of a character's skill list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListedSkill {
    pub position: u8,
    pub skill: u8,
    pub level: u8,
}

/// What the server says about the skills a character has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillList {
    Full(Vec<ListedSkill>),
    Added(ListedSkill),
    Removed(ListedSkill),
}

impl SkillList {
    pub fn write(&self) -> Result<Packet, WriteError> {
        let mut body = vec![SUBCODE];
        match self {
            Self::Full(skills) => {
                body.push(count("SkillList", "skills", skills.len())?);
                for listed in skills {
                    body.extend([listed.position, listed.skill, level_byte(listed)? | (listed.skill % 8)]);
                }
            }
            Self::Added(listed) => body.extend([ADDED, listed.position, listed.skill, level_byte(listed)?]),
            Self::Removed(listed) => body.extend([REMOVED, listed.position, listed.skill, level_byte(listed)?]),
        }
        Ok(Packet::short(CODE, &body)?)
    }
}

fn level_byte(listed: &ListedSkill) -> Result<u8, WriteError> {
    if listed.level > HIGHEST_LEVEL {
        return Err(WriteError::ValueTooBig {
            message: "SkillList",
            field: "level",
            value: listed.level,
            max: HIGHEST_LEVEL,
        });
    }
    Ok(listed.level << 3)
}
