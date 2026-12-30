use crate::luau_module::Scripts;
use std::cell::{Cell as Shared, RefCell};
use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, OwnedMutexGuard, oneshot};

use game::{Cell, DeathRules, LevelTier, LevelTiers, MapNumber, PenaltyReply, RankPenalty, Reputation};
use storage::{InventoryOutcome, InventoryRecovery, ItemId, OperationId};

use super::{
    Charge, Charging, DeathDrop, DeathSession, Forfeited, PlannedVaults, VaultRead, Vaults, Wallet, ZenState, forfeit,
    left_unpaid, may_charge, recorded_reply, retry_window_of, settle_within, zen_unpaid,
};
use crate::death::{DeathCause, DeathFacts, DeathHandle};
use crate::death_zen::DeathZen;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Sent {
    id: OperationId,
    /// Balance expected and left.
    carried: (u64, u64),
    /// Position, balance expected and balance left.
    vaults: Vec<(u16, u64, u64)>,
}

/// Carried balance expected and left, then the same for each vault.
type Balances = ((u64, u64), Vec<(u16, u64, u64)>);

#[derive(Default)]
struct Scripted {
    carried: Shared<u64>,
    main_vault: Shared<u64>,
    unreadable: Shared<bool>,
    busy: Shared<bool>,
    withdrawn: Shared<bool>,
    gate: Arc<Mutex<()>>,
    window: Shared<Duration>,
    /// Set when the reconnect grace differs from the resend window.
    grace: Shared<Option<Duration>>,
    /// The mark an earlier writer left, and what each attempt kept as its own.
    earlier: Shared<Option<u128>>,
    kept: RefCell<Vec<Option<OperationId>>>,
    reads: Shared<u32>,
    ids: Shared<u128>,
    replies: RefCell<VecDeque<PenaltyReply>>,
    sent: RefCell<Vec<Sent>>,
    recoveries: Shared<u32>,
    /// What the receipt says, when it is not that nothing was applied.
    receipt: Shared<Option<Option<bool>>>,
    receipt_hangs: Shared<bool>,
    reloads: Shared<u32>,
    reload_fails: Shared<bool>,
    hangs: Shared<bool>,
    floor_busy: Shared<bool>,
    choice_waits: Shared<bool>,
    /// What the floor answers next; it takes the item once these run out.
    floor: RefCell<VecDeque<DeathDrop>>,
    dropped: RefCell<Vec<ItemId>>,
}

impl Scripted {
    fn new(carried: u64, replies: &[PenaltyReply]) -> Self {
        let wallet = Self::default();
        wallet.carried.set(carried);
        wallet.main_vault.set(500);
        wallet.window.set(Duration::from_secs(60));
        *wallet.replies.borrow_mut() = replies.iter().copied().collect();
        wallet
    }

    /// Every write has to happen with the other writers kept out.
    fn assert_held(&self) {
        assert!(self.gate.try_lock().is_err(), "written without holding the inventory");
    }

    fn balances(&self) -> Vec<Balances> {
        let sent = self.sent.borrow();
        sent.iter()
            .map(|command| (command.carried, command.vaults.clone()))
            .collect()
    }
}

impl Wallet for &Scripted {
    type Command = Sent;
    type Hold = OwnedMutexGuard<()>;

    async fn hold(&self) -> Self::Hold {
        Arc::clone(&self.gate).lock_owned().await
    }

    fn withdrawn(&self) -> bool {
        self.withdrawn.get()
    }

    fn retry_window(&self) -> Duration {
        self.grace.get().unwrap_or(self.window.get())
    }

    fn resend_window(&self) -> Duration {
        self.window.get()
    }

    async fn settle_earlier_write(&self, own: Option<OperationId>) {
        self.assert_held();
        self.kept.borrow_mut().push(own);
        self.earlier.set(None);
    }

    fn reputation(&self) -> Reputation {
        Reputation::Commoner
    }

    fn balance(&self) -> Option<u64> {
        (!self.busy.get() && self.earlier.get().is_none()).then(|| self.carried.get())
    }

    async fn read_vaults(&self, positions: Vec<u16>) -> VaultRead {
        self.reads.set(self.reads.get() + 1);
        if self.unreadable.get() {
            return VaultRead::Failed;
        }
        assert_eq!(positions, [0], "without a script only the main vault is read");
        VaultRead::Read(Vaults {
            selected: 0,
            balances: vec![(0, self.main_vault.get())],
        })
    }

    async fn new_id(&self) -> Option<OperationId> {
        self.ids.set(self.ids.get() + 1);
        Some(OperationId::from_u128(self.ids.get()))
    }

    fn plan(
        &self,
        id: OperationId,
        carried: (u64, u64),
        vaults: Option<PlannedVaults>,
        _save: Option<storage::DeathSave>,
    ) -> Option<Sent> {
        Some(Sent {
            id,
            carried,
            vaults: vaults.map(|planned| planned.losses).unwrap_or_default(),
        })
    }

    fn id(command: &Sent) -> OperationId {
        command.id
    }

    fn reserve(&self, _command: &Sent) -> bool {
        !self.busy.get()
    }

    async fn send(&mut self, command: &Sent) -> PenaltyReply {
        self.assert_held();
        self.sent.borrow_mut().push(command.clone());
        if self.hangs.get() {
            std::future::pending::<()>().await;
        }
        self.replies.borrow_mut().pop_front().expect("a scripted reply")
    }

