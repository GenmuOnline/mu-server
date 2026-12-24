use sqlx::PgPool;

use super::playing;
use crate::{
    AccountId, AfterSave, CharacterCondition, CharacterSave, Database, PositionSave, Recovery, SaveResult, SaveVersion,
    StatPoints,
};

const HURT: CharacterCondition = CharacterCondition {
    experience: Some(1_432_142),
    health: 12.5,
    mana: 3.25,
};

fn hurt(position: PositionSave) -> CharacterSave {
    CharacterSave {
        position,
        condition: Some(HURT),
        stat_points: None,
    }
}

async fn stored(database: &Database, owner: AccountId) -> (u64, f32, f32) {
    let character = database.load_character(owner, "Anna").await.unwrap().unwrap();
    (character.experience, character.current_health, character.current_mana)
}

#[sqlx::test]
async fn the_condition_is_saved_with_the_position_and_recovered(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;

    let result = database
        .save_character(run, token, hurt(save), AfterSave::KeepPlaying)
        .await
        .unwrap();

    assert_eq!(result, SaveResult::Saved(SaveVersion(1)));
    assert_eq!(stored(&database, owner).await, (1_432_142, 12.5, 3.25));
    assert_eq!(
        database.recover_character(run, token, hurt(save)).await.unwrap(),
        Recovery::Committed(SaveVersion(1))
    );
}

#[sqlx::test]
async fn a_new_condition_in_the_same_cell_is_a_new_revision(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    database
        .save_position(run, token, save, AfterSave::KeepPlaying)
        .await
        .unwrap();
    let next = PositionSave {
        expected: SaveVersion(1),
        ..save
    };

    let result = database
        .save_character(run, token, hurt(next), AfterSave::CloseSession)
        .await
        .unwrap();

    assert_eq!(result, SaveResult::Saved(SaveVersion(2)));
    assert_eq!(stored(&database, owner).await, (1_432_142, 12.5, 3.25));
}

#[sqlx::test]
async fn a_late_condition_cannot_overwrite_a_newer_revision(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    database
        .save_position(run, token, save, AfterSave::KeepPlaying)
        .await
        .unwrap();
    let before = stored(&database, owner).await;

    let result = database
        .save_character(run, token, hurt(save), AfterSave::CloseSession)
        .await
        .unwrap();

    assert_eq!(result, SaveResult::Stale);
    assert_eq!(stored(&database, owner).await, before);
}

#[sqlx::test]
async fn an_unknown_experience_keeps_the_stored_one(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let condition = CharacterCondition {
        experience: None,
        ..HURT
    };
    let (experience, _, _) = stored(&database, owner).await;

    database
        .save_character(
            run,
            token,
            CharacterSave {
                position: save,
                condition: Some(condition),
                stat_points: None,
            },
            AfterSave::KeepPlaying,
        )
        .await
        .unwrap();

    assert_eq!(stored(&database, owner).await, (experience, 12.5, 3.25));
}

#[sqlx::test]
async fn recovery_does_not_claim_a_revision_with_another_condition(pool: PgPool) {
    let database = Database { pool };
    let (_, run, token, save) = playing(&database).await;
    database
        .save_position(run, token, save, AfterSave::KeepPlaying)
        .await
        .unwrap();

    assert_eq!(
        database.recover_character(run, token, hurt(save)).await.unwrap(),
        Recovery::Stale
    );
}

#[sqlx::test]
async fn a_level_is_stored_with_its_experience_and_recovery_compares_it(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let reached = |level| CharacterSave {
        position: save,
        condition: Some(HURT),
        stat_points: Some(StatPoints {
            level,
            strength: 28,
            agility: 20,
            vitality: 25,
            energy: 10,
            command: 0,
            unspent_stat_points: 5,
        }),
    };

    database
        .save_character(run, token, reached(2), AfterSave::KeepPlaying)
        .await
        .unwrap();

    let character = database.load_character(owner, "Anna").await.unwrap().unwrap();
    assert_eq!((character.level, character.unspent_stat_points), (2, 5));
    assert_eq!(
        database.recover_character(run, token, reached(2)).await.unwrap(),
        Recovery::Committed(SaveVersion(1))
    );
    assert_eq!(
        database.recover_character(run, token, reached(3)).await.unwrap(),
        Recovery::Stale
    );
}
