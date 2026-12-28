use std::num::NonZeroU16;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::{
    AccountId, CharacterSummary, Creation, Database, Deletion, NewAccount, NewCharacter, Restoration, SaveVersion,
};

#[test]
fn an_exhausted_save_version_cannot_wrap_to_a_negative_revision() {
    // The database rejects negative revisions, so this boundary cannot be staged in PostgreSQL.
    assert!(!SaveVersion(i64::MIN).immediately_follows(SaveVersion(i64::MAX)));
}

pub(crate) async fn account(database: &Database, name: &str) -> AccountId {
    let NewAccount::Created(id) = database
        .create_account(name, "$argon2id$test", "$argon2id$test")
        .await
        .unwrap()
    else {
        panic!("account already exists")
    };
    id
}

pub(crate) fn starter(name: &str) -> NewCharacter {
    NewCharacter {
        name: name.to_owned(),
        class: "dark_wizard".to_owned(),
        strength: 18,
        agility: 18,
        vitality: 15,
        energy: 30,
        command: 0,
        current_health: 60.0,
        current_mana: 60.0,
        map_number: 0,
        position_x: 182,
        position_y: 128,
    }
}

pub(crate) async fn create(database: &Database, owner: AccountId, name: &str, slots: u8) -> CharacterSummary {
    let Creation::Created(summary) = database.create_character(owner, &starter(name), slots).await.unwrap() else {
        panic!("character was not created")
    };
    summary
}

#[sqlx::test]
async fn five_characters_take_the_places_in_order_and_the_sixth_has_none(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    for (slot, name) in ["Anna", "Betsy", "Charlie", "Dora", "Edgar"].into_iter().enumerate() {
        assert_eq!(usize::from(create(&database, owner, name, 5).await.slot), slot);
    }

    assert_eq!(
        database.create_character(owner, &starter("Frank"), 5).await.unwrap(),
        Creation::NoFreeSlot
    );
    let slots: Vec<_> = database
        .list_characters(owner)
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.slot)
        .collect();
    assert_eq!(slots, [0, 1, 2, 3, 4]);
}

#[sqlx::test]
async fn a_name_is_taken_whatever_the_case(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let other = account(&database, "other").await;
    create(&database, owner, "Anna", 5).await;

    assert_eq!(
        database.create_character(other, &starter("aNNa"), 5).await.unwrap(),
        Creation::NameTaken
    );
}

#[sqlx::test]
async fn nothing_is_created_when_the_place_cannot_be_found(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let existing = create(&database, owner, "Anna", 1).await;

    assert_eq!(
        database.create_character(owner, &starter("Betsy"), 1).await.unwrap(),
        Creation::NoFreeSlot
    );
    assert_eq!(database.list_characters(owner).await.unwrap(), [existing]);
}

#[sqlx::test]
async fn another_accounts_character_cannot_be_loaded(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let other = account(&database, "other").await;
    create(&database, owner, "Anna", 5).await;

    assert!(database.load_character(other, "Anna").await.unwrap().is_none());
}

#[sqlx::test]
async fn the_character_loads_with_its_starting_values(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let created = create(&database, owner, "Anna", 5).await;

    let loaded = database.load_character(owner, "ANNA").await.unwrap().unwrap();

    assert_eq!(
        (loaded.id, loaded.level, loaded.class.as_str()),
        (created.id, 1, "dark_wizard")
    );
    assert_eq!((loaded.map_number, loaded.position_x, loaded.position_y), (0, 182, 128));
    assert_eq!(
        (loaded.strength, loaded.current_health, loaded.current_mana),
        (18, 60.0, 60.0)
    );
}

#[sqlx::test]
async fn a_deleted_character_leaves_the_list_and_frees_its_place(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let other = account(&database, "other").await;
    create(&database, owner, "Anna", 1).await;

    assert_eq!(
        database.delete_character(other, "Anna").await.unwrap(),
        Deletion::NotFound
    );
    assert_eq!(
        database.delete_character(owner, "AnNA").await.unwrap(),
        Deletion::Deleted
    );
    assert_eq!(
        database.delete_character(owner, "Anna").await.unwrap(),
        Deletion::NotFound
    );
    assert!(database.load_character(owner, "Anna").await.unwrap().is_none());
    assert!(database.list_characters(owner).await.unwrap().is_empty());
    assert_eq!(create(&database, owner, "Betsy", 1).await.slot, 0);
}