    async fn recover(&self, _command: &Sent) -> Option<bool> {
        self.recoveries.set(self.recoveries.get() + 1);
        if self.receipt_hangs.get() {
            std::future::pending::<()>().await;
        }
        self.receipt.get().unwrap_or(Some(false))
    }

    async fn reload(&self, _id: OperationId, _settled: bool) -> bool {
        self.assert_held();
        if self.reload_fails.get() {
            return false;
        }
        self.reloads.set(self.reloads.get() + 1);
        true
    }

    async fn choose_item(&self, _serial: u64) -> Option<Option<ItemId>> {
        (!self.choice_waits.get()).then_some(Some(item(12)))
    }

    async fn drop_item(&self, item: ItemId, _facts: DeathFacts, _remaining: Duration) -> DeathDrop {
        self.assert_held();
        if self.floor_busy.get() {
            return DeathDrop::Busy;
        }
        self.dropped.borrow_mut().push(item);
        self.floor.borrow_mut().pop_front().unwrap_or(DeathDrop::Left)
    }
}

fn item(number: u8) -> ItemId {
    ItemId::from_u128(number.into())
}

fn tiers(percent: u8) -> LevelTiers {
    LevelTiers::new(vec![LevelTier { from_level: 1, percent }]).unwrap()
}

/// Without a script, a death takes these shares of the backpack and of the main vault.
fn session_taking(carried: u8, main_vault: u8) -> DeathSession {
    session_over(tiers(carried), tiers(main_vault))
}

fn session_over(zen: LevelTiers, main_vault_zen: LevelTiers) -> DeathSession {
    let rank = RankPenalty {
        experience: LevelTiers::default(),
        zen,
        main_vault_zen,
        item_drop: None,
    };
    let rules = DeathRules {
        respawn_after: Duration::from_secs(3),
        respawn_pulse_milliseconds: NonZeroU32::MIN,
        hero_system: false,
        pvp_item_drop: None,
        respawn_attempts: 1,
        respawn_areas: Default::default(),
        ranks: std::array::from_fn(|_| rank.clone()),
    };
    let handle = DeathHandle::new(Arc::new(rules), Arc::new(|| None), 0);
    let zen_rule = DeathZen::prepare(None, &Scripts::of(std::path::Path::new("")), None, 3).unwrap();
    DeathSession::new(handle, Arc::new(zen_rule))
}

fn session() -> DeathSession {
    session_taking(10, 1)
}

fn die(session: &DeathSession, serial: u64, cause: DeathCause) {
    die_with_item(session, serial, cause, None);
}

fn die_with_item(session: &DeathSession, serial: u64, cause: DeathCause, item: Option<ItemId>) {
    session.handle.inbox.push(DeathFacts {
        item,
        ..death_record(serial, cause)
    });
}

fn death_record(serial: u64, cause: DeathCause) -> DeathFacts {
    DeathFacts {
        serial,
        cause,
        rank_at_death: None,
        map: MapNumber(0),
        cell: Cell { x: 1, y: 1 },
        save: None,
        level: 10,
        item: None,
    }
}

type Ledger = VecDeque<Charge<Sent>>;

async fn round(session: &DeathSession, ledger: &mut Ledger, mut wallet: &Scripted) -> bool {
    super::round(session, ledger, &mut wallet).await
}

/// A session that died once, with the ledger its charges go to.
fn dead() -> (DeathSession, Ledger) {
    dead_with_item(None)
}

fn dead_with_item(item: Option<ItemId>) -> (DeathSession, Ledger) {
    let session = session();
    die_with_item(&session, 1, DeathCause::Monster, item);
    (session, Ledger::new())
}

fn both() -> Balances {
    ((1000, 900), vec![(0, 500, 495)])
}

#[tokio::test]
async fn a_level_reached_before_the_charge_does_not_change_the_losses() {
    let tier = |from_level, percent| LevelTier { from_level, percent };
    let zen = LevelTiers::new(vec![tier(1, 10), tier(100, 50)]).unwrap();
    for (level, left) in [(99, 900), (100, 500)] {
        let session = session_over(zen.clone(), LevelTiers::default());
        session.handle.inbox.push(DeathFacts {
            serial: 1,
            cause: DeathCause::Monster,
            rank_at_death: None,
            map: MapNumber(0),
            cell: Cell { x: 1, y: 1 },
            save: None,
            level,
            item: None,
        });
        let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
        round(&session, &mut Ledger::new(), &wallet).await;
        let carried: Vec<_> = wallet.sent.borrow().iter().map(|sent| sent.carried).collect();
        assert_eq!(carried, [(1000, left)], "died at level {level}");
    }
}

#[tokio::test]
async fn one_death_charges_backpack_and_main_vault_together_once() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(wallet.balances(), [both()]);
    assert_eq!((wallet.reads.get(), wallet.reloads.get()), (1, 1));
}

#[tokio::test]
async fn players_take_nothing() {
    let session = session();
    let mut ledger = Ledger::new();
    let wallet = Scripted::new(1000, &[]);
    die(&session, 1, DeathCause::Player(game::PlayerId::default()));
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(wallet.reads.get(), 0);
}

