use std::time::Duration;

use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection, PgConnection, PgPool};

use super::*;
use crate::characters::tests::{account, create};
use crate::{
    Announcement, InventoryOutcome, InventoryRecovery, InventoryRejection, Opening, RunId, Selection, SessionToken,
    VaultOpen, VaultPosition, WorldAnnouncement, WorldId,
};

struct Victim {
    database: Database,
    player: InventoryParticipant,
}

impl Victim {
    async fn fill_vaults(database: &Database, run: RunId, token: SessionToken) {
        for (position, zen) in [(0, 50_000), (1, 7_000)] {
            let opened = database
                .open_vault(run, token, VaultPosition::new(position), 1)
                .await
                .unwrap();
            assert!(matches!(opened, VaultOpen::Opened(_)));
            sqlx::query("UPDATE vaults SET zen = $1 WHERE position = $2")
                .bind(i64::from(zen))
                .bind(i32::from(position))
                .execute(&database.pool)
                .await
                .unwrap();
        }
    }

    // Carries 10000, holds 50000 in the main vault and 7000 in the extra one, which stays open.
    async fn rich(pool: PgPool) -> Self {
        let database = Database { pool };
        let owner = account(&database, "tester").await;
        let (run, token) = session(&database, owner).await;
        let character = create(&database, owner, "Anna", 5).await.id;
        assert_eq!(
            database.play_character(token, Some(character)).await.unwrap(),
            Selection::Selected
        );
        Self::fill_vaults(&database, run, token).await;
        let player = InventoryParticipant { character, run, token };
        let victim = Self { database, player };
        victim.set_carried(0, 10_000).await;
        victim
    }

    async fn set_carried(&self, expected: u64, balance: u64) {
        self.change(InventoryChange::SetZen(ZenChange {
            character: self.player.character,
            expected,
            balance,
        }))
        .await;
    }

    // Moves Zen the way any other inventory operation would, credits included.
    async fn change(&self, change: InventoryChange) {
        let operation = InventoryOperation {
            id: self.database.new_operation_id().await.unwrap(),
            changes: vec![change],
        };
        let result = self
            .database
            .apply_inventory_operation(&operation, &[self.player])
            .await
            .unwrap();
        assert_eq!(result, applied());
    }

    async fn penalty(&self, expected: u64, balance: u64) -> DeathPenalty {
        DeathPenalty {
            id: self.database.new_operation_id().await.unwrap(),
            character: self.player.character,
            carried: ZenLoss::new(expected, balance).unwrap(),
            vaults: None,
            save: None,
        }
    }

    // Charges the backpack 100 and the listed vaults, with the extra vault selected.
    async fn vault_penalty(&self, vaults: &[(u16, u64, u64)]) -> DeathPenalty {
        let mut penalty = self.penalty(10_000, 9_900).await;
        penalty.vaults = Some(losses(1, vaults));
        penalty
    }

    async fn read(&self, positions: &[u16]) -> Option<DeathVaults> {
        let positions: Vec<_> = positions.iter().copied().map(VaultPosition::new).collect();
        self.database
            .death_vaults(self.player.run, self.player.token, &positions)
            .await
            .unwrap()
    }

    // Every vault row of every account, so created and foreign rows show up.
    async fn vaults(&self) -> Vec<(i16, i64)> {
        sqlx::query_as("SELECT position, zen FROM vaults ORDER BY account_id, position")
            .fetch_all(&self.database.pool)
            .await
            .unwrap()
    }

    async fn set_vault(&self, position: i16, zen: i64) {
        sqlx::query("UPDATE vaults SET zen = $2 WHERE position = $1")
            .bind(position)
            .bind(zen)
            .execute(&self.database.pool)
            .await
            .unwrap();
    }

    async fn apply(&self, penalty: &DeathPenalty) -> InventoryResult {
        self.database.apply_death_penalty(penalty, self.player).await.unwrap()
    }

