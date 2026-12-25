use sqlx::PgPool;

use super::playing;
use crate::{
    AccountId, AfterSave, CharacterSave, Database, PositionSave, Recovery, RunId, SaveResult, SaveVersion,
    SessionToken, StatPoints, StorageError, StoredCharacter,
};

const SPENT: StatPoints = StatPoints {
    level: 1,
    strength: 32,
    agility: 20,
    vitality: 25,
    energy: 10,
    command: 7,
    unspent_stat_points: 4,
};

fn milestone(position: PositionSave) -> CharacterSave {
    CharacterSave {
        position,
        condition: None,
        stat_points: Some(SPENT),
    }
}

async fn spend(
    database: &Database,
    run: RunId,
    token: SessionToken,
    position: PositionSave,
) -> Result<SaveResult, StorageError> {
    database
        .save_character(run, token, milestone(position), AfterSave::KeepPlaying)
        .await
}

async fn anna(database: &Database, owner: AccountId) -> StoredCharacter {
    database.load_character(owner, "Anna").await.unwrap().unwrap()
}

fn points(character: &StoredCharacter) -> StatPoints {
    StatPoints {
        level: character.level,
        strength: character.strength,
        agility: character.agility,
        vitality: character.vitality,
        energy: character.energy,
        command: character.command,
        unspent_stat_points: character.unspent_stat_points,
    }
}

#[sqlx::test]
async fn a_stat_milestone_stores_the_attributes_and_the_free_points_at_once(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, position) = playing(&database).await;

    let saved = spend(&database, run, token, position).await.unwrap();

    assert_eq!(saved, SaveResult::Saved(SaveVersion(1)));
    let after = anna(&database, owner).await;
    assert_eq!(points(&after), SPENT);
    assert_eq!(after.save_version, SaveVersion(1));
}

#[sqlx::test]
async fn a_stat_milestone_keeps_the_life_mana_and_experience_stored(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, position) = playing(&database).await;
    let before = anna(&database, owner).await;

    spend(&database, run, token, position).await.unwrap();

    let after = anna(&database, owner).await;
    assert_eq!(
        (after.current_health, after.current_mana, after.experience),
        (before.current_health, before.current_mana, before.experience)
    );
}

#[sqlx::test]
async fn an_unwritten_stat_milestone_is_told_apart_from_a_written_one(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, position) = playing(&database).await;
    let attempt = milestone(position);

    let before = database.recover_character(run, token, attempt).await.unwrap();
    spend(&database, run, token, position).await.unwrap();
    let after = database.recover_character(run, token, attempt).await.unwrap();

    assert_eq!(before, Recovery::NotCommitted);
    assert_eq!(after, Recovery::Committed(SaveVersion(1)));
    assert_eq!(anna(&database, owner).await.unspent_stat_points, 4);
}

#[sqlx::test]
async fn retrying_a_stat_milestone_cannot_spend_it_twice(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, position) = playing(&database).await;
    spend(&database, run, token, position).await.unwrap();

    let retried = spend(&database, run, token, position).await.unwrap();

    assert_eq!(retried, SaveResult::Stale);
    assert_eq!(points(&anna(&database, owner).await), SPENT);
}

#[sqlx::test]
async fn a_next_revision_with_other_points_is_not_taken_for_the_milestone(pool: PgPool) {
    let database = Database { pool };
    let (_, run, token, position) = playing(&database).await;
    database
        .save_position(run, token, position, AfterSave::KeepPlaying)
        .await
        .unwrap();

    let recovered = database
        .recover_character(run, token, milestone(position))
        .await
        .unwrap();

    assert_eq!(recovered, Recovery::Stale);
}