#[tokio::test]
async fn an_unreadable_main_vault_takes_nothing_until_it_is_read() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    wallet.unreadable.set(true);
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert!(wallet.sent.borrow().is_empty());
    wallet.unreadable.set(false);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(wallet.balances(), [both()]);
}

#[tokio::test]
async fn an_unknown_outcome_resends_the_same_command_without_reading_again() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Unknown, PenaltyReply::Committed]);
    assert!(!round(&session, &mut ledger, &wallet).await);
    wallet.carried.set(900);
    wallet.main_vault.set(495);
    assert!(round(&session, &mut ledger, &wallet).await);
    let sent = wallet.sent.borrow();
    assert_eq!(sent[0], sent[1]);
    assert_eq!(wallet.reads.get(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_send_cancelled_midway_is_resent_as_it_was() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    wallet.hangs.set(true);
    let cancelled = tokio::time::timeout(Duration::from_millis(1), round(&session, &mut ledger, &wallet)).await;
    assert!(cancelled.is_err());
    wallet.hangs.set(false);
    assert!(round(&session, &mut ledger, &wallet).await);
    let sent = wallet.sent.borrow();
    assert_eq!((sent.len(), &sent[0]), (2, &sent[1]));
}

#[tokio::test]
async fn a_stale_balance_only_limits_the_losses_already_decided() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Stale, PenaltyReply::Committed]);
    assert!(!round(&session, &mut ledger, &wallet).await);
    // Asked again, the rule would take 5 and 0 from these.
    wallet.carried.set(50);
    wallet.main_vault.set(3);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(wallet.balances()[1], ((50, 0), vec![(0, 3, 0)]));
    let sent = wallet.sent.borrow();
    assert_ne!(sent[0].id, sent[1].id);
}

#[tokio::test]
async fn a_busy_inventory_is_left_for_later() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    wallet.busy.set(true);
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert_eq!(wallet.reads.get(), 0);
    wallet.busy.set(false);
    assert!(round(&session, &mut ledger, &wallet).await);
}

#[tokio::test]
async fn a_refusal_is_never_retried() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Refused]);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(wallet.sent.borrow().len(), 1);
    assert!(session.handle.inbox.owes_zen());
    assert!(session.handle.inbox.zen_abandoned());
}

#[tokio::test(start_paused = true)]
async fn a_death_waits_for_the_operation_already_writing_the_inventory() {
    let (session, mut ledger) = dead_with_item(Some(item(14)));
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    let operation = (&wallet).hold().await;
    let waiting = tokio::time::timeout(Duration::from_millis(1), round(&session, &mut ledger, &wallet)).await;
    assert!(waiting.is_err());
    assert_eq!((wallet.sent.borrow().len(), wallet.dropped.borrow().len()), (0, 0));
    wallet.carried.set(500);
    drop(operation);
    assert!(round(&session, &mut ledger, &wallet).await);
    // Priced over what the other operation left.
    assert_eq!(wallet.balances(), [((500, 450), vec![(0, 500, 495)])]);
    assert_eq!(*wallet.dropped.borrow(), [item(14)]);
}

#[tokio::test(start_paused = true)]
async fn a_charge_that_waited_through_the_end_of_the_stay_is_left_to_the_exit() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    let operation = (&wallet).hold().await;
    let mut charging = std::pin::pin!(round(&session, &mut ledger, &wallet));
    assert!(
        tokio::time::timeout(Duration::from_millis(1), &mut charging)
            .await
            .is_err()
    );
    wallet.withdrawn.set(true);
    drop(operation);
    assert!(!charging.await);
    assert_eq!((wallet.reads.get(), wallet.ids.get()), (0, 0));
    assert!(wallet.sent.borrow().is_empty());
}

#[test]
fn a_session_that_may_not_write_keeps_an_unrecorded_charge() {
    let applied = InventoryOutcome::Applied { created: Vec::new() };
    assert_eq!(recorded_reply(InventoryRecovery::NotCommitted), PenaltyReply::Unknown);
    assert_eq!(
        recorded_reply(InventoryRecovery::Resolved(applied)),
        PenaltyReply::Committed
    );
    assert_eq!(recorded_reply(InventoryRecovery::IdConflict), PenaltyReply::Refused);
}

#[test]
fn item_retries_stop_with_the_grace_period_and_before_the_receipt_can_be_gone() {
    let timeout = Duration::from_secs(5);
    let grace = Duration::from_secs(30);
    let floor = Duration::from_secs(86_400);
    assert_eq!(retry_window_of(grace, floor, timeout), grace);
    assert_eq!(
        retry_window_of(Duration::MAX, floor, timeout),
        Duration::from_secs(86_395)
    );
    assert_eq!(
        retry_window_of(grace, Duration::from_secs(12), timeout),
        Duration::from_secs(7)
    );
}

const EXIT: (Duration, Duration) = (Duration::from_secs(5), Duration::from_secs(10));