#[sqlx::test]
async fn the_name_of_a_deleted_character_stays_taken(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let other = account(&database, "other").await;
    create(&database, owner, "Anna", 5).await;
    database.delete_character(owner, "Anna").await.unwrap();

    assert_eq!(
        database.create_character(other, &starter("ANNA"), 5).await.unwrap(),
        Creation::NameTaken
    );
}

#[sqlx::test]
async fn a_restored_character_takes_the_first_free_place(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let anna = create(&database, owner, "Anna", 5).await;
    database.delete_character(owner, "Anna").await.unwrap();
    let betsy = create(&database, owner, "Betsy", 5).await;

    assert_eq!(
        database.restore_character("aNNa", 1).await.unwrap(),
        Restoration::NoFreeSlot
    );
    let restored = CharacterSummary { slot: 1, ..anna };
    assert_eq!(
        database.restore_character("aNNa", 5).await.unwrap(),
        Restoration::Restored(restored.clone())
    );
    assert_eq!(database.list_characters(owner).await.unwrap(), [betsy, restored]);
    assert_eq!(
        database.restore_character("aNNa", 5).await.unwrap(),
        Restoration::NotFound
    );
}

#[sqlx::test]
async fn a_purge_removes_only_what_was_deleted_long_ago(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    for name in ["Anna", "Betsy", "Charlie"] {
        create(&database, owner, name, 5).await;
    }
    for name in ["Anna", "Betsy"] {
        database.delete_character(owner, name).await.unwrap();
    }
    sqlx::query!(
        "UPDATE characters SET deleted_at = now() - CASE name
                 WHEN 'Anna' THEN interval '31 days' ELSE interval '29 days' END WHERE deleted_at IS NOT NULL"
    )
    .execute(&database.pool)
    .await
    .unwrap();

    assert_eq!(database.purge_deleted_characters(30).await.unwrap(), 1);
    assert_eq!(
        database.restore_character("Anna", 5).await.unwrap(),
        Restoration::NotFound
    );
    assert!(matches!(
        database.restore_character("Betsy", 5).await.unwrap(),
        Restoration::Restored(_)
    ));
    assert!(database.load_character(owner, "Charlie").await.unwrap().is_some());
    create(&database, owner, "Anna", 5).await;
}

#[sqlx::test]
async fn the_largest_retention_period_keeps_finite_deletion_dates(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    for name in ["Anna", "Betsy"] {
        create(&database, owner, name, 5).await;
        database.delete_character(owner, name).await.unwrap();
    }
    sqlx::query(
        "UPDATE characters SET deleted_at = CASE name
            WHEN 'Anna' THEN TIMESTAMPTZ '4714-11-24 00:00:00+00 BC'
            ELSE TIMESTAMPTZ '-infinity' END",
    )
    .execute(&database.pool)
    .await
    .unwrap();

    assert_eq!(database.purge_deleted_characters(u32::MAX).await.unwrap(), 1);
    assert!(matches!(
        database.restore_character("Anna", 5).await.unwrap(),
        Restoration::Restored(_)
    ));
    assert_eq!(
        database.restore_character("Betsy", 5).await.unwrap(),
        Restoration::NotFound
    );
}

#[sqlx::test]
async fn a_purge_uses_elapsed_days_across_a_time_zone_change(pool: PgPool) {
    let pool = PgPoolOptions::new()
        .after_connect(|connection, _| {
            Box::pin(async move {
                sqlx::query("SET TIME ZONE 'Pacific/Apia'").execute(connection).await?;
                Ok(())
            })
        })
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap();
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    for name in ["Anna", "Betsy"] {
        create(&database, owner, name, 5).await;
        database.delete_character(owner, name).await.unwrap();
    }
    let days: i32 = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'UTC')::date - DATE '2011-12-20'")
        .fetch_one(&database.pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE characters
         SET deleted_at = now() - make_interval(secs => $1::integer * 86400::double precision)
             + CASE name WHEN 'Anna' THEN interval '-10 minutes' ELSE interval '10 minutes' END",
    )
    .bind(days)
    .execute(&database.pool)
    .await
    .unwrap();

    assert_eq!(
        database
            .purge_deleted_characters(u32::try_from(days).unwrap())
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        database.restore_character("Anna", 5).await.unwrap(),
        Restoration::NotFound
    );
    assert!(matches!(
        database.restore_character("Betsy", 5).await.unwrap(),
        Restoration::Restored(_)
    ));
}

