use std::cell::{Cell, RefCell};
use std::time::Duration;

#[cfg(feature = "obfuscation")]
use std::sync::Arc;

use storage::{CharacterRole, StorageError};
use tokio::sync::oneshot;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::jobs::{Jobs, database_deadline, retry_close};
use super::owners::grace_is_open;
use super::probe::{Answer, Probe};
use super::{PresenceLimits, admit_walk, game_master, stale_world};

#[cfg(feature = "obfuscation")]
pub(super) struct TakeoverGate {
    reached: oneshot::Sender<()>,
    resume: oneshot::Receiver<()>,
}

#[cfg(feature = "obfuscation")]
impl super::Presence {
    pub(crate) async fn pause_takeover_for_test(&self) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (reached, waiting) = oneshot::channel();
        let (release, resume) = oneshot::channel();
        let previous = self
            .0
            .takeover_gate
            .lock()
            .await
            .replace(TakeoverGate { reached, resume });
        assert!(previous.is_none());
        (waiting, release)
    }

    pub(super) async fn wait_at_takeover_gate(&self) {
        let gate = self.0.takeover_gate.lock().await.take();
        if let Some(TakeoverGate { reached, resume }) = gate {
            let _ = reached.send(());
            let _ = resume.await;
        }
    }

    pub(crate) async fn explicit_reputation_exit_for_test(&self, name: &str) -> super::PresenceSession {
        let played = self.played_for_reputation_test(name).await;
        let account = self
            .0
            .accounts
            .live()
            .into_iter()
            .find(|account| account.id == played.account)
            .unwrap();
        let owner = account.owner.lock().await;
        let Some(super::Owner {
            state: super::OwnerState::Online(link),
            token,
            ..
        }) = owner.as_ref()
        else {
            panic!("no active session for {name}");
        };
        super::PresenceSession {
            presence: self.clone(),
            account: account.clone(),
            token: *token,
            link: link.clone(),
        }
    }

    async fn only_online_link(&self) -> std::sync::Arc<super::Link> {
        let accounts = self.0.accounts.live();
        let [account] = accounts.as_slice() else {
            panic!("expected one active account");
        };
        let owner = account.owner.lock().await;
        let Some(super::OwnerState::Online(link)) = owner.as_ref().map(|owner| &owner.state) else {
            panic!("expected an online connection");
        };
        link.clone()
    }

    pub(crate) async fn staff_role_reads_for_test(&self) -> usize {
        self.only_online_link()
            .await
            .staff_role_reads
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) async fn fail_staff_role_reads_for_test(&self) {
        self.only_online_link()
            .await
            .fail_staff_role_reads
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) async fn trade_inventories_for_test(
        &self,
        participants: &[storage::InventoryParticipant; 2],
    ) -> Vec<storage::StoredInventory> {
        self.0
            .database
            .load_inventories(&[participants[0].character, participants[1].character])
            .await
            .unwrap()
    }

    pub(crate) async fn trade_operation_id_for_test(&self) -> storage::OperationId {
        self.0.database.new_operation_id().await.unwrap()
    }

    pub(crate) async fn trade_connection_for_test(&self, name: &str) -> Option<(game::PlayerId, u16, runtime::Outbox)> {
        for account in self.0.accounts.live() {
            let owner = account.owner.lock().await;
            let Some(super::OwnerState::Online(link)) = owner.as_ref().map(|owner| &owner.state) else {
                continue;
            };
            let playing = link.playing.lock().await;
            let Some(super::Playing::Active(played)) = playing.as_ref() else {
                continue;
            };
            if played.character.name == name {
                return Some((played.player, link.player_index, link.outbox.clone()));
            }
        }
        None
    }

    pub(crate) async fn reputation_for_test(&self, name: &str) -> Arc<crate::reputation::ReputationLedger> {
        self.played_for_reputation_test(name)
            .await
            .death
            .as_ref()
            .unwrap()
            .handle
            .reputation_ledger
            .clone()
            .unwrap()
    }

    pub(crate) async fn stale_reputation_stay_for_test(&self, name: &str) {
        let played = self.played_for_reputation_test(name).await;
        played.stale_position();
    }

    pub(super) async fn played_for_reputation_test(&self, name: &str) -> Arc<super::Played> {
        for account in self.0.accounts.live() {
            let owner = account.owner.lock().await;
            let Some(super::OwnerState::Online(link)) = owner.as_ref().map(|owner| &owner.state) else {
                continue;
            };
            let playing = link.playing.lock().await;
            if let Some(played) = playing.as_ref().map(super::Playing::played)
                && played.character.name == name
            {
                return played.clone();
            }
        }
        panic!("no active character {name}");
    }

    pub(crate) async fn delayed_reputation_save_for_test(
        &self,
        name: &str,
    ) -> impl Future<Output = Result<bool, StorageError>> + use<> {
        let (played, token) = self.reputation_selection_for_test(name).await;
        let presence = self.clone();
        async move {
            let result = presence.settle_reputation(&played, token).await?;
            Ok(matches!(result, super::reputation::ReputationExit::Ready))
        }
    }

    pub(crate) async fn final_reputation_save_for_test(
        &self,
        name: &str,
    ) -> impl Future<Output = Result<bool, StorageError>> + use<> {
        let (played, token) = self.reputation_selection_for_test(name).await;
        let presence = self.clone();
        async move {
            presence
                .save_position(&played, token, storage::AfterSave::ReturnToSelection)
                .await
        }
    }

    async fn reputation_selection_for_test(&self, name: &str) -> (Arc<super::Played>, storage::SessionToken) {
        let played = self.played_for_reputation_test(name).await;
        let account = self
            .0
            .accounts
            .live()
            .into_iter()
            .find(|account| account.id == played.account)
            .unwrap();
        let token = account.owner.lock().await.as_ref().unwrap().token;
        (played, token)
    }

    pub(crate) async fn reputation_exit_debt_for_test(
        &self,
        name: &str,
    ) -> (CancellationToken, Arc<crate::death::DeathInbox>) {
        let played = self.played_for_reputation_test(name).await;
        (
            played.progress.stopped.clone(),
            played.death.as_ref().unwrap().handle.inbox.clone(),
        )
    }

    /// Leaves the character owing the Zen of a death it did not have to die for.
    pub(crate) async fn owe_zen_for_test(&self, name: &str) -> bool {
        for account in self.0.accounts.live() {
            let owner = account.owner.lock().await;
            let Some(super::OwnerState::Online(link)) = owner.as_ref().map(|owner| &owner.state) else {
                continue;
            };
            let playing = link.playing.lock().await;
            let Some(super::Playing::Active(played)) = playing.as_ref() else {
                continue;
            };
            let Some(death) = played.death.as_ref().filter(|_| played.character.name == name) else {
                continue;
            };
            death.handle.inbox.push(crate::death::DeathFacts {
                serial: u64::MAX,
                cause: crate::death::DeathCause::Monster,
                rank_at_death: None,
                map: game::MapNumber(0),
                cell: game::Cell { x: 178, y: 116 },
                save: None,
                level: 10,
                item: None,
            });
            return true;
        }
        false
    }

    /// As after a charge nobody could confirm: the character plays on, and its losses stay unsaved.
    pub(crate) async fn give_up_zen_for_test(&self, name: &str) {
        for account in self.0.accounts.live() {
            let owner = account.owner.lock().await;
            let Some(super::OwnerState::Online(link)) = owner.as_ref().map(|owner| &owner.state) else {
                continue;
            };
            let playing = link.playing.lock().await;
            let Some(super::Playing::Active(played)) = playing.as_ref() else {
                continue;
            };
            if let Some(death) = played.death.as_ref().filter(|_| played.character.name == name) {
                death.handle.inbox.abandon_zen();
            }
        }
    }

    /// Holds what every writer of the playing character waits for.
    pub(crate) async fn hold_checkpoint_for_test(&self, held: oneshot::Sender<()>, release: oneshot::Receiver<()>) {
        let link = self.only_online_link().await;
        let played = link
            .playing
            .lock()
            .await
            .as_ref()
            .expect("a character")
            .played()
            .clone();
        let _checkpoint = played.progress.checkpoint.lock().await;
        let _ = held.send(());
        let _ = release.await;
    }

    pub(crate) async fn set_ground_pending_for_test(&self, name: &str, pending: bool) -> bool {
        self.set_ground_mark_for_test(
            name,
            pending.then_some(crate::character_inventory::GroundRequestKind::DeathDrop),
        )
        .await
    }

    pub(crate) async fn set_ground_mark_for_test(
        &self,
        name: &str,
        pending: Option<crate::character_inventory::GroundRequestKind>,
    ) -> bool {
        for account in self.0.accounts.live() {
            let owner = account.owner.lock().await;
            let Some(super::OwnerState::Online(link)) = owner.as_ref().map(|owner| &owner.state) else {
                continue;
            };
            let playing = link.playing.lock().await;
            let Some(super::Playing::Active(played)) = playing.as_ref() else {
                continue;
            };
            if played.character.name == name {
                played.inventory.state.lock().unwrap().ground_pending = pending;
                return true;
            }
        }
        false
    }

    /// Settles a death's drop; `true` when the item is confirmed on the floor at once.
    pub(crate) async fn drop_death_item_for_test(&self, map: game::MapNumber, cell: game::Cell) -> bool {
        matches!(
            self.death_drop_for_test(map, cell).await,
            super::ground::DeathDrop::Left
        )
    }

    pub(crate) async fn reserve_aimed_shot_from_death_test(&self) -> Option<bool> {
        let link = self.only_online_link().await;
        let playing = link.playing.lock().await;
        let Some(super::Playing::Active(played)) = playing.as_ref() else {
            return None;
        };
        self.reserve_aimed_shot_for_test(played).await
    }

    pub(crate) async fn expire_death_drop_projection_for_test(&self) {
        let link = self.only_online_link().await;
        let played = link.playing.lock().await;
        let Some(super::Playing::Active(played)) = played.as_ref() else {
            panic!("expected an active character");
        };
        self.expire_death_inventory(played);
    }

    pub(crate) async fn death_drop_reports_locked_items_for_test(
        &self,
        map: game::MapNumber,
        cell: game::Cell,
    ) -> bool {
        matches!(
            self.death_drop_for_test(map, cell).await,
            super::ground::DeathDrop::Abandoned("storage rejected the death drop because items are locked")
        )
    }

    pub(crate) async fn death_drop_rejects_a_replaced_slot_for_test(
        &self,
        map: game::MapNumber,
        cell: game::Cell,
    ) -> bool {
        let link = self.only_online_link().await;
        let played = match link.playing.lock().await.as_ref() {
            Some(super::Playing::Active(played)) => played.clone(),
            _ => panic!("expected an active character"),
        };
        self.death_drop_with_replaced_slot_for_test(&played, (12, map, cell))
            .await
            == Some(true)
    }

    /// Whether the item left, when a drop had to wait for its receipt.
    pub(crate) async fn doubtful_death_drop_for_test(&self, map: game::MapNumber, cell: game::Cell) -> Option<bool> {
        match self.death_drop_for_test(map, cell).await {
            super::ground::DeathDrop::InDoubt(answer) => {
                Some(matches!(answer.await, Ok(super::ground::DeathDrop::Left)))
            }
            _ => None,
        }
    }

    /// Returns once a pending floor request frees the inventory while `playing` is held, as an exit holds it.
    pub(crate) async fn ground_mark_clears_during_an_exit_for_test(&self) {
        let link = self.only_online_link().await;
        let inventory = self.active_inventory_for_test().await;
        let pending = || inventory.state.lock().unwrap().ground_pending.is_some();
        let pause = std::time::Duration::from_millis(20);
        while !pending() {
            tokio::time::sleep(pause).await;
        }
        let _exit = link.playing.lock().await;
        while pending() {
            tokio::time::sleep(pause).await;
        }
    }

    // The first backpack item, without the dice that choose it.
    async fn death_drop_for_test(&self, map: game::MapNumber, cell: game::Cell) -> super::ground::DeathDrop {
        let link = self.only_online_link().await;
        let played = match link.playing.lock().await.as_ref() {
            Some(super::Playing::Active(played)) => played.clone(),
            _ => panic!("expected an active character"),
        };
        let account = self.0.accounts.live().pop().expect("one account");
        let token = account.owner.lock().await.as_ref().expect("an owner").token;
        let item = played
            .inventory
            .state
            .lock()
            .unwrap()
            .slots
            .get(&12)
            .expect("an item")
            .id;
        self.drop_on_death(&played, token, (item, map, cell), self.death_drop_window())
            .await
    }

    pub(crate) async fn set_inventory_pending_for_test(&self, pending: bool) {
        let inventory = self.active_inventory_for_test().await;
        inventory.state.lock().unwrap().pending = pending.then(|| storage::InventoryOperation {
            id: storage::OperationId::from_u128(1),
            changes: Vec::new(),
        });
    }

    pub(crate) async fn trade_reserved_for_test(&self, name: &str) -> Option<bool> {
        for account in self.0.accounts.live() {
            let owner = account.owner.lock().await;
            let Some(super::OwnerState::Online(link)) = owner.as_ref().map(|owner| &owner.state) else {
                continue;
            };
            let playing = link.playing.lock().await;
            let Some(super::Playing::Active(played)) = playing.as_ref() else {
                continue;
            };
            if played.character.name == name {
                return Some(played.inventory.trade.is_reserved());
            }
        }
        None
    }

    pub(crate) async fn wear_held_for_test(&self, name: &str) -> Option<bool> {
        for account in self.0.accounts.live() {
            let owner = account.owner.lock().await;
            let Some(super::OwnerState::Online(link)) = owner.as_ref().map(|owner| &owner.state) else {
                continue;
            };
            let playing = link.playing.lock().await;
            let Some(super::Playing::Active(played)) = playing.as_ref() else {
                continue;
            };
            if played.character.name == name {
                return Some(played.inventory.state.lock().unwrap().wear.is_held());
            }
        }
        None
    }

    /// Ends the grace of the retained character and disarms the alarm that would release it.
    pub(crate) async fn end_grace_for_test(&self) {
        let link = self.only_online_link().await;
        let mut playing = link.playing.lock().await;
        let Some(super::Playing::Waiting(detached)) = playing.as_mut() else {
            panic!("expected a retained character");
        };
        detached.alarm.cancel();
        detached.expires = Instant::now();
    }

    pub(crate) async fn character_request_in_flight_for_test(&self) -> bool {
        self.only_online_link().await.probe.is_busy()
    }

    pub(crate) async fn active_inventory_for_test(&self) -> crate::character_inventory::SharedInventory {
        let link = self.only_online_link().await;
        let playing = link.playing.lock().await;
        let Some(super::Playing::Active(played)) = playing.as_ref() else {
            panic!("expected an active character");
        };
        played.inventory.clone()
    }

    pub(crate) async fn report_death_for_test(
        &self,
        facts: crate::death::DeathFacts,
    ) -> Arc<super::death::DeathSession> {
        let link = self.only_online_link().await;
        let playing = link.playing.lock().await;
        let Some(super::Playing::Active(played)) = playing.as_ref() else {
            panic!("expected an active character");
        };
        let death = played.death.as_ref().expect("the profile has death rules");
        death.handle.inbox.push(facts);
        Arc::clone(death)
    }

    pub(crate) fn cut_jobs_for_test(&self) {
        self.0.jobs.shutdown.cancel();
    }

    pub(crate) async fn death_item_choice_is_pending_for_test(&self, serial: u64) -> bool {
        let link = self.only_online_link().await;
        let playing = link.playing.lock().await;
        let Some(super::Playing::Active(played)) = playing.as_ref() else {
            panic!("expected an active character");
        };
        let death = played.death.as_ref().expect("the profile has death rules");
        death.handle.inbox.item_choice_is_pending(serial)
    }

    /// The balance a respawn would send now.
    pub(crate) async fn death_balance_for_test(&self) -> Option<u32> {
        let link = self.only_online_link().await;
        let playing = link.playing.lock().await;
        let Some(super::Playing::Active(played)) = playing.as_ref() else {
            panic!("expected an active character");
        };
        let death = played.death.as_ref().expect("the profile has death rules");
        (death.handle.carried_zen)()
    }

    pub(crate) async fn kill_for_test(&self, player: game::PlayerId) -> Result<(), &'static str> {
        let (outcome, done) = oneshot::channel();
        let hit = crate::world_thread::ToWorld::Damage {
            player,
            amount: u32::MAX,
            cause: crate::world_thread::DeathCause::Monster,
            outcome,
        };
        self.0.world.send(hit).map_err(|_| "the world stopped")?;
        match done.await {
            Ok(crate::world_thread::DamageOutcome::Killed) => Ok(()),
            _ => Err("the hit did not kill"),
        }
    }

    /// Takes one unit from the weapon in hand, as a blow would.
    pub(crate) async fn wear_weapon_for_test(&self) {
        let inventory = self.active_inventory_for_test().await;
        let mut guard = inventory.state.lock().unwrap();
        let state = &mut *guard;
        let item = state.slots.get_mut(&0).expect("a weapon in hand");
        assert!(state.wear.take_unit(item.id, &mut item.instance.durability, 2, 1));
    }

    pub(crate) async fn weapon_durability_for_test(&self) -> u8 {
        let inventory = self.active_inventory_for_test().await;
        let state = inventory.state.lock().unwrap();
        state.slots.get(&0).expect("a weapon in hand").instance.durability
    }

    /// Whether the pending wear of the playing character could be written now.
    pub(crate) async fn flush_active_wear_for_test(&self) -> bool {
        let link = self.only_online_link().await;
        let accounts = self.0.accounts.live();
        let token = accounts[0].owner.lock().await.as_ref().expect("an owner").token;
        let playing = link.playing.lock().await;
        let Some(super::Playing::Active(played)) = playing.as_ref() else {
            panic!("expected an active character");
        };
        self.flush_wear(played, token).await.is_some()
    }

    pub(crate) async fn set_live_zen_for_test(&self, zen: u64) {
        let link = self.only_online_link().await;
        let playing = link.playing.lock().await;
        let Some(super::Playing::Active(played)) = playing.as_ref() else {
            panic!("expected an active character");
        };
        played.inventory.state.lock().unwrap().zen = zen;
    }

    pub(crate) async fn pause_active_character_for_test(
        &self,
        ready: oneshot::Sender<game::PlayerId>,
        release: oneshot::Receiver<()>,
    ) {
        let link = self.only_online_link().await;
        let playing = link.playing.lock().await;
        let Some(super::Playing::Active(played)) = playing.as_ref() else {
            panic!("expected an active character");
        };
        let _ = ready.send(played.player);
        let _ = release.await;
    }

    /// Hands the session to a new token, as a takeover would, keeping the selected character.
    pub(crate) async fn relay_token_for_test(&self) -> Result<(), Box<dyn std::error::Error>> {
        let accounts = self.0.accounts.live();
        let account = accounts.first().ok_or("no live account")?;
        let character = self.active_played_for_test().await.character.id;
        let token = self.rotate_token_for_test(account.id).await?;
        self.0.database.play_character(token, Some(character)).await?;
        account.owner.lock().await.as_mut().ok_or("no owner")?.token = token;
        Ok(())
    }

    /// Whether spending is vetoed until ownership of the character is confirmed.
    pub(crate) async fn spending_is_disowned_for_test(&self) -> bool {
        let played = self.active_played_for_test().await;
        played.progress.disowned.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Keeps ownership from being settled, and says when a write found the selection lost.
    pub(crate) async fn hold_ownership_for_test(
        &self,
        (locked, disowned): (oneshot::Sender<()>, oneshot::Sender<()>),
        release: oneshot::Receiver<()>,
    ) {
        let played = self.active_played_for_test().await;
        let accounts = self.0.accounts.live();
        let _owner = accounts.first().expect("a live account").owner.lock().await;
        let _ = locked.send(());
        while !played.progress.disowned.load(std::sync::atomic::Ordering::Acquire) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let _ = disowned.send(());
        let _ = release.await;
    }

    /// Puts the given `(position, key)` pairs in the world's list of `player`, without waiting for the character.
    pub(crate) async fn replace_skills_for_test(&self, player: game::PlayerId, saved: &[(u8, &str)]) -> bool {
        let saved = saved
            .iter()
            .map(|&(position, key)| game::skills::SkillPlace {
                position,
                skill: game::skills::SkillKey(key.to_owned()),
                level: 0,
            })
            .collect();
        self.0.world.relist(player, saved, None).await == Some(true)
    }

    /// Everything that guards the inventory of `name`, to hold it as a background writer does.
    pub(crate) async fn shared_inventory_for_test(
        &self,
        name: &str,
    ) -> Option<crate::character_inventory::SharedInventory> {
        let link = self.only_online_link().await;
        let playing = link.playing.lock().await;
        let Some(super::Playing::Active(played)) = playing.as_ref() else {
            return None;
        };
        (played.character.name == name).then(|| played.inventory.clone())
    }

    /// The inventory in memory of `name`, to hold while its player is busy with a request.
    pub(crate) async fn inventory_for_test(
        &self,
        name: &str,
    ) -> Option<std::sync::Arc<std::sync::Mutex<crate::character_inventory::CharacterInventory>>> {
        let link = self.only_online_link().await;
        let playing = link.playing.lock().await;
        let Some(super::Playing::Active(played)) = playing.as_ref() else {
            return None;
        };
        (played.character.name == name).then(|| played.inventory.state.clone())
    }

    pub(crate) async fn last_message_for_test(&self) -> Option<u8> {
        self.only_online_link().await.last_message()
    }
}