#[tokio::test(start_paused = true)]
async fn leaving_retries_once_even_when_the_pause_outlasts_its_patience() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Stale, PenaltyReply::Committed]);
    assert!(settle_within(&session, &mut ledger, &mut &wallet, EXIT).await);
    assert_eq!(wallet.sent.borrow().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn leaving_can_finish_when_only_the_item_is_waiting_for_the_floor() {
    let (session, mut ledger) = dead_with_item(Some(item(14)));
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    wallet.floor_busy.set(true);

    assert!(settle_within(&session, &mut ledger, &mut &wallet, EXIT).await);
    assert_eq!(wallet.sent.borrow().len(), 1);
    assert!(wallet.dropped.borrow().is_empty());
}

#[tokio::test(start_paused = true)]
async fn leaving_gives_up_after_its_patience() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Unknown, PenaltyReply::Unknown]);
    assert!(!settle_within(&session, &mut ledger, &mut &wallet, EXIT).await);
    assert_eq!(wallet.sent.borrow().len(), 2);
}

#[tokio::test]
async fn an_ended_grace_period_does_not_stop_the_resend_of_a_charge() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Unknown, PenaltyReply::Committed]);
    wallet.grace.set(Some(Duration::ZERO));
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert!(round(&session, &mut ledger, &wallet).await);
    let sent = wallet.sent.borrow();
    assert_eq!((sent.len(), &sent[0]), (2, &sent[1]));
}

#[tokio::test]
async fn an_earlier_write_is_settled_before_the_charge_and_never_its_own() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Unknown, PenaltyReply::Committed]);
    wallet.earlier.set(Some(7));
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert!(round(&session, &mut ledger, &wallet).await);
    let own = wallet.sent.borrow()[0].id;
    assert_eq!(*wallet.kept.borrow(), [None, Some(own)]);
}

#[tokio::test]
async fn nothing_is_resent_after_the_retry_window() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Unknown]);
    wallet.window.set(Duration::ZERO);
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!((wallet.sent.borrow().len(), wallet.recoveries.get()), (1, 1));
}

#[tokio::test]
async fn a_replan_does_not_restart_the_retry_window() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Stale]);
    wallet.window.set(Duration::ZERO);
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!((wallet.sent.borrow().len(), wallet.recoveries.get()), (1, 0));
}

#[tokio::test]
async fn a_charge_stays_open_until_the_balance_is_reloaded() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    wallet.reload_fails.set(true);
    assert!(!round(&session, &mut ledger, &wallet).await);
    wallet.reload_fails.set(false);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!((wallet.sent.borrow().len(), wallet.reloads.get()), (1, 1));
}

#[tokio::test]
async fn a_death_that_takes_nothing_sends_nothing() {
    let session = session_taking(0, 0);
    let mut ledger = Ledger::new();
    let wallet = Scripted::new(1000, &[]);
    session.handle.inbox.push(DeathFacts {
        save: Some(storage::DeathSave {
            position: storage::CharacterPosition {
                map_number: 0,
                x: 130,
                y: 116,
                facing_direction: 0,
            },
            condition: storage::CharacterCondition {
                experience: Some(17_912),
                health: 100.0,
                mana: 40.0,
            },
            level: 10,
            stat_points: None,
        }),
        ..death_record(1, DeathCause::Monster)
    });
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(wallet.reads.get(), 0);
}

#[tokio::test]
async fn the_item_is_dropped_once_after_the_inventory_frees_up() {
    let (session, mut ledger) = dead_with_item(Some(item(14)));
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    wallet.floor_busy.set(true);
    assert!(!round(&session, &mut ledger, &wallet).await);
    wallet.floor_busy.set(false);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(*wallet.dropped.borrow(), [item(14)]);
    assert_eq!(wallet.sent.borrow().len(), 1);
}

#[tokio::test]
async fn a_second_death_without_a_selection_leaves_only_the_first_item() {
    let (session, mut ledger) = dead_with_item(Some(item(14)));
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed, PenaltyReply::Committed]);
    wallet.floor_busy.set(true);
    assert!(!round(&session, &mut ledger, &wallet).await);

    die(&session, 2, DeathCause::Monster);
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert!(!session.handle.inbox.owes_zen());
    session.handle.inbox.revived();

    wallet.floor_busy.set(false);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(*wallet.dropped.borrow(), [item(14)]);
}

#[tokio::test(start_paused = true)]
async fn a_drop_busy_for_its_retry_window_gives_up() {
    let (session, mut ledger) = dead_with_item(Some(item(14)));
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    wallet.floor_busy.set(true);
    assert!(!round(&session, &mut ledger, &wallet).await);

    tokio::time::advance((&wallet).retry_window()).await;
    assert!(round(&session, &mut ledger, &wallet).await);

    wallet.floor_busy.set(false);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert!(wallet.dropped.borrow().is_empty());
}

#[tokio::test]
async fn two_deaths_are_two_charges_in_order() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed, PenaltyReply::Committed]);
    die(&session, 2, DeathCause::Monster);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(wallet.sent.borrow().len(), 2);
}

#[cfg(feature = "obfuscation")]
impl super::Presence {
    pub(in crate::presence) async fn active_played_for_test(&self) -> Arc<super::Played> {
        let accounts = self.0.accounts.live();
        let [account] = accounts.as_slice() else {
            panic!("expected one active account");
        };
        let owner = account.owner.lock().await;
        let Some(crate::presence::owners::OwnerState::Online(link)) = owner.as_ref().map(|owner| &owner.state) else {
            panic!("expected an online connection");
        };
        let playing = link.playing.lock().await;
        playing.as_ref().expect("a selected character").played().clone()
    }