#[sqlx::test]
async fn creation_and_restoration_cannot_both_take_the_last_place(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    create(&database, owner, "Anna", 1).await;
    database.delete_character(owner, "Anna").await.unwrap();
    let betsy = starter("Betsy");

    let (created, restored) = tokio::join!(
        database.create_character(owner, &betsy, 1),
        database.restore_character("Anna", 1),
    );

    assert!(matches!(
        (created.unwrap(), restored.unwrap()),
        (Creation::Created(_), Restoration::NoFreeSlot) | (Creation::NoFreeSlot, Restoration::Restored(_))
    ));
    assert_eq!(database.list_characters(owner).await.unwrap().len(), 1);
}

#[sqlx::test]
async fn a_replaced_session_cannot_create_a_character(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (_, previous, current) = replaced_session(&database, owner).await;

    assert_eq!(
        database
            .create_character_in_session(previous, owner, &starter("Anna"), 1)
            .await
            .unwrap(),
        Creation::SessionGone
    );
    assert!(matches!(
        database
            .create_character_in_session(current, owner, &starter("Anna"), 1)
            .await
            .unwrap(),
        Creation::Created(_)
    ));
}

#[sqlx::test]
async fn a_replaced_session_cannot_delete_a_character(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    create(&database, owner, "Anna", 1).await;
    let (_, previous, current) = replaced_session(&database, owner).await;

    assert_eq!(
        database
            .delete_character_in_session(previous, owner, "Anna")
            .await
            .unwrap(),
        Deletion::SessionGone
    );
    assert_eq!(
        database
            .delete_character_in_session(current, owner, "Anna")
            .await
            .unwrap(),
        Deletion::Deleted
    );
}

#[sqlx::test]
async fn a_session_cannot_edit_another_accounts_characters(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let other = account(&database, "other").await;
    let anna = create(&database, other, "Anna", 5).await;
    let (_, _, token) = replaced_session(&database, owner).await;

    assert_eq!(
        database
            .create_character_in_session(token, other, &starter("Betsy"), 5)
            .await
            .unwrap(),
        Creation::SessionGone
    );
    assert_eq!(
        database
            .delete_character_in_session(token, other, "Anna")
            .await
            .unwrap(),
        Deletion::SessionGone
    );
    assert_eq!(database.list_characters(other).await.unwrap(), [anna]);
}

async fn replaced_session(
    database: &Database,
    account: AccountId,
) -> (crate::RunId, crate::SessionToken, crate::SessionToken) {
    use crate::{Announcement, Opening, Takeover, WorldAnnouncement, WorldId};
    use std::time::Duration;

    let world = WorldId::new(0);
    let Announcement::Started(run) = database
        .announce_world(
            &WorldAnnouncement {
                id: world,
                name: "World".to_owned(),
                address: "192.0.2.10".to_owned(),
                port: 55901,
                max_players: 200,
                is_listed: true,
            },
            Duration::from_secs(30),
        )
        .await
        .unwrap()
    else {
        panic!("the world should be free")
    };
    let Opening::Opened(previous) = database.open_session_for_run(account, world, run).await.unwrap() else {
        panic!("the account should be free")
    };
    let Opening::AlreadyOpen { observation, .. } = database.open_session_for_run(account, world, run).await.unwrap()
    else {
        panic!("the account should already have a session")
    };
    let Takeover::Replaced(current) = database
        .take_over_for_run(account, (world, run), &observation, || false)
        .await
        .unwrap()
    else {
        panic!("the observed session should be replaced")
    };
    (run, previous, current)
}

fn starting_item(slot: crate::ItemSlot) -> crate::NewItem {
    crate::NewItem {
        slot,
        definition: "small_shield".into(),
        level: 0,
        durability: 22,
        options: vec![crate::StoredItemOption {
            definition: "luck".into(),
            rank: 1,
        }],
    }
}

async fn create_with_items(
    database: &Database,
    owner: AccountId,
    session: (crate::RunId, crate::SessionToken),
    name: &str,
    items: &[crate::NewItem],
) -> Result<Creation, crate::StorageError> {
    database
        .create_character_with_items_in_session(
            session.0,
            session.1,
            owner,
            crate::NewCharacterWithItems {
                receipt: database.new_character_creation_receipt().await?,
                character: &starter(name),
                slots: 1,
                items,
                skills: &["energy_ball"],
            },
        )
        .await
}

