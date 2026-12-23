use std::time::Duration;

use sqlx::PgPool;

use crate::characters::tests::{account, create};
use crate::{
    Announcement, Database, InventoryChange, InventoryOperation, InventoryOutcome, InventoryParticipant,
    InventoryRecovery, InventoryRejection, InventoryResult, ItemId, ItemMove, ItemPosition, ItemSlot, NewItem, Opening,
    Selection, StoredSkill, WorldAnnouncement, WorldId,
};

const FIRE_BALL: StoredSkill = StoredSkill {
    number: 4,
    position: 1,
    level: 0,
};
const SCROLL_AT: ItemSlot = ItemSlot::Inventory(12);

struct Student {
    database: Database,
    player: InventoryParticipant,
}

impl Student {
    /// A selected character with two equal scrolls in the backpack.
    async fn with_scrolls(pool: PgPool) -> (Self, ItemId, ItemId) {
        let database = Database { pool };
        let owner = account(&database, "tester").await;
        let world = WorldId::new(0);
        let announcement = WorldAnnouncement {
            id: world,
            name: "World".to_owned(),
            address: "192.0.2.10".to_owned(),
            port: 55901,
            max_players: 200,
            is_listed: true,
        };
        let announced = database.announce_world(&announcement, Duration::from_secs(30)).await;
        let Announcement::Started(run) = announced.unwrap() else {
            panic!("the world should be free")
        };
        let opened = database.open_session_for_run(owner, world, run).await.unwrap();
        let Opening::Opened(token) = opened else {
            panic!("the account should be free")
        };
        let character = create(&database, owner, "Anna", 5).await.id;
        let selected = database.play_character(token, Some(character)).await.unwrap();
        assert_eq!(selected, Selection::Selected);
        let student = Self {
            database,
            player: InventoryParticipant { character, run, token },
        };
        let first = student.give_scroll(SCROLL_AT).await;
        let second = student.give_scroll(ItemSlot::Inventory(13)).await;
        (student, first, second)
    }

    async fn give_scroll(&self, slot: ItemSlot) -> ItemId {
        let operation = InventoryOperation {
            id: self.database.new_operation_id().await.unwrap(),
            changes: vec![InventoryChange::Create {
                character: self.player.character,
                item: NewItem {
                    slot,
                    definition: "scroll_of_fire_ball".into(),
                    level: 0,
                    durability: 1,
                    options: vec![],
                },
            }],
        };
        let InventoryResult::Resolved(InventoryOutcome::Applied { created }) = self.apply(&operation).await else {
            panic!("item creation failed")
        };
        created[0]
    }

    async fn learning(&self, item: ItemId, slot: ItemSlot, skill: StoredSkill) -> InventoryOperation {
        let id = self.database.new_operation_id().await.unwrap();
        let at = ItemPosition {
            character: self.player.character,
            slot,
        };
        InventoryOperation::learn_from_item(id, item, at, skill)
    }

    async fn apply(&self, operation: &InventoryOperation) -> InventoryResult {
        self.database
            .apply_inventory_operation(operation, &[self.player])
            .await
            .unwrap()
    }

    async fn skills(&self) -> Vec<StoredSkill> {
        self.database.load_skills(self.player.character).await.unwrap()
    }

    async fn holds(&self, item: ItemId) -> bool {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM items WHERE id = $1)")
            .bind(item.0)
            .fetch_one(&self.database.pool)
            .await
            .unwrap()
    }

    async fn destroyed_by(&self, item: ItemId) -> Vec<u128> {
        let operations: Vec<uuid::Uuid> = sqlx::query_scalar(
            "SELECT operation_id FROM item_history_entries WHERE item_id = $1 AND kind = 'destroyed'",
        )
        .bind(item.0)
        .fetch_all(&self.database.pool)
        .await
        .unwrap();
        operations.iter().map(uuid::Uuid::as_u128).collect()
    }

    /// Another character of another account, selected in the same world run.
    async fn classmate(&self) -> InventoryParticipant {
        let owner = account(&self.database, "other").await;
        let run = self.player.run;
        let opened = self.database.open_session_for_run(owner, WorldId::new(0), run).await;
        let Opening::Opened(token) = opened.unwrap() else {
            panic!("the account should be free")
        };
        let character = create(&self.database, owner, "Beto", 5).await.id;
        let selected = self.database.play_character(token, Some(character)).await.unwrap();
        assert_eq!(selected, Selection::Selected);
        InventoryParticipant { character, run, token }
    }

    async fn history(&self, item: ItemId) -> Vec<String> {
        sqlx::query_scalar("SELECT kind FROM item_history_entries WHERE item_id = $1 ORDER BY id")
            .bind(item.0)
            .fetch_all(&self.database.pool)
            .await
            .unwrap()
    }
}