    /// Leaves the playing character waiting to hear about a charge of which nothing is on record.
    pub(crate) async fn await_death_charge_for_test(&self, expected: u64, left: u64) {
        let played = self.active_played_for_test().await;
        // Recovery refuses any ID but a UUIDv7, so a made-up one would hold the inventory forever.
        let id = self.0.database.new_operation_id().await.unwrap();
        let penalty = storage::DeathPenalty {
            id,
            character: played.character.id,
            carried: storage::ZenLoss::new(expected, left).unwrap(),
            vaults: None,
            save: None,
        };
        let mut state = played.inventory.state.lock().unwrap();
        state.zen = expected;
        state.pending = Some(penalty.operation());
    }

    pub(crate) async fn active_death_for_test(&self) -> Arc<DeathSession> {
        self.active_played_for_test().await.death.clone().unwrap()
    }

    /// Leaves the checkpoint waiting for a committed charge whose balance was already reloaded.
    pub(crate) async fn leave_committed_death_receipt_for_test(&self, expected: u64, remaining: u64) {
        let played = self.active_played_for_test().await;
        let accounts = self.0.accounts.live();
        let [account] = accounts.as_slice() else {
            panic!("expected one active account");
        };
        let token = account.owner.lock().await.as_ref().unwrap().token;
        let character = played.character_now();
        let points = crate::live_character::stat_points_of(&character);
        let save = fall_with_points(&character, points).save.unwrap();
        let mut checkpoint = played.progress.checkpoint.lock().await;
        let penalty = storage::DeathPenalty {
            id: self.0.database.new_operation_id().await.unwrap(),
            character: character.id,
            carried: storage::ZenLoss::new(expected, remaining).unwrap(),
            vaults: None,
            save: Some(checkpoint.death_write(played.account, save)),
        };
        let owner = storage::InventoryParticipant {
            character: character.id,
            run: self.0.run,
            token,
        };
        assert_eq!(self.write_death(&penalty, owner).await, PenaltyReply::Committed);
        checkpoint.pending_death = Some(penalty);
        drop(checkpoint);
        self.set_live_zen_for_test(remaining).await;
    }
}

#[cfg(feature = "obfuscation")]
impl super::Presence {
    /// Records a fall and then confirms a newer point before the charge can run.
    pub(crate) async fn death_with_an_unanswered_checkpoint_for_test(&self) -> Result<(), Box<dyn std::error::Error>> {
        use storage::{AfterSave, CharacterSave, PositionSave, SaveResult, StatPoints};

        let played = self.active_played_for_test().await;
        let character = played.character_now();
        let points = crate::live_character::stat_points_of(&character);
        let accounts = self.0.accounts.live();
        let token = accounts
            .first()
            .ok_or("no account")?
            .owner
            .lock()
            .await
            .as_ref()
            .ok_or("no owner")?
            .token;
        let mut checkpoint = played.progress.checkpoint.lock().await;
        let session = played.death.as_ref().ok_or("no death session")?;
        session.handle.inbox.push(fall_with_points(&character, points));

        let latest = StatPoints {
            strength: 29,
            unspent_stat_points: 1,
            ..points
        };
        played.inventory.live.spend(latest);
        let mut save = CharacterSave {
            position: PositionSave {
                character: character.id,
                expected: checkpoint.version,
                position: checkpoint.position(),
            },
            condition: None,
            stat_points: Some(latest),
        };
        let SaveResult::Saved(version) = self
            .0
            .database
            .save_character(self.0.run, token, save, AfterSave::KeepPlaying)
            .await?
        else {
            return Err("the newer point was not stored".into());
        };
        checkpoint.confirm(version, save);
        save.position.expected = version;
        save.stat_points = None;
        checkpoint.uncertain = Some(save);
        Ok(())
    }

    /// Rotates the token as a takeover does, leaves under the old one and then under the new one.
    pub(crate) async fn leave_across_token_rotation_for_test(
        &self,
        doubtful_trip: bool,
    ) -> Result<[bool; 2], Box<dyn std::error::Error>> {
        let accounts = self.0.accounts.live();
        let account = accounts.first().ok_or("no live account")?;
        let old = account.owner.lock().await.as_ref().ok_or("no owner")?.token;
        let played = self.active_played_for_test().await;
        if doubtful_trip {
            self.doubt_a_trip_for_test(&played, 10_000).await;
        }
        let new = self.rotate_token_for_test(account.id).await?;
        played.death.as_ref().ok_or("no death session")?.die_for_test();
        let first = self
            .save_position(&played, old, storage::AfterSave::ReturnToSelection)
            .await?;
        self.0.database.play_character(new, Some(played.character.id)).await?;
        let second = self
            .save_position(&played, new, storage::AfterSave::ReturnToSelection)
            .await?;
        Ok([first, second])
    }

    pub(in crate::presence) async fn rotate_token_for_test(
        &self,
        account: storage::AccountId,
    ) -> Result<storage::SessionToken, Box<dyn std::error::Error>> {
        let (world, run, vip) = (self.0.world_id, self.0.run, self.0.required_vip.as_deref());
        let database = &self.0.database;
        let opening = database.open_session_for_vip_run(account, world, run, vip).await?;
        let storage::Opening::AlreadyOpen { observation, .. } = opening else {
            return Err("the session was not open".into());
        };
        let takeover = database.take_over_for_vip_run(account, (world, run, vip), &observation, || false);
        let storage::Takeover::Replaced(token) = takeover.await? else {
            return Err("the session was not replaced".into());
        };
        Ok(token)
    }
}