#[sqlx::test]
async fn a_failed_item_grant_leaves_no_character_and_the_same_name_can_be_retried(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (run, _, token) = replaced_session(&database, owner).await;
    let mut items = [
        starting_item(crate::ItemSlot::Equipment(1)),
        starting_item(crate::ItemSlot::Inventory(0)),
    ];
    let other = account(&database, "other").await;
    create(&database, other, "Betsy", 1).await;
    assert_eq!(
        create_with_items(&database, owner, (run, token), "Betsy", &items)
            .await
            .unwrap(),
        Creation::NameTaken
    );

    items[1].options[0].rank = 0;
    assert!(
        create_with_items(&database, owner, (run, token), "Anna", &items)
            .await
            .is_err()
    );
    assert!(database.list_characters(owner).await.unwrap().is_empty());

    items[1].options[0].rank = 1;
    let Creation::Created(character) = create_with_items(&database, owner, (run, token), "Anna", &items)
        .await
        .unwrap()
    else {
        panic!("the retry should create the character");
    };
    let inventory = database.load_inventory(character.id).await.unwrap().unwrap();
    assert_eq!(inventory.items.len(), 2);
    assert_eq!(inventory.items[0].slot, crate::ItemSlot::Equipment(1));
    assert_eq!(inventory.items[1].slot, crate::ItemSlot::Inventory(0));
    assert_eq!(inventory.items[0].options, items[0].options);
    assert_eq!(
        create_with_items(&database, owner, (run, token), "Betsy", &items)
            .await
            .unwrap(),
        Creation::NoFreeSlot
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM item_history_entries WHERE kind = 'created'")
            .fetch_one(&database.pool)
            .await
            .unwrap(),
        2
    );
}

#[sqlx::test]
async fn restoration_keeps_the_same_item_and_purge_records_its_last_location(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (run, _, token) = replaced_session(&database, owner).await;
    let items = [starting_item(crate::ItemSlot::Equipment(1))];
    let Creation::Created(character) = create_with_items(&database, owner, (run, token), "Anna", &items)
        .await
        .unwrap()
    else {
        panic!("the character should receive its item");
    };
    let original = database.load_inventory(character.id).await.unwrap().unwrap();

    assert_eq!(
        database.delete_character(owner, "Anna").await.unwrap(),
        Deletion::Deleted
    );
    assert!(database.load_inventory(character.id).await.unwrap().is_none());
    assert_eq!(
        database.restore_character("Anna", 1).await.unwrap(),
        Restoration::Restored(character.clone())
    );
    assert_eq!(
        database.load_inventory(character.id).await.unwrap(),
        Some(original.clone())
    );

    database.delete_character(owner, "Anna").await.unwrap();
    assert_eq!(database.purge_deleted_characters(0).await.unwrap(), 1);
    assert_eq!(
        database.restore_character("Anna", 1).await.unwrap(),
        Restoration::NotFound
    );
    let item = original.items[0].id.0;
    let destination = sqlx::query_as::<_, (i64, String, i16)>(
        "SELECT from_character_id, from_location, from_slot FROM item_history_entries
         JOIN applied_operations ON applied_operations.id = item_history_entries.operation_id
         WHERE item_id = $1 AND item_history_entries.kind = 'purged' AND applied_operations.kind = 'character_purge'",
    )
    .bind(item)
    .fetch_one(&database.pool)
    .await
    .unwrap();
    assert_eq!(destination, (character.id.0, "equipment".into(), 1));
}