    async fn carried(&self) -> u64 {
        let inventory = self.database.load_inventory(self.player.character).await.unwrap();
        inventory.unwrap().zen
    }

    async fn assert_vaults_untouched(&self) {
        assert_eq!(self.vaults().await, UNTOUCHED);
    }
}

const UNTOUCHED: [(i16, i64); 2] = [(0, 50_000), (1, 7_000)];

fn losses(selected: u16, vaults: &[(u16, u64, u64)]) -> DeathVaultLosses {
    let loss = |&(position, expected, balance): &(u16, u64, u64)| {
        (VaultPosition::new(position), ZenLoss::new(expected, balance).unwrap())
    };
    DeathVaultLosses {
        selected: VaultPosition::new(selected),
        losses: vaults.iter().map(loss).collect(),
    }
}

async fn session(database: &Database, owner: crate::AccountId) -> (RunId, SessionToken) {
    let world = WorldId::new(0);
    let announcement = WorldAnnouncement {
        id: world,
        name: "Death world".to_owned(),
        address: "192.0.2.10".to_owned(),
        port: 55901,
        max_players: 20,
        is_listed: true,
    };
    let Announcement::Started(run) = database
        .announce_world(&announcement, Duration::from_secs(30))
        .await
        .unwrap()
    else {
        panic!("world should be free")
    };
    let Opening::Opened(token) = database.open_session_for_run(owner, world, run).await.unwrap() else {
        panic!("session should open")
    };
    (run, token)
}

fn applied() -> InventoryResult {
    InventoryResult::Resolved(InventoryOutcome::Applied { created: Vec::new() })
}

fn state_changed() -> InventoryResult {
    InventoryResult::Resolved(InventoryOutcome::Rejected(InventoryRejection::StateChanged))
}

#[test]
fn a_loss_can_never_credit_zen() {
    assert!(ZenLoss::new(100, 101).is_none());
    assert!(ZenLoss::new(0, 1).is_none());
    assert!(ZenLoss::new(100, 100).is_some());
    assert!(ZenLoss::new(100, 0).is_some());
}

#[sqlx::test]
async fn a_default_death_takes_carried_zen_and_no_vault(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.penalty(10_000, 9_900).await;

    assert_eq!(victim.apply(&penalty).await, applied());

    assert_eq!(victim.carried().await, 9_900);
    victim.assert_vaults_untouched().await;
}

#[sqlx::test]
async fn a_chosen_loss_can_be_nothing_or_everything(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let nothing = victim.penalty(10_000, 10_000).await;
    assert_eq!(victim.apply(&nothing).await, applied());
    let everything = victim.penalty(10_000, 0).await;

    assert_eq!(victim.apply(&everything).await, applied());

    assert_eq!(victim.carried().await, 0);
    let empty = victim.penalty(0, 0).await;
    assert_eq!(victim.apply(&empty).await, applied());
    victim.assert_vaults_untouched().await;
}

#[sqlx::test]
async fn sending_a_death_penalty_again_never_charges_a_later_credit(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.penalty(10_000, 9_900).await;
    assert_eq!(victim.apply(&penalty).await, applied());
    victim.set_carried(9_900, 20_000).await;

    assert_eq!(victim.apply(&penalty).await, applied());

    assert_eq!(victim.carried().await, 20_000);
    victim.assert_vaults_untouched().await;
}

#[sqlx::test]
async fn recovery_tells_whether_the_penalty_committed_as_often_as_asked(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.penalty(10_000, 9_900).await;
    let operation = penalty.operation();
    let before = victim.database.recover_inventory_operation(&operation).await.unwrap();
    assert_eq!(before, InventoryRecovery::NotCommitted);

    victim.apply(&penalty).await;

    let resolved = InventoryRecovery::Resolved(InventoryOutcome::Applied { created: Vec::new() });
    for _ in 0..2 {
        let after = victim.database.recover_inventory_operation(&operation).await.unwrap();
        assert_eq!(after, resolved);
    }
    assert_eq!(victim.carried().await, 9_900);
    victim.assert_vaults_untouched().await;
}