#[cfg(feature = "obfuscation")]
fn fall_with_points(character: &storage::StoredCharacter, points: storage::StatPoints) -> DeathFacts {
    DeathFacts {
        save: Some(storage::DeathSave {
            position: storage::CharacterPosition {
                map_number: 0,
                x: 130,
                y: 116,
                facing_direction: 0,
            },
            condition: storage::CharacterCondition {
                experience: Some(character.experience),
                health: character.current_health,
                mana: character.current_mana,
            },
            level: points.level,
            stat_points: Some(points),
        }),
        ..death_record(1, DeathCause::Monster)
    }
}

#[cfg(feature = "obfuscation")]
impl DeathSession {
    pub(crate) fn die_for_test(&self) {
        die(self, 1, DeathCause::Monster);
    }

    /// Keeps the charge of every death from starting while it lives.
    pub(crate) async fn hold_charges_for_test(&self) -> impl Drop + '_ {
        self.ledger.lock().await
    }

    pub(crate) async fn retry_charge_sent_ago_for_test(&self, age: Duration) {
        self.wait_until_sent_for_test().await;
        {
            let mut ledger = self.ledger.lock().await;
            let charge = ledger.front_mut().expect("the unconfirmed charge");
            assert!(!charge.closed);
            charge.first_sent = Some(tokio::time::Instant::now() - age);
        }
        self.character_returned();
        tokio::time::timeout(Duration::from_secs(10), async {
            while self.ledger.lock().await.front().is_some_and(|charge| !charge.closed) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the retried charge must settle");
    }

    pub(crate) async fn wait_until_charging_for_test(&self) {
        tokio::time::timeout(Duration::from_secs(10), async {
            while self.ledger.try_lock().is_ok() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the death was never taken up");
    }

    pub(crate) async fn wait_until_sent_for_test(&self) {
        tokio::time::timeout(Duration::from_secs(10), async {
            while self
                .ledger
                .lock()
                .await
                .front()
                .is_none_or(|charge| charge.first_sent.is_none())
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the death charge was never sent");
    }
}

#[test]
fn closed_admissions_stop_new_charges_but_not_the_one_an_exit_owes() {
    assert!(may_charge(Charging::Leaving, false));
    assert!(may_charge(Charging::WhilePlaying, true));
    assert!(!may_charge(Charging::WhilePlaying, false));
}

#[tokio::test]
async fn a_forfeit_names_every_owed_death_once_and_sends_nothing() {
    let (session, mut ledger) = dead();
    die(&session, 2, DeathCause::Player(game::PlayerId::default()));
    die(&session, 3, DeathCause::Monster);
    let wallet = Scripted::new(1000, &[]);
    let owed = forfeit(&session, &mut ledger, &&wallet).await;
    let unsent = |serial| Forfeited {
        serial,
        zen: ZenState::Unsent,
    };
    assert_eq!(owed, [unsent(1), unsent(3)]);
    assert!(forfeit(&session, &mut ledger, &&wallet).await.is_empty());
    assert!(wallet.sent.borrow().is_empty());
}

#[tokio::test]
async fn a_forfeit_asks_what_happened_to_a_sent_command_without_resending_it() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Unknown]);
    assert!(!round(&session, &mut ledger, &wallet).await);
    let owed = forfeit(&session, &mut ledger, &&wallet).await;
    let zen = ZenState::Sent { applied: Some(false) };
    assert_eq!(owed, [Forfeited { serial: 1, zen }]);
    assert_eq!((wallet.sent.borrow().len(), wallet.recoveries.get()), (1, 1));
}

#[tokio::test]
async fn a_forfeit_tells_apart_a_charged_death_with_only_its_item_left() {
    let (session, mut ledger) = dead_with_item(Some(item(12)));
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    wallet.floor_busy.set(true);
    assert!(!round(&session, &mut ledger, &wallet).await);
    let owed = forfeit(&session, &mut ledger, &&wallet).await;
    assert_eq!(
        owed,
        [Forfeited {
            serial: 1,
            zen: ZenState::Closed
        }]
    );
    assert!(wallet.dropped.borrow().is_empty());
}

const NO_ROOM: DeathDrop = DeathDrop::Retry("no room");

#[cfg(feature = "obfuscation")]
impl DeathSession {
    pub(crate) async fn item_waiting_for_floor_for_test(&self, item: ItemId) -> bool {
        self.ledger.lock().await.iter().any(|charge| {
            matches!(&charge.item, super::ItemStage::Chosen(owed) if owed.id == item && owed.started.is_some())
        })
    }
}

#[tokio::test]
async fn a_failed_drop_retries_the_same_item_without_charging_again() {
    let (session, mut ledger) = dead_with_item(Some(item(14)));
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    wallet.floor.borrow_mut().push_back(NO_ROOM);
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(*wallet.dropped.borrow(), [item(14), item(14)]);
    assert_eq!(wallet.sent.borrow().len(), 1);
}

#[tokio::test]
async fn an_expired_drop_window_does_not_start_a_transfer() {
    let (session, mut ledger) = dead_with_item(Some(item(14)));
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    wallet.window.set(Duration::ZERO);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert!(wallet.dropped.borrow().is_empty());
}

#[tokio::test]
async fn a_deferred_item_choice_does_not_delay_the_zen() {
    let session = session();
    session.handle.inbox.defer_item_choice(1, Reputation::Commoner);
    die(&session, 1, DeathCause::Monster);
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    wallet.choice_waits.set(true);
    let mut ledger = Ledger::new();

    assert!(!round(&session, &mut ledger, &wallet).await);
    assert_eq!(wallet.sent.borrow().len(), 1);
    assert!(!session.handle.inbox.owes_zen());
    assert!(session.handle.inbox.item_choice_is_pending(1));

    wallet.choice_waits.set(false);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(*wallet.dropped.borrow(), [item(12)]);
    assert_eq!(wallet.sent.borrow().len(), 1);
}

#[tokio::test]
async fn a_drop_still_owed_does_not_delay_the_zen_of_the_next_death() {
    let (session, mut ledger) = dead_with_item(Some(item(14)));
    die_with_item(&session, 2, DeathCause::Monster, Some(item(15)));
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed, PenaltyReply::Committed]);
    wallet.floor.borrow_mut().push_back(NO_ROOM);
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert_eq!(wallet.sent.borrow().len(), 2);
    assert_eq!(*wallet.dropped.borrow(), [item(14)]);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(*wallet.dropped.borrow(), [item(14), item(14), item(15)]);
    assert_eq!(wallet.sent.borrow().len(), 2);
}