#[sqlx::test]
async fn a_lost_starter_commit_acknowledgment_uses_the_exact_recorded_grant(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (run, _, token) = replaced_session(&database, owner).await;
    let items = [starting_item(crate::ItemSlot::Equipment(1))];
    let Creation::Created(character) = create_with_items(&database, owner, (run, token), "Anna", &items)
        .await
        .unwrap()
    else {
        panic!("the character should receive its item");
    };
    let operation: uuid::Uuid = sqlx::query_scalar(
        "SELECT id FROM applied_operations WHERE kind = 'starter_items' AND character_ids = ARRAY[$1::bigint]",
    )
    .bind(character.id.0)
    .fetch_one(&database.pool)
    .await
    .unwrap();

    let lost_acknowledgment = || Err(crate::StorageError::Unavailable("connection lost after COMMIT".into()));
    let uncommitted = database.new_operation_id().await.unwrap();
    assert_eq!(
        database
            .complete_character_creation(Some(uncommitted), owner, character.clone(), lost_acknowledgment())
            .await,
        Err(crate::StorageError::Unavailable("connection lost after COMMIT".into()))
    );
    assert_eq!(
        database
            .complete_character_creation(
                Some(crate::OperationId(operation)),
                owner,
                character.clone(),
                lost_acknowledgment()
            )
            .await,
        Ok(Creation::Created(character.clone()))
    );
    assert_eq!(
        database.load_skills(character.id).await.unwrap(),
        [skill(0, "energy_ball")]
    );
    assert_eq!(
        database
            .load_inventory(character.id)
            .await
            .unwrap()
            .unwrap()
            .items
            .len(),
        1
    );
}

#[sqlx::test]
async fn a_creation_receipt_survives_the_loss_of_the_write_future(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (run, _, token) = replaced_session(&database, owner).await;
    let receipt = database.new_character_creation_receipt().await.unwrap();
    assert_eq!(
        database.recover_character_creation(receipt, owner).await.unwrap(),
        crate::CharacterCreationRecovery::NotCommitted
    );
    let (confirmed, abandoned) = tokio::sync::oneshot::channel();
    let write = async {
        create_without_reply(&database, (owner, run, token), receipt).await;
        confirmed.send(()).unwrap();
        std::future::pending::<()>().await;
    };
    tokio::select! {
        () = write => panic!("the write result should be lost"),
        abandoned = abandoned => abandoned.unwrap(),
    }

    let recovered = database.recover_character_creation(receipt, owner).await.unwrap();
    let crate::CharacterCreationRecovery::Created(character) = recovered else {
        panic!("the receipt should recover the confirmed creation");
    };
    assert_eq!(
        (character.name.as_str(), character.slot, character.level),
        ("Anna", 0, 1)
    );
    assert_eq!(
        database.load_skills(character.id).await.unwrap(),
        [skill(0, "energy_ball")]
    );
    sqlx::query("UPDATE characters SET slot = 2, level = 5 WHERE id = $1")
        .bind(character.id.0)
        .execute(&database.pool)
        .await
        .unwrap();
    assert_eq!(
        database.recover_character_creation(receipt, owner).await.unwrap(),
        crate::CharacterCreationRecovery::Created(character)
    );
    database.delete_character(owner, "Anna").await.unwrap();
    assert_eq!(database.purge_deleted_characters(0).await.unwrap(), 1);
    assert_eq!(
        database.recover_character_creation(receipt, owner).await.unwrap(),
        crate::CharacterCreationRecovery::Unknown
    );
}

async fn create_without_reply(
    database: &Database,
    (owner, run, token): (AccountId, crate::RunId, crate::SessionToken),
    receipt: crate::CharacterCreationReceipt,
) {
    database
        .create_character_with_items_in_session(
            run,
            token,
            owner,
            crate::NewCharacterWithItems {
                receipt,
                character: &starter("Anna"),
                slots: 5,
                items: &[starting_item(crate::ItemSlot::Equipment(1))],
                skills: &["energy_ball"],
            },
        )
        .await
        .unwrap();
}

async fn create_with_skills(
    database: &Database,
    owner: AccountId,
    skills: &[&str],
) -> Result<Creation, crate::StorageError> {
    let (run, _, token) = replaced_session(database, owner).await;
    database
        .create_character_with_items_in_session(
            run,
            token,
            owner,
            crate::NewCharacterWithItems {
                receipt: database.new_character_creation_receipt().await?,
                character: &starter("Anna"),
                slots: 5,
                items: &[],
                skills,
            },
        )
        .await
}

fn skill(position: u8, key: &str) -> crate::StoredSkill {
    crate::StoredSkill {
        key: key.to_owned(),
        position,
        level: 0,
    }
}

#[sqlx::test]
async fn a_new_character_is_saved_with_its_starting_skills_in_order(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let Creation::Created(character) = create_with_skills(&database, owner, &["energy_ball", "fire_ball"])
        .await
        .unwrap()
    else {
        panic!("character was not created")
    };

    assert_eq!(
        database.load_skills(character.id).await.unwrap(),
        [skill(0, "energy_ball"), skill(1, "fire_ball")]
    );
}

