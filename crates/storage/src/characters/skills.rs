use sqlx::PgConnection;

use super::{CharacterId, read_integer};
use crate::database::Database;
use crate::error::{StorageError, classify};

/// A learned skill as it is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSkill {
    pub key: String,
    pub position: u8,
    pub level: u8,
}

impl StoredSkill {
    fn read(key: String, position: i16, level: i16) -> Result<Self, StorageError> {
        Ok(Self {
            key,
            position: read_integer("character_skills.position", position)?,
            level: read_integer("character_skills.level", level)?,
        })
    }
}

pub(super) async fn grant_starting_skills(
    connection: &mut PgConnection,
    character: CharacterId,
    skills: &[&str],
) -> Result<(), StorageError> {
    // Characters created without skills must not depend on the table, as older schemas show.
    if skills.is_empty() {
        return Ok(());
    }
    let keys: Vec<String> = skills.iter().copied().map(str::to_owned).collect();
    sqlx::query!(
        "INSERT INTO character_skills (character_id, skill_key, position)
         SELECT $1, key, (place - 1)::smallint
         FROM unnest($2::text[]) WITH ORDINALITY AS starting(key, place)",
        character.0,
        &keys,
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
            "SELECT skill_key, position, level FROM character_skills
             WHERE character_id = $1 ORDER BY position",
            character.0,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| classify("load_skills", &error))?
        .into_iter()
        .map(|row| StoredSkill::read(row.skill_key, row.position, row.level))
        .collect()
    }

    /// Saves a skill in a free place; false when the skill is known or the place taken.
    pub async fn learn_skill(&self, character: CharacterId, skill: &StoredSkill) -> Result<bool, StorageError> {
        let inserted = sqlx::query!(
            "INSERT INTO character_skills (character_id, skill_key, position, level)
             SELECT $1, $2, $3, $4
             WHERE NOT EXISTS (
                 SELECT 1 FROM character_skills
                 WHERE character_id = $1 AND (skill_key = $2 OR position = $3)
             )",
            character.0,
            &skill.key,
            i16::from(skill.position),
            i16::from(skill.level),
        )
        .execute(&self.pool)
        .await;
        match inserted {
            Ok(inserted) => Ok(inserted.rows_affected() == 1),
            // Another writer committed the skill or the place after the check saw them free.
            Err(sqlx::Error::Database(refusal)) if refusal.is_unique_violation() => Ok(false),
            Err(error) => Err(classify("learn_skill", &error)),
        }
    }

    /// Saved skills at or beyond `places`, or not among `learnable`, with their owners.
    pub async fn misfit_skills(
        &self,
        places: u8,
        learnable: &[&str],
    ) -> Result<Vec<(CharacterId, StoredSkill)>, StorageError> {
        let learnable: Vec<String> = learnable.iter().copied().map(str::to_owned).collect();
        sqlx::query!(
            "SELECT character_id, skill_key, position, level FROM character_skills
             WHERE position >= $1 OR skill_key <> ALL($2)
             ORDER BY character_id, position
             LIMIT 20",
            i16::from(places),
            &learnable,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| classify("misfit_skills", &error))?
        .into_iter()
        .map(|row| {
            let skill = StoredSkill::read(row.skill_key, row.position, row.level)?;
            Ok((CharacterId(row.character_id), skill))
        })
        .collect()
    }
}