#[tokio::test]
async fn an_exit_task_panic_refuses_the_exit_without_reporting_a_database_error() {
    let jobs = Jobs::default();
    let task = jobs.spawn(async { panic!("simulated exit failure") }).unwrap();
    assert!(matches!(super::exit_result(task).await, Ok(false)));
    assert!(jobs.failed.is_cancelled());
}

#[test]
fn ignored_walks_do_not_postpone_the_next_accepted_request() {
    let first = Instant::now();
    let interval = Duration::from_millis(100);
    let mut last = None;
    assert!(admit_walk(&mut last, first, interval));
    assert!(!admit_walk(&mut last, first + Duration::from_millis(99), interval));
    assert!(admit_walk(&mut last, first + interval, interval));
}

#[tokio::test(start_paused = true)]
async fn a_silent_connection_has_two_chances_over_six_seconds() {
    let probe = Probe::default();
    let cancelled = CancellationToken::new();
    let disconnected = CancellationToken::new();
    let start = Instant::now();
    let sent = RefCell::new(Vec::new());
    let answer = probe
        .ask(Duration::from_secs(3), &cancelled, &disconnected, || {
            sent.borrow_mut().push(start.elapsed());
            true
        })
        .await;

    assert_eq!(answer, Answer::Silent);
    assert_eq!(sent.into_inner(), [Duration::ZERO, Duration::from_secs(3)]);
    assert_eq!(start.elapsed(), Duration::from_secs(6));
}