/// A session whose simulation could read the balance at any time, and what a respawn reads from it.
fn fallen(cause: DeathCause) -> (DeathSession, Ledger) {
    fallen_with_item(cause, None)
}

fn fallen_with_item(cause: DeathCause, item: Option<ItemId>) -> (DeathSession, Ledger) {
    let template = session();
    let handle = DeathHandle::new(Arc::clone(&template.handle.rules), Arc::new(|| Some(1000)), 0);
    let session = DeathSession::new(handle, Arc::clone(&template.zen_rule));
    die_with_item(&session, 1, cause, item);
    (session, Ledger::new())
}

fn respawn_balance(session: &DeathSession) -> Option<u32> {
    (session.handle.carried_zen)()
}

#[tokio::test]
async fn nobody_returns_until_the_zen_of_the_death_is_known() {
    let (session, mut ledger) = fallen(DeathCause::Monster);
    let wallet = Scripted::new(1000, &[PenaltyReply::Unknown, PenaltyReply::Committed]);
    assert_eq!(respawn_balance(&session), None);
    wallet.busy.set(true);
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert_eq!(respawn_balance(&session), None);
    wallet.busy.set(false);
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert_eq!(respawn_balance(&session), None);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(respawn_balance(&session), Some(1000));
}

#[tokio::test]
async fn a_committed_charge_holds_the_return_until_the_balance_is_reloaded() {
    let (session, mut ledger) = fallen(DeathCause::Monster);
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    wallet.reload_fails.set(true);
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert_eq!(respawn_balance(&session), None);
    wallet.reload_fails.set(false);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(respawn_balance(&session), Some(1000));
}

#[tokio::test]
async fn an_item_still_owed_does_not_hold_the_return() {
    let (session, mut ledger) = fallen_with_item(DeathCause::Monster, Some(item(3)));
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    wallet.floor_busy.set(true);
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert_eq!(respawn_balance(&session), Some(1000));
}

#[tokio::test]
async fn a_death_by_a_player_holds_nothing() {
    let (session, _) = fallen(DeathCause::Player(game::PlayerId::default()));
    assert_eq!(respawn_balance(&session), Some(1000));
}

#[tokio::test]
async fn settling_an_older_death_does_not_release_a_newer_one() {
    let (session, _) = fallen(DeathCause::Monster);
    die(&session, 2, DeathCause::Monster);
    session.handle.inbox.zen_settled(1);
    assert_eq!(respawn_balance(&session), None);
    session.handle.inbox.zen_settled(2);
    assert_eq!(respawn_balance(&session), Some(1000));
}

#[tokio::test]
async fn a_drop_in_doubt_is_not_over_until_it_is_confirmed_and_is_not_sent_again() {
    let (session, mut ledger) = dead_with_item(Some(item(14)));
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    let (answer, doubt) = oneshot::channel();
    wallet.floor.borrow_mut().push_back(DeathDrop::InDoubt(doubt));
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert!(!round(&session, &mut ledger, &wallet).await);
    answer.send(DeathDrop::Left).unwrap();
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(*wallet.dropped.borrow(), [item(14)]);
    assert_eq!(wallet.sent.borrow().len(), 1);
}

#[tokio::test]
async fn a_doubt_that_ends_with_nothing_moved_retries_the_same_item() {
    let (session, mut ledger) = dead_with_item(Some(item(14)));
    let wallet = Scripted::new(1000, &[PenaltyReply::Committed]);
    let (answer, doubt) = oneshot::channel();
    wallet.floor.borrow_mut().push_back(DeathDrop::InDoubt(doubt));
    assert!(!round(&session, &mut ledger, &wallet).await);
    answer.send(NO_ROOM).unwrap();
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(*wallet.dropped.borrow(), [item(14), item(14)]);
}