#[sqlx::test]
async fn a_failed_starting_skill_leaves_no_character(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;

    assert_eq!(
        create_with_skills(&database, owner, &["energy_ball", "energy_ball"]).await,
        Err(crate::StorageError::Failed(
            "grant_starting_skills: database error 23505 character_skills_pkey".into()
        ))
    );
    assert_eq!(database.list_characters(owner).await.unwrap(), []);
}

#[sqlx::test]
async fn a_learned_skill_takes_only_a_free_place_and_is_not_repeated(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await.id;

    assert!(database.learn_skill(character, &skill(1, "fire_ball")).await.unwrap());
    assert!(database.learn_skill(character, &skill(0, "energy_ball")).await.unwrap());
    assert!(!database.learn_skill(character, &skill(2, "energy_ball")).await.unwrap());
    assert!(!database.learn_skill(character, &skill(1, "nova")).await.unwrap());

    assert_eq!(
        database.load_skills(character).await.unwrap(),
        [skill(0, "energy_ball"), skill(1, "fire_ball")]
    );
}

#[sqlx::test]
async fn a_skill_row_outside_the_message_ranges_is_refused_by_the_schema(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await.id;

    let rows = [
        ("", 0, 0),
        ("Energy-Ball", 0, 0),
        ("1_ball", 0, 0),
        ("nova", -1, 0),
        ("nova", 256, 0),
        ("nova", 0, -1),
        ("nova", 0, 32),
    ];
    for (key, position, level) in rows {
        let inserted = sqlx::query(
            "INSERT INTO character_skills (character_id, skill_key, position, level) VALUES ($1, $2, $3, $4)",
        )
        .bind(character.0)
        .bind(key)
        .bind(position)
        .bind(level)
        .execute(&database.pool)
        .await;
        assert!(
            matches!(&inserted, Err(sqlx::Error::Database(refusal)) if refusal.is_check_violation()),
            "{key:?} {position} {level}: {inserted:?}"
        );
    }
    let limits = crate::StoredSkill {
        key: "nova_2".to_owned(),
        position: 255,
        level: 31,
    };
    assert!(database.learn_skill(character, &limits).await.unwrap());
}

#[sqlx::test]
async fn a_skill_that_another_writer_saves_first_is_not_learned_again(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await.id;

    // The same skill elsewhere, then another skill in the same place.
    for (first, second) in [
        (skill(0, "energy_ball"), skill(1, "energy_ball")),
        (skill(2, "fire_ball"), skill(2, "nova")),
    ] {
        let mut other = database.pool.begin().await.unwrap();
        sqlx::query("INSERT INTO character_skills (character_id, skill_key, position) VALUES ($1, $2, $3)")
            .bind(character.0)
            .bind(&first.key)
            .bind(i16::from(first.position))
            .execute(&mut *other)
            .await
            .unwrap();
        let commit_once_waited_for = async {
            while !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
                 WHERE datname = current_database() AND wait_event_type = 'Lock')",
            )
            .fetch_one(&database.pool)
            .await
            .unwrap()
            {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            other.commit().await.unwrap();
        };
        // Without the wait for the other writer's lock this would never commit.
        let (learned, ()) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            tokio::join!(database.learn_skill(character, &second), commit_once_waited_for)
        })
        .await
        .expect("the second writer waits for the first");
        assert_eq!(learned, Ok(false), "{second:?}");
    }
}

#[sqlx::test]
async fn saved_skills_that_do_not_fit_the_book_are_named_with_their_owner(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await.id;
    for saved in [
        skill(19, "energy_ball"),
        skill(20, "fire_ball"),
        skill(1, "triple_shot"),
    ] {
        assert!(database.learn_skill(character, &saved).await.unwrap());
    }

    assert_eq!(
        database
            .misfit_skills(20, &["energy_ball", "fire_ball"], NonZeroU16::MIN.saturating_add(19))
            .await
            .unwrap(),
        [
            (character, skill(1, "triple_shot")),
            (character, skill(20, "fire_ball"))
        ]
    );
    assert_eq!(
        database
            .misfit_skills(20, &["energy_ball", "fire_ball"], NonZeroU16::MIN)
            .await
            .unwrap(),
        [(character, skill(1, "triple_shot"))]
    );
}