#[sqlx::test]
async fn a_credit_before_the_commit_is_not_overwritten(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.penalty(10_000, 9_900).await;
    victim.set_carried(10_000, 10_500).await;

    assert_eq!(victim.apply(&penalty).await, state_changed());

    assert_eq!(victim.carried().await, 10_500);
    victim.assert_vaults_untouched().await;
}

#[sqlx::test]
async fn a_loss_that_rounded_to_zero_still_checks_the_backpack(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    victim.set_carried(10_000, 99).await;
    let stale = victim.penalty(99, 99).await;
    victim.set_carried(99, 200).await;

    assert_eq!(victim.apply(&stale).await, state_changed());
    let replanned = victim.penalty(200, 198).await;
    assert_eq!(victim.apply(&replanned).await, applied());
    assert_eq!(victim.apply(&stale).await, state_changed());

    assert_eq!(victim.carried().await, 198);
    victim.assert_vaults_untouched().await;
}

#[sqlx::test]
async fn reusing_the_id_for_another_loss_is_a_conflict(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.penalty(10_000, 9_900).await;
    victim.apply(&penalty).await;
    let mut other = penalty.clone();
    other.carried = ZenLoss::new(9_900, 0).unwrap();

    assert_eq!(victim.apply(&other).await, InventoryResult::IdConflict);

    assert_eq!(victim.carried().await, 9_900);
    victim.assert_vaults_untouched().await;
}

#[sqlx::test]
async fn the_vaults_are_read_with_the_selection_and_unmade_ones_are_empty(pool: PgPool) {
    let victim = Victim::rich(pool).await;

    let read = victim.read(&[0, 1, 5]).await;

    let balance = |position, zen| (VaultPosition::new(position), zen);
    let expected = DeathVaults {
        selected: VaultPosition::new(1),
        balances: vec![balance(0, 50_000), balance(1, 7_000), balance(5, 0)],
    };
    assert_eq!(read, Some(expected));
    victim.assert_vaults_untouched().await;
}

#[sqlx::test]
async fn a_session_that_lost_the_world_reads_no_vaults(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    sqlx::query("DELETE FROM account_sessions")
        .execute(&victim.database.pool)
        .await
        .unwrap();

    assert_eq!(victim.read(&[0]).await, None);
}

#[sqlx::test]
async fn a_death_takes_zen_from_two_vaults_and_the_backpack_at_once(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.vault_penalty(&[(0, 50_000, 49_500), (1, 7_000, 0)]).await;

    assert_eq!(victim.apply(&penalty).await, applied());

    assert_eq!(victim.carried().await, 9_900);
    assert_eq!(victim.vaults().await, [(0, 49_500), (1, 0)]);
}

#[sqlx::test]
async fn a_vault_that_loses_nothing_is_still_checked_and_nothing_is_taken(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.vault_penalty(&[(0, 50_000, 49_500), (1, 7_000, 7_000)]).await;
    victim.set_vault(1, 7_001).await;

    assert_eq!(victim.apply(&penalty).await, state_changed());

    assert_eq!(victim.carried().await, 10_000);
    assert_eq!(victim.vaults().await, [(0, 50_000), (1, 7_001)]);
}

#[sqlx::test]
async fn a_backpack_that_changed_leaves_every_vault_alone(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.vault_penalty(&[(0, 50_000, 0)]).await;
    victim.set_carried(10_000, 10_001).await;

    assert_eq!(victim.apply(&penalty).await, state_changed());

    victim.assert_vaults_untouched().await;
}

