use std::time::Duration;

use sqlx::PgPool;

use crate::characters::tests::{account, create};
use crate::{
    Announcement, Database, InventoryChange, InventoryOperation, InventoryOutcome, InventoryParticipant,
    InventoryRecovery, InventoryRejection, InventoryResult, ItemId, ItemPosition, ItemSlot, NewItem, Opening,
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

    assert!(cut.is_err());
    assert!(student.holds(scroll).await);
    assert_eq!(student.skills().await, []);
}

#[sqlx::test]
async fn a_retry_after_the_commit_returns_the_first_result(pool: PgPool) {
    let (student, scroll, _) = Student::with_scrolls(pool).await;
    let operation = student.learning(scroll, SCROLL_AT, FIRE_BALL).await;
    // The reply is lost here.
    student.apply(&operation).await;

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
    let (student, scroll, _) = Student::with_scrolls(pool).await;
    let mut operation = student.learning(scroll, SCROLL_AT, FIRE_BALL).await;
    operation.changes.push(operation.changes[1].clone());

    assert_eq!(
        student.apply(&operation).await,
        rejected(InventoryRejection::InvalidChange)
    );
    assert!(student.holds(scroll).await);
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