#[tokio::test(start_paused = true)]
async fn only_the_connection_that_was_asked_can_keep_its_session() {
    let probe = Probe::default();
    let other_connection = Probe::default();
    let cancelled = CancellationToken::new();
    let disconnected = CancellationToken::new();
    let answer = probe.ask(Duration::from_secs(3), &cancelled, &disconnected, || {
        other_connection.reply();
        true
    });
    tokio::pin!(answer);
    assert!(
        std::future::poll_fn(|context| {
            std::task::Poll::Ready(std::future::Future::poll(answer.as_mut(), context).is_pending())
        })
        .await
    );
    probe.reply();
    assert_eq!(answer.await, Answer::Alive);
}

#[tokio::test(start_paused = true)]
async fn a_busy_connection_can_answer_its_pending_ping_after_the_request_finishes() {
    let probe = Probe::default();
    let cancelled = CancellationToken::new();
    let disconnected = CancellationToken::new();
    let request = probe.handling_request();
    let answer = probe.ask(Duration::from_secs(1), &cancelled, &disconnected, || true);
    tokio::pin!(answer);

    tokio::select! {
        result = &mut answer => panic!("the busy connection stopped waiting for its reply: {result:?}"),
        () = tokio::time::sleep(Duration::from_secs(3)) => {}
    }
    drop(request);
    probe.reply();
    assert_eq!(answer.await, Answer::Alive);
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_login_does_not_take_over() {
    let probe = Probe::default();
    let cancelled = CancellationToken::new();
    let disconnected = CancellationToken::new();
    let answer = probe.ask(Duration::from_secs(3), &cancelled, &disconnected, || {
        cancelled.cancel();
        true
    });
    assert_eq!(answer.await, Answer::Cancelled);
}

#[test]
fn a_world_stops_blocking_logins_when_its_renewal_expires() {
    let stale_after = Duration::from_secs(120);
    assert!(!stale_world(Some(119), stale_after));
    assert!(stale_world(Some(121), stale_after));
    assert!(stale_world(None, stale_after));
}

#[test]
fn safe_zones_have_a_shorter_grace() {
    let limits = PresenceLimits {
        staff_role_check: Duration::from_secs(10),
        ground_lifetime: Duration::from_secs(120),
        save_interval: Duration::from_secs(60),
        ping_wait: Duration::from_secs(3),
        world_stale_after: Duration::from_secs(120),
        reconnect_grace: Duration::from_secs(60),
        receipt_retention_floor: Duration::from_secs(86_400),
        receipt_resend: Duration::from_secs(43_200),
        safe_zone_grace: Duration::from_secs(10),
        database_connections: std::num::NonZeroU32::MIN,
        database_timeout: Duration::from_secs(5),
        retry_interval: Duration::from_secs(2),
    };
    assert_eq!(limits.grace(true), Duration::from_secs(10));
    assert_eq!(limits.grace(false), Duration::from_secs(60));
}

#[tokio::test(start_paused = true)]
async fn disconnecting_during_the_first_ping_frees_the_account_immediately() {
    let probe = Probe::default();
    let cancelled = CancellationToken::new();
    let disconnected = CancellationToken::new();
    let start = Instant::now();
    let answer = probe.ask(Duration::from_secs(3), &cancelled, &disconnected, || {
        disconnected.cancel();
        true
    });
    assert_eq!(answer.await, Answer::Silent);
    assert_eq!(Instant::now(), start);
}

#[tokio::test(start_paused = true)]
async fn database_requests_stop_waiting_at_the_configured_timeout() {
    let result = database_deadline::<()>(Duration::from_secs(3), "open_session", std::future::pending()).await;
    assert!(matches!(result, Err(StorageError::Unavailable(_))));
}

#[tokio::test(start_paused = true)]
async fn shutdown_waits_for_the_running_open_and_refuses_new_work() {
    let jobs = Jobs::default();
    let (finish, commit) = oneshot::channel::<()>();
    let (result, mut completed) = oneshot::channel();
    let started = jobs.spawn(async move {
        let _ = commit.await;
        let _ = result.send(());
    });
    assert!(started.is_some());

    let draining = jobs.drain();
    tokio::pin!(draining);
    tokio::select! {
        biased;
        () = &mut draining => panic!("shutdown finished while an opening was in flight"),
        () = tokio::task::yield_now() => {}
    }
    assert!(jobs.shutdown.is_cancelled());
    assert!(jobs.spawn(async {}).is_none());
    assert!(finish.send(()).is_ok());
    draining.await;
    assert_eq!(completed.try_recv(), Ok(()));
}

#[tokio::test(start_paused = true)]
async fn deletion_retries_at_the_configured_interval_until_postgres_recovers() {
    let shutdown = CancellationToken::new();
    let start = Instant::now();
    let mut attempts = Vec::new();
    retry_close(Duration::from_secs(2), &shutdown, || {
        attempts.push(start.elapsed());
        if attempts.len() == 1 {
            return std::future::ready(Err(StorageError::Unavailable("disconnected".to_owned())));
        }
        std::future::ready(Ok(()))
    })
    .await;
    assert_eq!(attempts, [Duration::from_secs(2), Duration::from_secs(4)]);
}

#[tokio::test(start_paused = true)]
async fn shutdown_cancels_a_delete_waiting_to_be_retried() {
    let shutdown = CancellationToken::new();
    let start = Instant::now();
    let attempted = Cell::new(false);
    let retry = retry_close(Duration::from_secs(30), &shutdown, || {
        attempted.set(true);
        std::future::ready(Ok(()))
    });
    let stop = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        shutdown.cancel();
    };
    tokio::join!(retry, stop);
    assert!(!attempted.get());
    assert_eq!(start.elapsed(), Duration::from_secs(1));
}