#[sqlx::test]
async fn selecting_another_vault_makes_the_penalty_stale(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.vault_penalty(&[(1, 7_000, 6_000)]).await;
    let InventoryParticipant { run, token, .. } = victim.player;
    victim
        .database
        .select_vault(run, token, VaultPosition::new(0), 1)
        .await
        .unwrap();

    assert_eq!(victim.apply(&penalty).await, state_changed());

    assert_eq!(victim.carried().await, 10_000);
    victim.assert_vaults_untouched().await;
}

#[sqlx::test]
async fn an_unmade_vault_is_accepted_empty_and_is_not_created(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.vault_penalty(&[(1, 7_000, 6_000), (5, 0, 0)]).await;

    assert_eq!(victim.apply(&penalty).await, applied());

    assert_eq!(victim.vaults().await, [(0, 50_000), (1, 6_000)]);
}

#[sqlx::test]
async fn zen_expected_in_an_unmade_vault_rejects_the_penalty(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.vault_penalty(&[(1, 7_000, 6_000), (5, 100, 0)]).await;

    assert_eq!(victim.apply(&penalty).await, state_changed());

    victim.assert_vaults_untouched().await;
}

#[sqlx::test]
async fn resending_or_recovering_a_vault_penalty_never_charges_twice(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.vault_penalty(&[(0, 50_000, 49_500), (1, 7_000, 6_930)]).await;
    let operation = penalty.operation();
    let before = victim.database.recover_inventory_operation(&operation).await.unwrap();
    assert_eq!(before, InventoryRecovery::NotCommitted);
    assert_eq!(victim.apply(&penalty).await, applied());
    victim.set_vault(1, 90_000).await;

    assert_eq!(victim.apply(&penalty).await, applied());

    let after = victim.database.recover_inventory_operation(&operation).await.unwrap();
    let resolved = InventoryRecovery::Resolved(InventoryOutcome::Applied { created: Vec::new() });
    assert_eq!(after, resolved);
    assert_eq!(victim.carried().await, 9_900);
    assert_eq!(victim.vaults().await, [(0, 49_500), (1, 90_000)]);
}

#[sqlx::test]
async fn reusing_the_id_for_other_vault_losses_is_a_conflict(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.vault_penalty(&[(1, 7_000, 6_000)]).await;
    assert_eq!(victim.apply(&penalty).await, applied());

    for vaults in [
        None,
        Some(losses(0, &[(1, 7_000, 6_000)])),
        Some(losses(1, &[(1, 6_000, 0)])),
    ] {
        let other = DeathPenalty {
            vaults,
            ..penalty.clone()
        };
        assert_eq!(victim.apply(&other).await, InventoryResult::IdConflict);
    }
    assert_eq!(victim.vaults().await, [(0, 50_000), (1, 6_000)]);
}

#[sqlx::test]
async fn a_vault_listed_twice_takes_nothing(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.vault_penalty(&[(1, 7_000, 6_000), (1, 7_000, 5_000)]).await;

    let rejected = InventoryResult::Resolved(InventoryOutcome::Rejected(InventoryRejection::InvalidChange));
    assert_eq!(victim.apply(&penalty).await, rejected);

    assert_eq!(victim.carried().await, 10_000);
    victim.assert_vaults_untouched().await;
}

#[sqlx::test]
async fn the_vaults_of_another_account_are_neither_read_nor_charged(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    account(&victim.database, "stranger").await;
    sqlx::query("INSERT INTO vaults (account_id, position, zen) SELECT id, 5, 800 FROM accounts WHERE login_name = $1")
        .bind("stranger")
        .execute(&victim.database.pool)
        .await
        .unwrap();
    let read = victim.read(&[5]).await.unwrap();
    assert_eq!(read.balances, [(VaultPosition::new(5), 0)]);
    let foreign = victim.vault_penalty(&[(5, 800, 0)]).await;

    assert_eq!(victim.apply(&foreign).await, state_changed());

    assert_eq!(victim.vaults().await, [(0, 50_000), (1, 7_000), (5, 800)]);
}