fn applied() -> InventoryResult {
    InventoryResult::Resolved(InventoryOutcome::Applied { created: vec![] })
}

fn rejected(reason: InventoryRejection) -> InventoryResult {
    InventoryResult::Resolved(InventoryOutcome::Rejected(reason))
}

#[sqlx::test]
async fn learning_spends_the_item_and_saves_the_skill_with_its_history(pool: PgPool) {
    let (student, scroll, _) = Student::with_scrolls(pool).await;
    let operation = student.learning(scroll, SCROLL_AT, FIRE_BALL).await;

    assert_eq!(student.apply(&operation).await, applied());

    assert!(!student.holds(scroll).await);
    assert_eq!(student.skills().await, [FIRE_BALL]);
    assert_eq!(student.history(scroll).await, ["created", "destroyed"]);
    assert_eq!(student.destroyed_by(scroll).await, [operation.id.as_u128()]);
}

#[sqlx::test]
async fn a_cut_before_the_commit_keeps_the_item_and_no_skill(pool: PgPool) {
    let (student, scroll, _) = Student::with_scrolls(pool).await;
    let operation = student.learning(scroll, SCROLL_AT, FIRE_BALL).await;
    // Fails on the receipt, after the item and the skill were already written.
    for statement in [
        "CREATE FUNCTION cut() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'cut'; END $$",
        "CREATE TRIGGER cut BEFORE INSERT ON applied_operations FOR EACH ROW EXECUTE FUNCTION cut()",
    ] {
        sqlx::query(statement).execute(&student.database.pool).await.unwrap();
    }

    let cut = student
        .database
        .apply_inventory_operation(&operation, &[student.player])
        .await;

    let error = cut.unwrap_err().to_string();
    assert!(error.contains("record_inventory_operation"), "{error}");
    assert!(student.holds(scroll).await);
    assert_eq!(student.skills().await, []);
    assert_eq!(student.history(scroll).await, ["created"]);
}

#[sqlx::test]
async fn a_retry_after_the_commit_returns_the_first_result(pool: PgPool) {
    let (student, scroll, _) = Student::with_scrolls(pool).await;
    let operation = student.learning(scroll, SCROLL_AT, FIRE_BALL).await;
    // The reply is lost here.
    student.apply(&operation).await;
    assert!(!student.holds(scroll).await);
    assert_eq!(student.skills().await, [FIRE_BALL]);

    let recovered = student.database.recover_inventory_operation(&operation).await.unwrap();

    assert_eq!(
        recovered,
        InventoryRecovery::Resolved(InventoryOutcome::Applied { created: vec![] })
    );
    assert_eq!(student.apply(&operation).await, applied());
    assert_eq!(student.skills().await, [FIRE_BALL]);
    assert_eq!(student.history(scroll).await, ["created", "destroyed"]);
}

#[sqlx::test]
async fn a_second_item_of_a_known_skill_is_kept(pool: PgPool) {
    let (student, first, second) = Student::with_scrolls(pool).await;
    let learned = student.learning(first, SCROLL_AT, FIRE_BALL).await;
    student.apply(&learned).await;
    let elsewhere = StoredSkill {
        position: 2,
        ..FIRE_BALL
    };
    let again = student.learning(second, ItemSlot::Inventory(13), elsewhere).await;

    assert_eq!(student.apply(&again).await, rejected(InventoryRejection::StateChanged));

    assert!(student.holds(second).await);
    assert_eq!(student.skills().await, [FIRE_BALL]);
}

#[sqlx::test]
async fn an_item_is_kept_when_the_place_is_taken(pool: PgPool) {
    let (student, first, second) = Student::with_scrolls(pool).await;
    let learned = student.learning(first, SCROLL_AT, FIRE_BALL).await;
    student.apply(&learned).await;
    let other = StoredSkill { number: 5, ..FIRE_BALL };
    let taken = student.learning(second, ItemSlot::Inventory(13), other).await;

    assert_eq!(student.apply(&taken).await, rejected(InventoryRejection::StateChanged));

    assert!(student.holds(second).await);
}