#[tokio::test(start_paused = true)]
async fn a_character_cannot_be_resumed_after_its_grace_expires_during_the_database_claim() {
    let expires = Instant::now() + Duration::from_secs(10);
    assert!(grace_is_open(expires));
    let claim = database_deadline(Duration::from_secs(20), "take_over_session", async {
        tokio::time::sleep(Duration::from_secs(10)).await;
        Ok(())
    })
    .await;
    assert_eq!(claim, Ok(()));
    assert!(!grace_is_open(expires));
}

#[test]
fn replacing_a_playing_connection_is_counted_once_even_if_its_character_is_resumed() {
    let cuts = super::Cuts::default();
    let replaced = super::Cut::Replaced { last_message: None };
    cuts.count_cut(replaced);
    cuts.finish_retention(replaced, true);
    assert_eq!(
        cuts.counts(),
        super::CutCounts {
            replaced: 1,
            ..super::CutCounts::default()
        }
    );
}

#[test]
fn expiration_does_not_count_a_replaced_connection_twice() {
    let cuts = super::Cuts::default();
    let replaced = super::Cut::Replaced { last_message: None };
    cuts.count_cut(replaced);
    cuts.finish_retention(replaced, false);
    assert_eq!(
        cuts.counts(),
        super::CutCounts {
            replaced: 1,
            ..super::CutCounts::default()
        }
    );
}

