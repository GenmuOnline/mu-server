use std::collections::BTreeSet;

use sqlx::PgConnection;

use super::{CharacterId, read_integer};
use crate::database::Database;
use crate::error::{StorageError, classify};
use crate::{InventoryChange, InventoryOperation, ItemId, ItemPosition, OperationId};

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

impl InventoryOperation {
    /// Spends the item that teaches a skill and saves the skill, both or neither.
    pub fn learn_from_item(id: OperationId, item: ItemId, at: ItemPosition, skill: StoredSkill) -> Self {
        Self {
            id,
            changes: vec![
                InventoryChange::Destroy { id: item, at },
                InventoryChange::LearnSkill {
                    character: at.character,
                    skill,
                },
            ],
        }
    }
}

/// Whether one command teaches a character more than once, which its free-place check cannot see.
pub(crate) fn repeats_student(changes: &[InventoryChange]) -> bool {
    let mut students = BTreeSet::new();
    changes
        .iter()
        .any(|change| matches!(change, InventoryChange::LearnSkill { character, .. } if !students.insert(character.0)))
}

/// Whether every skill to learn is still unknown and its place empty.
pub(crate) async fn places_free(
    connection: &mut PgConnection,
    changes: &[InventoryChange],
) -> Result<bool, StorageError> {
    for change in changes {
        let InventoryChange::LearnSkill { character, skill } = change else {
            continue;
        };
        let taken = sqlx::query_scalar!(
            r#"SELECT EXISTS (
                   SELECT 1 FROM character_skills WHERE character_id = $1 AND (skill_number = $2 OR position = $3)
               ) AS "taken!""#,
            character.0,
            i16::from(skill.number),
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
    skill: StoredSkill,
) -> Result<(), StorageError> {
    sqlx::query!(
        "INSERT INTO character_skills (character_id, skill_number, position, level) VALUES ($1, $2, $3, $4)",
        character.0,
        i16::from(skill.number),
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
                number: read_integer("character_skills.skill_number", row.skill_number)?,
                position: read_integer("character_skills.position", row.position)?,
                level: read_integer("character_skills.level", row.level)?,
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
        .await;
        match inserted {
            Ok(inserted) => Ok(inserted.rows_affected() == 1),
            // Another writer committed the skill or the place after the check saw them free.
            Err(sqlx::Error::Database(refusal)) if refusal.is_unique_violation() => Ok(false),
            Err(error) => Err(classify("learn_skill", &error)),
        }
    }

    /// Saved skills at or beyond `places`, or among `unlearnable`, with their owners.
    pub async fn misfit_skills(
        &self,
        places: u8,
        unlearnable: &[u8],
    ) -> Result<Vec<(CharacterId, StoredSkill)>, StorageError> {
        let unlearnable: Vec<i16> = unlearnable.iter().copied().map(i16::from).collect();
        sqlx::query!(
            "SELECT character_id, skill_number, position, level FROM character_skills
             WHERE position >= $1 OR skill_number = ANY($2)
             ORDER BY character_id, position
             LIMIT 20",
            i16::from(places),
            &unlearnable,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| classify("misfit_skills", &error))?
        .into_iter()
        .map(|row| {
            let skill = StoredSkill {
                number: read_integer("character_skills.skill_number", row.skill_number)?,
                position: read_integer("character_skills.position", row.position)?,
                level: read_integer("character_skills.level", row.level)?,
            };
            Ok((CharacterId(row.character_id), skill))
        })
        .collect()
    }

    /// Every skill number some character has saved, in order.
    pub async fn saved_skill_numbers(&self) -> Result<Vec<u8>, StorageError> {
        sqlx::query_scalar!("SELECT DISTINCT skill_number FROM character_skills ORDER BY skill_number")
            .fetch_all(&self.pool)
            .await
            .map_err(|error| classify("saved_skill_numbers", &error))?
            .into_iter()
            .map(|number| read_integer("character_skills.skill_number", number))
            .collect()
    }
}

#[cfg(test)]
mod tests;