#[sqlx::test]
async fn one_command_cannot_teach_the_same_character_twice(pool: PgPool) {
    let (student, first, second) = Student::with_scrolls(pool).await;
    let mut operation = student.learning(first, SCROLL_AT, FIRE_BALL).await;
    let other = StoredSkill {
        number: 5,
        position: 2,
        level: 0,
    };
    let again = student.learning(second, ItemSlot::Inventory(13), other).await;
    operation.changes.extend(again.changes);

    assert_eq!(
        student.apply(&operation).await,
        rejected(InventoryRejection::InvalidChange)
    );
    assert!(student.holds(first).await && student.holds(second).await);
    assert_eq!(student.skills().await, []);
}

#[sqlx::test]
async fn one_command_cannot_teach_two_characters(pool: PgPool) {
    let (student, scroll, second) = Student::with_scrolls(pool).await;
    let other = student.classmate().await;
    // The second scroll changes hands first, so each pupil spends an own item.
    let theirs = ItemPosition {
        character: other.character,
        slot: SCROLL_AT,
    };
    let mine = ItemPosition {
        character: student.player.character,
        slot: ItemSlot::Inventory(13),
    };
    let gift = InventoryOperation {
        id: student.database.new_operation_id().await.unwrap(),
        changes: vec![InventoryChange::Move(ItemMove {
            id: second,
            from: mine,
            to: theirs,
        })],
    };
    let both = [student.player, other];
    let moved = student.database.apply_inventory_operation(&gift, &both).await.unwrap();
    assert_eq!(moved, applied());
    let mut operation = student.learning(scroll, SCROLL_AT, FIRE_BALL).await;
    let again = InventoryOperation::learn_from_item(operation.id, second, theirs, FIRE_BALL);
    operation.changes.extend(again.changes);

    let outcome = student.database.apply_inventory_operation(&operation, &both).await;

    assert_eq!(outcome.unwrap(), rejected(InventoryRejection::InvalidChange));
    assert!(student.holds(scroll).await && student.holds(second).await);
    assert_eq!(student.skills().await, []);
}

#[sqlx::test]
async fn the_item_of_another_character_teaches_nothing(pool: PgPool) {
    let (student, scroll, _) = Student::with_scrolls(pool).await;
    let other = student.classmate().await;
    // Names the student's scroll as if it were in the classmate's backpack.
    let theirs = ItemPosition {
        character: other.character,
        slot: SCROLL_AT,
    };
    let operation = InventoryOperation::learn_from_item(
        student.database.new_operation_id().await.unwrap(),
        scroll,
        theirs,
        FIRE_BALL,
    );

    let outcome = student.database.apply_inventory_operation(&operation, &[other]).await;

    assert_eq!(outcome.unwrap(), rejected(InventoryRejection::StateChanged));
    assert!(student.holds(scroll).await);
    assert_eq!(student.database.load_skills(other.character).await.unwrap(), []);
}

#[sqlx::test]
async fn a_retry_with_another_place_is_a_conflict(pool: PgPool) {
    let (student, scroll, _) = Student::with_scrolls(pool).await;
    let operation = student.learning(scroll, SCROLL_AT, FIRE_BALL).await;
    student.apply(&operation).await;
    let moved = StoredSkill {
        position: 2,
        ..FIRE_BALL
    };
    let at = ItemPosition {
        character: student.player.character,
        slot: SCROLL_AT,
    };
    let changed = InventoryOperation::learn_from_item(operation.id, scroll, at, moved);

    assert_eq!(student.apply(&changed).await, InventoryResult::IdConflict);
}

#[sqlx::test]
async fn an_item_that_is_gone_teaches_nothing(pool: PgPool) {
    let (student, scroll, _) = Student::with_scrolls(pool).await;
    let learned = student.learning(scroll, SCROLL_AT, FIRE_BALL).await;
    student.apply(&learned).await;
    sqlx::query("DELETE FROM character_skills")
        .execute(&student.database.pool)
        .await
        .unwrap();
    let spent = student.learning(scroll, SCROLL_AT, FIRE_BALL).await;

    assert_eq!(student.apply(&spent).await, rejected(InventoryRejection::StateChanged));

    assert_eq!(student.skills().await, []);
}