// Commits a vault with 800 Zen from a connection of its own, failing instead of waiting on a lock.
fn credit_new_vault(options: &PgConnectOptions, character: i64) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut connection = PgConnection::connect_with(options).await.unwrap();
        sqlx::query("SET lock_timeout = '5s'")
            .execute(&mut connection)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO vaults (account_id, position, zen) SELECT account_id, 2, 800 FROM characters WHERE id = $1",
        )
        .bind(character)
        .execute(&mut connection)
        .await
        .unwrap();
    });
}

#[sqlx::test]
async fn a_vault_credited_while_the_death_is_charged_keeps_the_credit(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.vault_penalty(&[(1, 7_000, 6_000), (2, 0, 0)]).await;
    let options = victim.database.pool.connect_options();
    let character = victim.player.character.0;
    let credit_after_the_check = |_: &[crate::StoredInventory]| {
        std::thread::spawn(move || credit_new_vault(&options, character))
            .join()
            .unwrap();
        true
    };

    let result = victim
        .database
        .apply_checked_inventory_operation(&penalty.operation(), &[victim.player], credit_after_the_check)
        .await
        .unwrap();

    assert_eq!(result, applied());
    assert_eq!(victim.vaults().await, [(0, 50_000), (1, 6_000), (2, 800)]);
}

impl Victim {
    async fn attempt(&self, penalty: &DeathPenalty, participant: InventoryParticipant) -> InventoryResult {
        self.database.apply_death_penalty(penalty, participant).await.unwrap()
    }

    async fn history(&self, penalty: &DeathPenalty) -> InventoryRecovery {
        let operation = penalty.operation();
        self.database.recover_inventory_operation(&operation).await.unwrap()
    }

    async fn play(&self, character: Option<crate::CharacterId>) {
        let selection = self
            .database
            .play_character(self.player.token, character)
            .await
            .unwrap();
        assert_eq!(selection, Selection::Selected);
    }

    async fn set_run(&self, run: uuid::Uuid) {
        sqlx::query("UPDATE worlds SET run_id = $1")
            .bind(run)
            .execute(&self.database.pool)
            .await
            .unwrap();
    }
}

fn recorded() -> InventoryRecovery {
    InventoryRecovery::Resolved(InventoryOutcome::Applied { created: Vec::new() })
}

#[sqlx::test]
async fn a_foreign_token_gets_no_answer_before_or_after_the_charge(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.penalty(10_000, 9_900).await;
    let stranger = account(&victim.database, "stranger").await;
    let opening = victim
        .database
        .open_session_for_run(stranger, WorldId::new(0), victim.player.run)
        .await
        .unwrap();
    let Opening::Opened(token) = opening else {
        panic!("session should open")
    };
    let foreign = InventoryParticipant { token, ..victim.player };

    assert_eq!(victim.attempt(&penalty, foreign).await, InventoryResult::NotPlaying);
    assert_eq!(victim.history(&penalty).await, InventoryRecovery::NotCommitted);
    assert_eq!(victim.apply(&penalty).await, applied());
    assert_eq!(victim.attempt(&penalty, foreign).await, InventoryResult::NotPlaying);

    assert_eq!(victim.history(&penalty).await, recorded());
    assert_eq!(victim.carried().await, 9_900);
}

#[sqlx::test]
async fn a_deselected_character_is_not_charged_nor_told_the_receipt(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.penalty(10_000, 9_900).await;
    victim.play(None).await;

    assert_eq!(victim.apply(&penalty).await, InventoryResult::NotPlaying);
    assert_eq!(victim.history(&penalty).await, InventoryRecovery::NotCommitted);
    victim.play(Some(victim.player.character)).await;
    assert_eq!(victim.apply(&penalty).await, applied());
    victim.play(None).await;
    assert_eq!(victim.apply(&penalty).await, InventoryResult::NotPlaying);

    assert_eq!(victim.history(&penalty).await, recorded());
    assert_eq!(victim.carried().await, 9_900);
}