#[test]
fn only_an_uncharged_death_keeps_the_exit_from_confirming_the_character() {
    let owed = |zen| [Forfeited { serial: 1, zen }];
    assert!(zen_unpaid(&owed(ZenState::Unsent)));
    assert!(zen_unpaid(&owed(ZenState::Sent { applied: None })));
    assert!(zen_unpaid(&owed(ZenState::Sent { applied: Some(false) })));
    assert!(!zen_unpaid(&owed(ZenState::Sent { applied: Some(true) })));
    assert!(!zen_unpaid(&owed(ZenState::Closed)));
}

/// A fallen character whose only charge ran past its window, with `receipt` as the last word on it.
async fn expired(receipt: Option<bool>) -> (DeathSession, Ledger, Scripted) {
    let (session, mut ledger) = fallen(DeathCause::Monster);
    let wallet = Scripted::new(1000, &[PenaltyReply::Unknown]);
    wallet.window.set(Duration::ZERO);
    wallet.receipt.set(Some(receipt));
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert!(round(&session, &mut ledger, &wallet).await);
    (session, ledger, wallet)
}

#[tokio::test]
async fn a_charge_given_up_unpaid_never_lets_the_fallen_return() {
    for receipt in [Some(false), None] {
        let (session, mut ledger, wallet) = expired(receipt).await;
        assert_eq!(respawn_balance(&session), None);
        assert!(round(&session, &mut ledger, &wallet).await);
        assert_eq!((wallet.sent.borrow().len(), wallet.recoveries.get()), (1, 1));
    }
}

#[tokio::test]
async fn an_expired_charge_on_record_as_paid_lets_the_fallen_return() {
    let (session, mut ledger, wallet) = expired(Some(true)).await;
    assert_eq!(respawn_balance(&session), Some(1000));
    let owed = forfeit(&session, &mut ledger, &&wallet).await;
    assert!(!left_unpaid(&session, &owed));
}

#[tokio::test]
async fn a_charge_given_up_unpaid_stays_unpaid_while_its_item_is_owed() {
    let (session, mut ledger) = dead_with_item(Some(item(12)));
    let wallet = Scripted::new(1000, &[PenaltyReply::Unknown]);
    wallet.window.set(Duration::ZERO);
    wallet.grace.set(Some(Duration::from_secs(60)));
    wallet.floor_busy.set(true);
    assert!(!round(&session, &mut ledger, &wallet).await);
    assert!(!round(&session, &mut ledger, &wallet).await);
    let owed = forfeit(&session, &mut ledger, &&wallet).await;
    assert!(left_unpaid(&session, &owed));
}

async fn cancel_during_receipt(work: impl Future, wallet: &Scripted) {
    let before = wallet.recoveries.get();
    let mut work = std::pin::pin!(work);
    std::future::poll_fn(|context| {
        assert!(work.as_mut().poll(context).is_pending());
        assert_eq!(
            wallet.recoveries.get(),
            before + 1,
            "the receipt read must be in flight"
        );
        std::task::Poll::Ready(())
    })
    .await;
}

#[tokio::test]
async fn a_forfeited_debt_stays_unpaid_after_its_entry_is_gone() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[]);
    let owed = forfeit(&session, &mut ledger, &&wallet).await;
    assert!(left_unpaid(&session, &owed));
    let again = forfeit(&session, &mut ledger, &&wallet).await;
    assert!(left_unpaid(&session, &again));
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_forfeit_does_not_lose_the_debt() {
    let (session, mut ledger) = dead();
    let wallet = Scripted::new(1000, &[PenaltyReply::Unknown]);
    assert!(!round(&session, &mut ledger, &wallet).await);
    wallet.receipt_hangs.set(true);
    cancel_during_receipt(forfeit(&session, &mut ledger, &&wallet), &wallet).await;
    wallet.receipt_hangs.set(false);
    let owed = forfeit(&session, &mut ledger, &&wallet).await;
    assert_eq!((wallet.recoveries.get(), wallet.sent.borrow().len()), (2, 1));
    assert!(zen_unpaid(&owed));
    assert!(left_unpaid(&session, &owed));
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_give_up_still_holds_the_fallen() {
    let (session, mut ledger) = fallen(DeathCause::Monster);
    let wallet = Scripted::new(1000, &[PenaltyReply::Unknown]);
    wallet.window.set(Duration::ZERO);
    assert!(!round(&session, &mut ledger, &wallet).await);
    wallet.receipt_hangs.set(true);
    cancel_during_receipt(round(&session, &mut ledger, &wallet), &wallet).await;
    assert_eq!(respawn_balance(&session), None);
    wallet.receipt_hangs.set(false);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!((wallet.recoveries.get(), wallet.sent.borrow().len()), (2, 1));
    assert_eq!(respawn_balance(&session), None);
}

#[tokio::test]
async fn a_pvp_death_transfers_its_item_without_pricing_or_charging_zen() {
    let session = session();
    die_with_item(
        &session,
        1,
        DeathCause::Player(game::PlayerId::default()),
        Some(item(14)),
    );
    let wallet = Scripted::new(1000, &[]);
    let mut ledger = Ledger::new();

    assert!(round(&session, &mut ledger, &wallet).await);
    assert!(round(&session, &mut ledger, &wallet).await);
    assert_eq!(*wallet.dropped.borrow(), [item(14)]);
    assert!(wallet.sent.borrow().is_empty());
    assert!(!session.handle.inbox.owes_zen());
}