#[cfg(feature = "obfuscation")]
impl super::Presence {
    pub(crate) async fn reservation(&self, id: storage::AccountId) -> Option<(game::PlayerId, Instant)> {
        let account = self.0.accounts.get(id);
        let owner = account.owner.lock().await;
        let super::OwnerState::Detached(detached) = &owner.as_ref()?.state else {
            return None;
        };
        Some((detached.played.player, detached.expires))
    }
}

#[test]
fn trade_cancellation_and_receipt_publication_have_one_winner() {
    use std::sync::{Arc, Barrier};

    for _ in 0..100 {
        let lease = Arc::new(super::TradeLease::default());
        let barrier = Arc::new(Barrier::new(2));
        let cancel_lease = lease.clone();
        let cancel_barrier = barrier.clone();
        let cancelling = std::thread::spawn(move || {
            cancel_barrier.wait();
            cancel_lease.cancel()
        });
        barrier.wait();
        let published = lease.claim_publication();
        let cancelled = cancelling.join().unwrap();
        assert_ne!(published, cancelled);
        assert_eq!(lease.claim_publication(), published);
    }
    let authorized = super::TradeLease::default();
    assert!(authorized.seal());
    assert!(authorized.claim_publication());
    assert!(!authorized.cancel());
}

#[test]
fn game_masters_and_administrators_count_as_game_masters() {
    use CharacterRole::{Administrator, GameMaster, Moderator};

    assert!(game_master(Ok(Some(GameMaster))));
    assert!(!game_master(Ok(Some(Moderator))));
    assert!(game_master(Ok(Some(Administrator))));
    assert!(!game_master(Ok(None)));
}

#[test]
fn an_unreadable_role_leaves_an_ordinary_player() {
    assert!(!game_master(Err(StorageError::Unavailable("gone".to_owned()))));
}