#[sqlx::test]
async fn a_replaced_world_run_is_not_charged_nor_told_the_receipt(pool: PgPool) {
    let victim = Victim::rich(pool).await;
    let penalty = victim.penalty(10_000, 9_900).await;
    let current = victim.player.run.0;
    let replacement = uuid::Uuid::from_u128(1);
    victim.set_run(replacement).await;

    assert_eq!(victim.apply(&penalty).await, InventoryResult::NotPlaying);
    assert_eq!(victim.history(&penalty).await, InventoryRecovery::NotCommitted);
    victim.set_run(current).await;
    assert_eq!(victim.apply(&penalty).await, applied());
    victim.set_run(replacement).await;
    assert_eq!(victim.apply(&penalty).await, InventoryResult::NotPlaying);

    assert_eq!(victim.history(&penalty).await, recorded());
    assert_eq!(victim.carried().await, 9_900);
}

#[sqlx::test]
async fn reputation_checkpoints_replay_without_overwriting_a_later_rank(pool: PgPool) {
    use crate::{ReputationSave, StoredReputation};
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (run, token) = session(&database, owner).await;
    let character = create(&database, owner, "Anna", 5).await.id;
    assert_eq!(
        database.play_character(token, Some(character)).await.unwrap(),
        Selection::Selected
    );
    let commoner = StoredReputation {
        rank: "commoner".into(),
        murders: 0,
        progress: 0,
    };
    let warned = StoredReputation {
        rank: "warned".into(),
        murders: 1,
        progress: 0,
    };
    let outlaw = StoredReputation {
        rank: "outlaw".into(),
        murders: 2,
        progress: 0,
    };
    for _ in 0..2 {
        assert_eq!(
            database
                .save_reputation(run, token, character, (&commoner, &warned))
                .await
                .unwrap(),
            ReputationSave::Confirmed
        );
    }
    assert_eq!(
        database
            .save_reputation(run, token, character, (&warned, &outlaw))
            .await
            .unwrap(),
        ReputationSave::Confirmed
    );
    assert_eq!(
        database
            .save_reputation(run, token, character, (&commoner, &warned))
            .await
            .unwrap(),
        ReputationSave::Conflict
    );
    database.play_character(token, None).await.unwrap();
    assert_eq!(
        database
            .save_reputation(run, token, character, (&outlaw, &warned))
            .await
            .unwrap(),
        ReputationSave::NotSelected
    );

    let reloaded = database.load_character(owner, "Anna").await.unwrap().unwrap();
    assert_eq!(
        (reloaded.reputation, reloaded.murder_count, reloaded.reputation_progress),
        ("outlaw".into(), 2, 0)
    );
}

#[sqlx::test]
async fn reputation_recovery_reads_the_attempt_only_under_the_current_selection(pool: PgPool) {
    use crate::{ReputationSave, StoredReputation};
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (run, token) = session(&database, owner).await;
    let character = create(&database, owner, "Anna", 5).await.id;
    assert_eq!(
        database.play_character(token, Some(character)).await.unwrap(),
        Selection::Selected
    );
    let commoner = StoredReputation {
        rank: "commoner".into(),
        murders: 0,
        progress: 0,
    };
    let warned = StoredReputation {
        rank: "warned".into(),
        murders: 1,
        progress: 0,
    };
    assert_eq!(
        database
            .recover_reputation(run, token, character, &warned)
            .await
            .unwrap(),
        Some(false)
    );
    assert_eq!(
        database
            .save_reputation(run, token, character, (&commoner, &warned))
            .await
            .unwrap(),
        ReputationSave::Confirmed
    );
    assert_eq!(
        database
            .recover_reputation(run, token, character, &warned)
            .await
            .unwrap(),
        Some(true)
    );
    database.play_character(token, None).await.unwrap();
    assert_eq!(
        database
            .recover_reputation(run, token, character, &warned)
            .await
            .unwrap(),
        None
    );
}
