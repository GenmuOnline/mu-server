use sqlx::PgConnection;

use super::{CharacterId, read_integer};
use crate::database::Database;
use crate::error::{StorageError, classify};

/// A learned skill as it is saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredSkill {
    pub number: u8,
    pub position: u8,
    pub level: u8,
}

pub(super) async fn grant_starting_skills(
    connection: &mut PgConnection,
    character: CharacterId,
    skills: &[u8],
) -> Result<(), StorageError> {
    // Characters created without skills must not depend on the table, as older schemas show.
    if skills.is_empty() {
        return Ok(());
    }
    let numbers: Vec<i16> = skills.iter().copied().map(i16::from).collect();
    sqlx::query!(
        "INSERT INTO character_skills (character_id, skill_number, position)
         SELECT $1, number, (place - 1)::smallint
         FROM unnest($2::smallint[]) WITH ORDINALITY AS starting(number, place)",
        character.0,
        &numbers,
    )
    .execute(connection)
    .await
    .map_err(|error| classify("grant_starting_skills", &error))?;
    Ok(())
}

impl Database {
    /// The learned skills of a character, in list order.
    pub async fn load_skills(&self, character: CharacterId) -> Result<Vec<StoredSkill>, StorageError> {
        sqlx::query!(
            "SELECT skill_number, position, level FROM character_skills
             WHERE character_id = $1 ORDER BY position",
            character.0,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| classify("load_skills", &error))?
        .into_iter()
        .map(|row| {
            Ok(StoredSkill {
                number: read_integer("skill_number", row.skill_number)?,
                position: read_integer("position", row.position)?,
                level: read_integer("level", row.level)?,
            })
        })
        .collect()
    }

    /// Saves a skill in a free place; false when the skill is known or the place taken.
    pub async fn learn_skill(&self, character: CharacterId, skill: StoredSkill) -> Result<bool, StorageError> {
        let inserted = sqlx::query!(
            "INSERT INTO character_skills (character_id, skill_number, position, level)
             SELECT $1, $2, $3, $4
             WHERE NOT EXISTS (
                 SELECT 1 FROM character_skills
                 WHERE character_id = $1 AND (skill_number = $2 OR position = $3)
             )",
            character.0,
            i16::from(skill.number),
            i16::from(skill.position),
            i16::from(skill.level),
        )
        .execute(&self.pool)
        .await
        .map_err(|error| classify("learn_skill", &error))?;
        Ok(inserted.rows_affected() == 1)
    }

    /// Every skill number some character has saved, in order.
    pub async fn saved_skill_numbers(&self) -> Result<Vec<u8>, StorageError> {
        sqlx::query_scalar!("SELECT DISTINCT skill_number FROM character_skills ORDER BY skill_number")
            .fetch_all(&self.pool)
            .await
            .map_err(|error| classify("saved_skill_numbers", &error))?
            .into_iter()
            .map(|number| read_integer("skill_number", number))
            .collect()
    }
}
