use std::num::NonZeroU16;

use sqlx::PgConnection;

use super::{CharacterId, read_integer};
use crate::database::Database;
use crate::error::{StorageError, classify};
use crate::{InventoryChange, InventoryOperation, ItemId, ItemPosition, OperationId};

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

impl InventoryOperation {
    /// Spends the item that teaches a skill and saves the skill, both or neither.
    pub fn learn_from_item(id: OperationId, item: ItemId, at: ItemPosition, skill: StoredSkill) -> Self {
        Self {
            id,
            changes: vec![InventoryChange::LearnSkill { id: item, at, skill }],
        }
    }
}

/// Whether one command teaches more than once, which its free-place check cannot see.
pub(crate) fn teaches_more_than_once(changes: &[InventoryChange]) -> bool {
    let learning = |change: &&InventoryChange| matches!(change, InventoryChange::LearnSkill { .. });
    changes.iter().filter(learning).nth(1).is_some()
}

/// Whether every skill to learn is still unknown and its place empty.
pub(crate) async fn places_free(
    connection: &mut PgConnection,
    changes: &[InventoryChange],
) -> Result<bool, StorageError> {
    for change in changes {
        let InventoryChange::LearnSkill { at, skill, .. } = change else {
            continue;
        };
        let taken = sqlx::query_scalar!(
            r#"SELECT EXISTS (
                   SELECT 1 FROM character_skills WHERE character_id = $1 AND (skill_key = $2 OR position = $3)
               ) AS "taken!""#,
            at.character.0,
            &skill.key,
            i16::from(skill.position),
        )
        .fetch_one(&mut *connection)
        .await
        .map_err(|error| classify("check_skill_place", &error))?;
        if taken {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) async fn insert_skill(
    connection: &mut PgConnection,
    character: CharacterId,
    skill: &StoredSkill,
) -> Result<(), StorageError> {
    sqlx::query!(
        "INSERT INTO character_skills (character_id, skill_key, position, level) VALUES ($1, $2, $3, $4)",
        character.0,
        &skill.key,
        i16::from(skill.position),
        i16::from(skill.level),
    )
    .execute(connection)
    .await
    .map_err(|error| classify("insert_skill", &error))?;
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

    /// Saved skills at or beyond `places`, or not among `known`, with their owners.
    pub async fn misfit_skills(
        &self,
        places: u8,
        known: &[&str],
        max_rows: NonZeroU16,
    ) -> Result<Vec<(CharacterId, StoredSkill)>, StorageError> {
        let known: Vec<String> = known.iter().copied().map(str::to_owned).collect();
        sqlx::query!(
            "SELECT character_id, skill_key, position, level FROM character_skills
             WHERE position >= $1 OR skill_key <> ALL($2)
             ORDER BY character_id, position
             LIMIT $3",
            i16::from(places),
            &known,
            i64::from(max_rows.get()),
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

#[cfg(test)]
mod tests;
