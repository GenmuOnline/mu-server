use std::collections::{BTreeMap, VecDeque};
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use game::{Arrival, Cell, Direction, EnterError, Fact, GroundIdentity, MapNumber, Path, PlayerId, World};
use protocol::{Packet, TextEncoding};
use runtime::Outbox;
use storage::{VaultPosition, VaultSummary};
use tokio::sync::{Mutex, mpsc, oneshot, watch};

use crate::dice::SystemDice;
pub use crate::presence::{TradeLink, TradeReservation};
use crate::session::PlayerSlot;

mod aid;
mod area;
mod arming;
mod attack;
mod cast;
mod combat;
mod consume;
mod death;
mod delivery;
mod experience;
mod ground;
mod loot;
mod monster_strikes;
mod monsters;
mod movement;
mod party;
pub(crate) mod reload;
mod relocation;
mod reputation;
mod self_defense;
pub(crate) mod shop;
mod snapshot;
mod staff_roles;
pub(crate) mod stats;
mod summons;
mod teleport;
mod trade;
mod trade_offers;
mod versus;
pub(crate) mod wear;
pub use crate::combat::PlayerCombat;
pub use crate::death::{DeathCause, DeathHandle};
use area::QueuedArea;
pub use area::{AreaOrder, AreaRequest};
pub use arming::{Arming, LooseRequest};
pub(crate) use attack::AttackRules;
use attack::{Actor, Attacks, Swing};
pub use attack::{AttackRequest, PaidProjectile};
pub use cast::CastRequest;
use cast::{QueuedCast, mana_left};
pub use combat::{EquipmentChange, Reentry};
pub use consume::{ConsumeRequest, Readiness};
pub use death::DamageOutcome;
use delivery::Deliveries;
pub(crate) use experience::{Experience, ExperienceStats};
use game::party::{Parties, PartyRules};
use game::recovery::Vitals;
use game::skills::SkillCatalog;
pub use ground::{
    GroundCommand, GroundDropCompletion, GroundDropLease, GroundPickupLease, LootDrop, LootGoods, PickupGoods,
    PublishedGroundItem,
};
pub(crate) use loot::MonsterLoot;
use movement::{Movement, MovementSlots};
pub use party::PartyAction;
pub use relocation::{ConnectionIdentity, OnlineTarget, RelocationOutcome, RelocationRequest};
pub use shop::ShopCommand;
use shop::{ActiveShop, ShopSnapshot};
pub use snapshot::SaveSnapshot;
pub(crate) use staff_roles::StaffChange;
pub use teleport::{Jump, TeleportSkill};
pub use trade::{TradeBalanceCandidate, TradeCommand, TradeItemCandidate, TradeItemSnapshot, TradePeers};

/// Commits the player's presence before publishing their initial packets.
pub type Introduction<T> = Box<dyn FnOnce(T, &Outbox) -> bool + Send>;

// A queued request must not keep the session locked if the simulation stalls.
pub(crate) fn pending_introduction<T>(
    introduce: impl FnOnce(T, &Outbox) -> bool + Send + 'static,
) -> (impl Drop, Introduction<T>) {
    let request = Arc::new(std::sync::Mutex::new(Some(introduce)));
    let pending = Arc::downgrade(&request);
    let publish = move |value, outbox: &Outbox| {
        let Some(request) = pending.upgrade() else {
            return false;
        };
        let Some(introduce) = request.try_lock().ok().and_then(|mut action| action.take()) else {
            return false;
        };
        introduce(value, outbox)
    };
    (request, Box::new(publish))
}

#[derive(Clone, Copy)]
pub enum VisibilityOutcome {
    Applied,
    AppliedWithoutAnswer,
    Unavailable,
    TradeSettling,
}

type VisibilityCallback = Box<dyn FnOnce(VisibilityOutcome) + Send>;

// The waiter and the world can each take the action, which also owns its database guard.
pub struct WorldChange<T>(std::sync::Weak<std::sync::Mutex<Option<T>>>);

struct WaitingChange<T>(Arc<std::sync::Mutex<Option<T>>>);

impl<T> WorldChange<T> {
    fn prepare(action: T) -> (WaitingChange<T>, Self) {
        let pending = Arc::new(std::sync::Mutex::new(Some(action)));
        let queued = Self(Arc::downgrade(&pending));
        (WaitingChange(pending), queued)
    }

    fn claim(self, deadline: Instant) -> Option<T> {
        let pending = self.0.upgrade()?;
        let mut action = pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if Instant::now() >= deadline {
            return None;
        }
        action.take()
    }
}

impl<T> WaitingChange<T> {
    fn cancel(&self) -> Option<T> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
    }

    async fn wait<R>(self, deadline: tokio::time::Instant, mut result: oneshot::Receiver<R>) -> Result<R, Option<T>> {
        match tokio::time::timeout_at(deadline, &mut result).await {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(_)) => Err(self.cancel()),
            Err(_) => match self.cancel() {
                Some(action) => Err(Some(action)),
                None => result.await.map_err(|_| None),
            },
        }
    }
}

impl<T> Drop for WaitingChange<T> {
    fn drop(&mut self) {
        drop(self.cancel());
    }
}

pub struct VisibilityAnswer {
    outcome: VisibilityOutcome,
    complete: Option<VisibilityCallback>,
}

impl VisibilityAnswer {
    fn answered(mut self) -> VisibilityOutcome {
        if let Some(complete) = self.complete.take() {
            complete(self.outcome);
        }
        self.outcome
    }
}

impl Drop for VisibilityAnswer {
    fn drop(&mut self) {
        if let Some(complete) = self.complete.take() {
            let outcome = match self.outcome {
                VisibilityOutcome::Applied => VisibilityOutcome::AppliedWithoutAnswer,
                outcome => outcome,
            };
            complete(outcome);
        }
    }
}

/// Commands accepted by the simulation on its dedicated thread.
pub enum ToWorld {
    ReputationConfirmed {
        player: PlayerId,
        rank: game::Reputation,
    },
    Enter {
        arrival: Arrival,
        /// The index assigned by the greeting, unique among active connections.
        player_index: u16,
        outbox: Outbox,
        entered: oneshot::Sender<Result<PlayerId, EnterError>>,
    },
    Join {
        arrival: Arrival,
        slot: PlayerSlot,
        outbox: Outbox,
        equipment: [u8; 17],
        combat: PlayerCombat,
        trade_link: TradeLink,
        /// Absent when the world has no death rules.
        death: Option<DeathHandle>,
        game_master: bool,
        reputation: Option<game::Reputation>,
        /// Worn from the confirmed entry on, even when the session never hears of it.
        gear: Box<wear::GearTracking>,
        introduce: Introduction<PlayerId>,
        entered: oneshot::Sender<Result<PlayerId, EnterError>>,
    },
    StaffRoles(staff_roles::StaffRequest),
    SetHidden {
        actor: ConnectionIdentity,
        hidden: bool,
        deadline: Instant,
        reply: oneshot::Sender<VisibilityAnswer>,
        complete: WorldChange<VisibilityCallback>,
    },
    ValidateArrival {
        map: MapNumber,
        cell: Cell,
        checked: oneshot::Sender<Result<(), EnterError>>,
    },
    Detach {
        player: PlayerId,
        safe: oneshot::Sender<bool>,
    },
    Reattach {
        player: PlayerId,
        player_index: u16,
        outbox: Outbox,
        session: Option<ReturningSession>,
        introduce: Introduction<Reentry>,
        attached: oneshot::Sender<PlayerPosition>,
    },
    Walk {
        player: PlayerId,
        path: Path,
    },
    WalkFrom {
        player: PlayerId,
        player_index: u16,
        path: Path,
    },
    TurnFrom {
        player: PlayerId,
        player_index: u16,
        facing: Direction,
    },
    /// A teleport, ordered with the movement of the same player.
    Teleport {
        player: PlayerId,
        player_index: u16,
        jump: Jump,
    },
    /// A basic attack, ordered with the movement of the same player.
    Attack(AttackRequest),
    /// A skill on one monster, ordered like a basic attack.
    Cast(CastRequest),
    /// An area skill or one of its lists, ordered like a basic attack.
    Area(AreaRequest),
    /// A skill on one monster sent with a ranged weapon in hand.
    ArmedCast {
        request: CastRequest,
        arming: Arming,
    },
    /// The ammunition of a held skill is spent.
    Loose(LooseRequest),
    EquipmentChanged {
        player: PlayerId,
        change: EquipmentChange,
    },
    /// Items spent by their owner, and what comes of it.
    Consume(ConsumeRequest),
    AddStatPoint(stats::StatRequest),
    /// The values the attacks of a player are resolved with.
    #[cfg(test)]
    CombatValues {
        player: PlayerId,
        reply: oneshot::Sender<Option<game::CombatAttributes>>,
    },
    Ground(GroundCommand),
    Trade(TradeCommand),
    Party {
        player: PlayerId,
        index: u16,
        outbox: Outbox,
        action: PartyAction,
    },
    Npc(NpcRequest),
    Shop(ShopCommand),
    /// A revision that replaces the one in force at the start of the next turn.
    Publish(Box<reload::Publication>),
    TalkToNpc {
        player: PlayerId,
        player_index: u16,
        npc_index: u16,
        reply: oneshot::Sender<NpcTalkResult>,
    },
    PublishVault {
        actor: ConnectionIdentity,
        publication: VaultPublication,
        reply: oneshot::Sender<VaultPublishResult>,
    },
    VaultControl {
        player: PlayerId,
        player_index: u16,
        control: VaultControl,
        reply: oneshot::Sender<bool>,
    },
    VaultAction {
        player: PlayerId,
        world: WorldHandle,
        player_index: u16,
        require_unlocked: bool,
        reply: oneshot::Sender<Result<VaultWindowLease, VaultActionRefusal>>,
    },
    /// The stored carried balance changed outside a request of the client.
    ZenChanged {
        player: PlayerId,
        zen: u32,
    },
    /// An item left the inventory without a request of the client.
    ItemLost {
        player: PlayerId,
        slot: u8,
    },
    DeathDropUnconfirmed {
        player: PlayerId,
    },
    ChooseDeathItem {
        player: PlayerId,
        serial: u64,
        reply: oneshot::Sender<Option<Option<storage::ItemId>>>,
    },
    Damage {
        player: PlayerId,
        amount: u32,
        cause: DeathCause,
        outcome: oneshot::Sender<DamageOutcome>,
    },
    Position {
        player: PlayerId,
        reply: oneshot::Sender<PlayerPosition>,
    },
    StopForExit {
        player: PlayerId,
        reply: oneshot::Sender<PlayerPosition>,
    },
    Snapshot {
        player: PlayerId,
        exiting: bool,
        reply: oneshot::Sender<SaveSnapshot>,
    },
    Relocation(RelocationRequest),
    Leave {
        player: PlayerId,
    },
    FinishExit {
        player: PlayerId,
        response: Packet,
        ended: oneshot::Sender<bool>,
    },
    /// Starts a turn using elapsed time since the world's clock started.
    Time(Duration),
    #[cfg(test)]
    Pause {
        reached: oneshot::Sender<()>,
        resume: std::sync::mpsc::Receiver<()>,
    },
    Stop,
}

impl ToWorld {
    fn name(&self) -> &'static str {
        match self {
            Self::Enter { .. } => "enter",
            Self::ReputationConfirmed { .. } => "reputation confirmed",
            Self::Join { .. } => "join",
            Self::ValidateArrival { .. } => "validate arrival",
            Self::SetHidden { .. } => "set hidden",
            #[cfg(test)]
            Self::Pause { .. } => "test pause",
            Self::StaffRoles(_) => "refresh staff roles",
            Self::Detach { .. } => "detach",
            Self::Reattach { .. } => "reattach",
            Self::Walk { .. } | Self::WalkFrom { .. } => "walk",
            Self::TurnFrom { .. } => "standing turn",
            Self::Teleport { .. } => "teleport",
            Self::Attack(_) => "attack",
            Self::Cast(_) | Self::ArmedCast { .. } => "skill",
            Self::Area(_) => "area skill",
            Self::Loose(_) => "shot skill",
            Self::EquipmentChanged { .. } => "equipment change",
            Self::Consume(_) => "item use",
            Self::AddStatPoint(_) => "stat point",
            #[cfg(test)]
            Self::CombatValues { .. } => "combat values",
            Self::Ground(_) => "ground interaction",
            Self::Trade(_) => "trade",
            Self::Party { .. } => "party",
            Self::Npc(_) => "npc interaction",
            Self::Shop(_) => "shop transaction",
            Self::Publish(_) => "rule publication",
            Self::TalkToNpc { .. } => "talk to npc",
            Self::PublishVault { .. } | Self::VaultControl { .. } => "vault interaction",
            Self::VaultAction { .. } => "vault operation",
            Self::Damage { .. } => "damage",
            Self::ZenChanged { .. } => "zen change",
            Self::ItemLost { .. } => "item loss",
            Self::DeathDropUnconfirmed { .. } => "death drop unconfirmed",
            Self::ChooseDeathItem { .. } => "death item choice",
            Self::Position { .. } => "position",
            Self::StopForExit { .. } => "stop for exit",
            Self::Snapshot { .. } => "save snapshot",
            Self::Relocation(_) => "relocation",
            Self::Leave { .. } => "leave",
            Self::FinishExit { .. } => "finish exit",
            Self::Time(_) => "turn",
            Self::Stop => "stop",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerPosition {
    pub map: MapNumber,
    pub cell: Cell,
    pub facing: Direction,
}

impl PlayerPosition {
    pub(crate) fn stored(self) -> storage::CharacterPosition {
        storage::CharacterPosition {
            map_number: self.map.0,
            x: self.cell.x,
            y: self.cell.y,
            facing_direction: crate::profile::direction_byte(self.facing),
        }
    }
}

#[derive(Clone, Copy)]
pub struct WorldLimits {
    pub pending_messages_per_player: NonZeroUsize,
    pub messages_per_player_per_turn: NonZeroUsize,
    pub text_encoding: TextEncoding,
    pub trade_invite_duration: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the world thread has stopped")]
pub struct WorldGone;

#[derive(Clone)]
pub struct WorldHandle {
    inbox: mpsc::UnboundedSender<ToWorld>,
    movements: Weak<MovementSlots>,
    stopping: Arc<AtomicBool>,
    turns: Arc<AtomicU64>,
    /// Advances whenever a ground key may come to name something else for somebody.
    ground_revision: Arc<AtomicU64>,
    completed: watch::Receiver<(Instant, Option<Duration>)>,
    experience: watch::Receiver<ExperienceStats>,
    last_message: watch::Receiver<&'static str>,
    names: watch::Receiver<Vec<String>>,
    count: watch::Receiver<u32>,
    #[cfg(test)]
    test_hooks: Arc<WorldTestHooks>,
}

#[cfg(test)]
#[derive(Default)]
struct WorldTestHooks {
    claimed_visibility_gate: std::sync::Mutex<Option<VisibilityGate>>,
    relocation_send_gate: std::sync::Mutex<Option<VisibilityGate>>,
    visibility_gate: std::sync::Mutex<Option<VisibilityGate>>,
    relocation_gate: std::sync::Mutex<Option<relocation::RelocationGate>>,
    #[cfg(feature = "obfuscation")]
    enqueued_returns: AtomicU64,
}

#[cfg(test)]
struct VisibilityGate {
    reached: oneshot::Sender<()>,
    resume: std::sync::mpsc::Receiver<()>,
}

impl WorldHandle {
    #[cfg(all(test, feature = "obfuscation"))]
    pub(crate) fn pause_next_visibility(&self) -> (oneshot::Receiver<()>, std::sync::mpsc::Sender<()>) {
        Self::pause_world_at(&self.test_hooks.visibility_gate)
    }

    #[cfg(all(test, feature = "obfuscation"))]
    pub(crate) fn pause_next_claimed_visibility(&self) -> (oneshot::Receiver<()>, std::sync::mpsc::Sender<()>) {
        Self::pause_world_at(&self.test_hooks.claimed_visibility_gate)
    }

    #[cfg(all(test, feature = "obfuscation"))]
    pub(crate) fn pause_next_relocation_send(&self) -> (oneshot::Receiver<()>, std::sync::mpsc::Sender<()>) {
        Self::pause_world_at(&self.test_hooks.relocation_send_gate)
    }

    #[cfg(all(test, feature = "obfuscation"))]
    fn pause_world_at(
        gate: &std::sync::Mutex<Option<VisibilityGate>>,
    ) -> (oneshot::Receiver<()>, std::sync::mpsc::Sender<()>) {
        let (reached, waiting) = oneshot::channel();
        let (resume, released) = std::sync::mpsc::channel();
        let previous = gate
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .replace(VisibilityGate {
                reached,
                resume: released,
            });
        assert!(previous.is_none());
        (waiting, resume)
    }

    #[cfg(all(test, feature = "obfuscation"))]
    pub(crate) fn without_receiver_for_test(&self) -> Self {
        let (inbox, _) = mpsc::unbounded_channel();
        Self { inbox, ..self.clone() }
    }

    pub fn send(&self, message: ToWorld) -> Result<(), WorldGone> {
        if self.stopping.load(Ordering::Acquire) {
            return Err(WorldGone);
        }
        if let ToWorld::Walk { player, .. }
        | ToWorld::WalkFrom { player, .. }
        | ToWorld::TurnFrom { player, .. }
        | ToWorld::Teleport { player, .. }
        | ToWorld::Attack(AttackRequest { player, .. })
        | ToWorld::Cast(CastRequest { player, .. })
        | ToWorld::ArmedCast {
            request: CastRequest { player, .. },
            ..
        }
        | ToWorld::Area(AreaRequest { player, .. })
        | ToWorld::Loose(LooseRequest { player, .. }) = message
        {
            return self
                .movements
                .upgrade()
                .ok_or(WorldGone)?
                .send(&self.inbox, player, message);
        }
        let stop = matches!(message, ToWorld::Stop);
        self.inbox.send(message).map_err(|_| WorldGone)?;
        if stop {
            // Wake an idle receiver before letting a busy one drop its inbox.
            self.stopping.store(true, Ordering::Release);
        }
        Ok(())
    }

    pub(crate) async fn validate_arrival(
        &self,
        map: MapNumber,
        cell: Cell,
    ) -> Result<Result<(), EnterError>, WorldGone> {
        let (checked, result) = oneshot::channel();
        self.send(ToWorld::ValidateArrival { map, cell, checked })?;
        result.await.map_err(|_| WorldGone)
    }

    pub(crate) async fn talk_to_npc(&self, player: PlayerId, player_index: u16, npc_index: u16) -> NpcTalkResult {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::TalkToNpc {
                player,
                player_index,
                npc_index,
                reply,
            })
            .is_err()
        {
            return NpcTalkResult::Rejected;
        }
        result.await.unwrap_or(NpcTalkResult::Rejected)
    }

    pub(crate) async fn reserve_vault_selection(&self, player: PlayerId, player_index: u16) -> bool {
        self.vault_control(player, player_index, VaultControl::ReserveSelection)
            .await
    }

    pub(crate) async fn finish_vault_selection(&self, player: PlayerId, player_index: u16) {
        let _ = self
            .vault_control(player, player_index, VaultControl::FinishSelection)
            .await;
    }

    pub(crate) async fn set_hidden(
        &self,
        actor: ConnectionIdentity,
        hidden: bool,
        deadline: tokio::time::Instant,
        callback: impl FnOnce(VisibilityOutcome) + Send + 'static,
    ) -> VisibilityOutcome {
        let callback: VisibilityCallback = Box::new(callback);
        let (waiting, complete) = WorldChange::prepare(callback);
        let (reply, result) = oneshot::channel();
        let _ = self.send(ToWorld::SetHidden {
            actor,
            hidden,
            deadline: deadline.into_std(),
            reply,
            complete,
        });
        match waiting.wait(deadline, result).await {
            Ok(answer) => answer.answered(),
            Err(callback) => {
                if let Some(callback) = callback {
                    callback(VisibilityOutcome::Unavailable);
                }
                VisibilityOutcome::Unavailable
            }
        }
    }

    pub(crate) async fn publish_vault(
        &self,
        actor: ConnectionIdentity,
        publication: VaultPublication,
    ) -> VaultPublishResult {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::PublishVault {
                actor,
                publication,
                reply,
            })
            .is_err()
        {
            return VaultPublishResult::Unavailable;
        }
        result.await.unwrap_or(VaultPublishResult::Unavailable)
    }

    pub(crate) async fn reserve_vault_action(
        &self,
        player: PlayerId,
        player_index: u16,
        require_unlocked: bool,
    ) -> Result<VaultWindowLease, VaultActionRefusal> {
        let (reply, result) = oneshot::channel();
        self.send(ToWorld::VaultAction {
            player,
            world: self.clone(),
            player_index,
            require_unlocked,
            reply,
        })
        .map_err(|_| VaultActionRefusal::Unavailable)?;
        result.await.map_err(|_| VaultActionRefusal::Unavailable)?
    }

    pub(crate) async fn set_vault_state(&self, lease: &VaultWindowLease, unlocked: bool, has_pin: bool) -> bool {
        self.vault_control(
            lease.player,
            lease.player_index,
            VaultControl::SetState {
                position: lease.position,
                valid: Arc::clone(&lease.valid),
                unlocked,
                has_pin,
            },
        )
        .await
    }

    pub(crate) async fn cancel_vault_open(
        &self,
        player: PlayerId,
        player_index: u16,
        npc_index: u16,
        opening: Arc<()>,
    ) {
        let _ = self
            .vault_control(player, player_index, VaultControl::CancelOpen { npc_index, opening })
            .await;
    }

    async fn vault_control(&self, player: PlayerId, player_index: u16, control: VaultControl) -> bool {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::VaultControl {
                player,
                player_index,
                control,
                reply,
            })
            .is_err()
        {
            return false;
        }
        result.await.unwrap_or(false)
    }

    /// Reads the last cell reached without interrupting movement.
    pub async fn position(&self, player: PlayerId) -> Option<PlayerPosition> {
        let (reply, position) = oneshot::channel();
        self.send(ToWorld::Position { player, reply }).ok()?;
        position.await.ok()
    }

    /// Freezes movement for the final save, retaining the player and any exit response channel.
    pub async fn stop_for_exit(&self, player: PlayerId) -> Option<PlayerPosition> {
        let (reply, position) = oneshot::channel();
        self.send(ToWorld::StopForExit { player, reply }).ok()?;
        position.await.ok()
    }

    pub(crate) async fn finish_exit(&self, player: PlayerId, response: Packet) -> bool {
        let (ended, end) = oneshot::channel();
        if self
            .send(ToWorld::FinishExit {
                player,
                response,
                ended,
            })
            .is_err()
        {
            return false;
        }
        end.await.unwrap_or(false)
    }

    /// Retains the player and returns whether they are standing in a safe zone.
    pub async fn detach(&self, player: PlayerId) -> Option<bool> {
        let (safe, detached) = oneshot::channel();
        self.send(ToWorld::Detach { player, safe }).ok()?;
        detached.await.ok()
    }

    /// The introduction must publish the whole entry before accepting the returning connection.
    pub async fn reattach(
        &self,
        player: PlayerId,
        player_index: u16,
        outbox: Outbox,
        introduce: impl FnOnce(Reentry, &Outbox) -> bool + Send + 'static,
    ) -> Option<PlayerPosition> {
        self.reattach_inner(player, (player_index, outbox), None, introduce)
            .await
    }

    pub(crate) async fn reattach_for_trade(
        &self,
        player: PlayerId,
        connection: (u16, Outbox),
        session: ReturningSession,
        introduce: impl FnOnce(Reentry, &Outbox) -> bool + Send + 'static,
    ) -> Option<PlayerPosition> {
        self.reattach_inner(player, connection, Some(session), introduce).await
    }

    async fn reattach_inner(
        &self,
        player: PlayerId,
        (player_index, outbox): (u16, Outbox),
        session: Option<ReturningSession>,
        introduce: impl FnOnce(Reentry, &Outbox) -> bool + Send + 'static,
    ) -> Option<PlayerPosition> {
        let (_request, introduce) = pending_introduction(introduce);
        let (attached, position) = oneshot::channel();
        self.send(ToWorld::Reattach {
            player,
            player_index,
            outbox,
            session,
            introduce,
            attached,
        })
        .ok()?;
        #[cfg(all(test, feature = "obfuscation"))]
        self.test_hooks.enqueued_returns.fetch_add(1, Ordering::Release);
        position.await.ok()
    }

    #[cfg(all(test, feature = "obfuscation"))]
    pub(crate) fn enqueued_returns(&self) -> u64 {
        self.test_hooks.enqueued_returns.load(Ordering::Acquire)
    }

    /// The number of completed turns.
    pub fn turns(&self) -> u64 {
        self.turns.load(Ordering::Acquire)
    }

    pub(crate) fn last_turn(&self) -> Instant {
        self.completed.borrow().0
    }

    pub(crate) fn last_turn_duration(&self) -> Option<Duration> {
        self.completed.borrow().1
    }

    pub(crate) fn experience(&self) -> ExperienceStats {
        *self.experience.borrow()
    }

    pub(crate) fn last_message(&self) -> &'static str {
        *self.last_message.borrow()
    }

    /// Names of active characters in alphabetical order.
    pub fn players(&self) -> Vec<String> {
        self.names.borrow().clone()
    }

    pub fn subscribe_player_count(&self) -> watch::Receiver<u32> {
        let mut count = self.count.clone();
        count.mark_unchanged();
        count
    }
}

/// A world without attack rules, which resolves no basic attack.
pub fn spawn_world(world: World, limits: WorldLimits) -> std::io::Result<(WorldHandle, JoinHandle<()>)> {
    spawn_world_with(world, limits, SystemDice::from_system()?, Features::default())
}

/// What a world may have besides its maps and players.
#[derive(Default)]
pub(crate) struct Features {
    pub(crate) shops: BTreeMap<String, Arc<ShopSnapshot>>,
    pub(crate) attacks: Option<AttackRules>,
    pub(crate) experience: Option<Experience>,
    /// Absent when the game profile declares no `[loot.monsters]`.
    pub(crate) monster_loot: Option<MonsterLoot>,
    /// Absent when the game profile declares no `[party]`.
    pub(crate) party: Option<PartyRules>,
    pub(crate) self_defense: Option<game::SelfDefenseRules>,
    pub(crate) reputation_recovery: Option<game::ReputationRecovery>,
}

pub(crate) fn spawn_world_with(
    world: World,
    limits: WorldLimits,
    dice: SystemDice,
    features: Features,
) -> std::io::Result<(WorldHandle, JoinHandle<()>)> {
    let (handle, simulation, receiver) = simulation(world, limits, dice, features);
    #[cfg(test)]
    let dispatcher = tracing::dispatcher::get_default(Clone::clone);
    let thread = thread::Builder::new().name("mu-simulation".to_owned()).spawn(move || {
        #[cfg(test)]
        let _subscriber = tracing::dispatcher::set_default(&dispatcher);
        simulation.run(receiver);
    })?;
    Ok((handle, thread))
}

fn simulation(
    world: World,
    limits: WorldLimits,
    mut dice: SystemDice,
    features: Features,
) -> (WorldHandle, Simulation, mpsc::UnboundedReceiver<ToWorld>) {
    let ((inbox, receiver), (handling, last_message)) = (mpsc::unbounded_channel(), watch::channel("startup"));
    let ((active_names, names), (active_count, count)) = (watch::channel(Vec::new()), watch::channel(0));
    let (movements, (completion, completed)) = (Arc::default(), watch::channel((Instant::now(), None)));
    let (experience_stats, experience) = watch::channel(ExperienceStats::default());
    let handle = WorldHandle {
        last_message,
        completed,
        experience,
        inbox,
        movements: Arc::downgrade(&movements),
        stopping: Arc::default(),
        turns: Arc::default(),
        ground_revision: Arc::default(),
        names,
        count,
        #[cfg(test)]
        test_hooks: Arc::default(),
    };
    let simulation = Simulation {
        #[cfg(test)]
        test_hooks: Arc::clone(&handle.test_hooks),
        handling,
        completion,
        world,
        respawn_dice: dice.fork(),
        dice,
        limits,
        shops: features.shops,
        movements,
        attacks: Attacks::new(features.attacks),
        experience: features.experience,
        monster_loot: features.monster_loot,
        experience_stats,
        exiting: Vec::new(),
        publication: None,
        clients: BTreeMap::new(),
        ground_items: BTreeMap::new(),
        ground_instances: BTreeMap::new(),
        loot: BTreeMap::new(),
        ground_revision: Arc::clone(&handle.ground_revision),
        ground_holds: BTreeMap::new(),
        trades: game::trade::TradeBook::new(),
        trade_reservations: BTreeMap::new(),
        trade_invitations: BTreeMap::new(),
        parties: features.party.map(Parties::new),
        self_defense: features.self_defense.map(game::SelfDefense::new),
        reputation_recovery: features.reputation_recovery,
        party_epoch: Instant::now(),
        next_ground_hold: 0,
        next_death: 0,
        pending: BTreeMap::new(),
        gear: BTreeMap::new(),
        wear_schedule: wear::Schedule::default(),
        now: Duration::ZERO,
        stopping: Arc::clone(&handle.stopping),
        turns: Arc::clone(&handle.turns),
        active_names,
        active_count,
    };
    (handle, simulation, receiver)
}

enum VisibleIndex {
    Unmanaged(u16),
    Reserved(PlayerSlot),
}

impl VisibleIndex {
    fn number(&self) -> u16 {
        match self {
            Self::Unmanaged(index) => *index,
            Self::Reserved(slot) => slot.index(),
        }
    }

    fn retains_player(&self) -> bool {
        matches!(self, Self::Reserved(_))
    }
}

struct Client {
    name: String,
    index: VisibleIndex,
    attachment: Attachment,
    equipment: [u8; 17],
    combat: Option<PlayerCombat>,
    concealed_aid: BTreeMap<game::skills::SkillKey, (PlayerId, Outbox)>,
    death: Option<DeathHandle>,
    fallen: Option<death::Fallen>,
    reputation_clock: reputation::RecoveryClock,
}

enum Attachment {
    Online(Connection),
    Detached,
    Leaving(Option<Connection>),
}

impl Client {
    fn combat_mut(&mut self) -> Option<&mut PlayerCombat> {
        self.combat.as_mut()
    }

    fn connection(&self) -> Option<&Connection> {
        match &self.attachment {
            Attachment::Online(connection) => Some(connection),
            Attachment::Detached => None,
            Attachment::Leaving(connection) => connection.as_ref(),
        }
    }

    fn attach(&mut self, connection: Connection, now: Duration) {
        self.attachment = Attachment::Online(connection);
        self.reputation_clock = reputation::RecoveryClock::running_from(now);
    }

    fn take_connection(&mut self) -> Option<Connection> {
        self.reputation_clock = reputation::RecoveryClock::default();
        match std::mem::replace(&mut self.attachment, Attachment::Detached) {
            Attachment::Online(connection) => Some(connection),
            Attachment::Detached => None,
            Attachment::Leaving(connection) => {
                self.attachment = Attachment::Leaving(None);
                connection
            }
        }
    }
}

/// What a returning connection brings with it, read before the simulation hears of it.
pub struct ReturningSession {
    pub(crate) trade_link: TradeLink,
    pub(crate) game_master: bool,
    pub(crate) identity: (i16, storage::AccountId),
}

struct JoiningOutput {
    index: VisibleIndex,
    outbox: Outbox,
    equipment: [u8; 17],
    combat: Option<PlayerCombat>,
    trade_link: Option<TradeLink>,
    death: Option<DeathHandle>,
    game_master: bool,
    reputation: Option<game::Reputation>,
    gear: Option<Box<wear::GearTracking>>,
}

impl JoiningOutput {
    fn new(index: VisibleIndex, outbox: Outbox, equipment: [u8; 17]) -> Self {
        Self {
            index,
            outbox,
            equipment,
            combat: None,
            trade_link: None,
            death: None,
            game_master: false,
            reputation: None,
            gear: None,
        }
    }
}

pub struct NpcRequest {
    pub player: PlayerId,
    pub player_index: u16,
    pub command: NpcCommand,
}

pub enum NpcCommand {
    CloseShop,
    CloseVault,
}

#[derive(Debug)]
pub enum NpcTalkResult {
    ShopOpened,
    VaultReserved(VaultOpeningReservation),
    ReputationDenied(game::ReputationService),
    Rejected,
}

#[derive(Debug)]
pub struct VaultOpeningReservation {
    pub(crate) npc_index: u16,
    pub(crate) token: Arc<()>,
}

pub enum VaultPublishResult {
    Opened,
    ReputationDenied,
    Unavailable,
}

pub enum VaultControl {
    ReserveSelection,
    FinishSelection,
    SetState {
        position: VaultPosition,
        valid: Arc<AtomicBool>,
        unlocked: bool,
        has_pin: bool,
    },
    CancelOpen {
        npc_index: u16,
        opening: Arc<()>,
    },
}

enum NpcInteraction {
    Shop(ActiveShop),
    VaultOpening { npc: u16, token: Arc<()> },
    VaultOpen(ActiveVault),
}

struct ActiveVault {
    npc: u16,
    position: VaultPosition,
    unlocked: bool,
    has_pin: bool,
    valid: Arc<AtomicBool>,
}

impl Drop for ActiveVault {
    fn drop(&mut self) {
        self.valid.store(false, Ordering::Release);
    }
}

pub struct VaultWindowLease {
    movement: u64,
    player: PlayerId,
    player_index: u16,
    world: WorldHandle,
    valid: Arc<AtomicBool>,
    pub(crate) position: VaultPosition,
    pub(crate) unlocked: bool,
    pub(crate) has_pin: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultActionRefusal {
    /// The vault interaction is missing or cannot be reserved.
    Unavailable,
    /// The withdrawal requires unlocking the vault first.
    Locked,
}

pub struct VaultPublication {
    pub(crate) npc_index: u16,
    pub(crate) opening: Arc<()>,
    pub(crate) packets: Vec<Packet>,
    pub(crate) summary: VaultSummary,
}

impl VaultWindowLease {
    pub(crate) fn is_current(&self) -> bool {
        self.valid.load(Ordering::Acquire)
    }

    pub(crate) fn guard(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.valid)
    }
}

impl Drop for VaultWindowLease {
    fn drop(&mut self) {
        let _ = self.world.release_ground_movement(self.player, self.movement);
    }
}

impl NpcInteraction {
    fn is_vault_opening(&self, npc: u16, token: &Arc<()>) -> bool {
        matches!(self, Self::VaultOpening { npc: active, token: current } if *active == npc && Arc::ptr_eq(current, token))
    }

    fn key(&self) -> u16 {
        match self {
            Self::Shop(shop) => shop.npc,
            Self::VaultOpening { npc, .. } => *npc,
            Self::VaultOpen(vault) => vault.npc,
        }
    }

    fn shop(&self) -> Option<&ActiveShop> {
        match self {
            Self::Shop(shop) => Some(shop),
            Self::VaultOpening { .. } | Self::VaultOpen(_) => None,
        }
    }
}

struct Connection {
    index: u16,
    outbox: Outbox,
    relocation: Arc<Mutex<()>>,
    /// Ground revision of the last move to another map, zero without one.
    changed_map_at: u64,
    /// When that move happened, against the arrival of what waits to be cast.
    left_map: Option<Instant>,
    /// When its character became what others can name: on going online, standing up or changing map.
    renewed: Instant,
    interaction: Option<NpcInteraction>,
    vault_selecting: bool,
    trade_link: Option<TradeLink>,
}

impl Connection {
    fn new(index: u16, outbox: Outbox) -> Self {
        Self {
            index,
            outbox,
            relocation: Arc::default(),
            changed_map_at: 0,
            left_map: None,
            renewed: Instant::now(),
            interaction: None,
            vault_selecting: false,
            trade_link: None,
        }
    }

    fn publish_vault(&mut self, npc: u16, opening: &Arc<()>, summary: VaultSummary, packets: Vec<Packet>) -> bool {
        if self.vault_selecting
            || !self
                .interaction
                .as_ref()
                .is_some_and(|active| active.is_vault_opening(npc, opening))
            || self.outbox.push_all(packets).is_err()
        {
            return false;
        }
        self.interaction = Some(NpcInteraction::VaultOpen(ActiveVault {
            npc,
            position: summary.position,
            unlocked: !summary.has_pin,
            has_pin: summary.has_pin,
            valid: Arc::new(AtomicBool::new(true)),
        }));
        true
    }

    fn set_vault_state(
        &mut self,
        position: VaultPosition,
        valid: &Arc<AtomicBool>,
        unlocked: bool,
        has_pin: bool,
    ) -> bool {
        let Some(NpcInteraction::VaultOpen(vault)) = &mut self.interaction else {
            return false;
        };
        if vault.position != position || !Arc::ptr_eq(&vault.valid, valid) {
            return false;
        }
        vault.unlocked = unlocked;
        vault.has_pin = has_pin;
        true
    }
}

/// What the movements of one turn leave for after them.
#[derive(Default)]
struct Moved {
    closed_interactions: Vec<PlayerId>,
    deaths: Vec<experience::ConfirmedDeath>,
    expired: Vec<Fact>,
    paid: Vec<(PlayerId, Vitals)>,
    jumps: Vec<(PlayerId, Jump)>,
}

struct Simulation {
    #[cfg(test)]
    test_hooks: Arc<WorldTestHooks>,
    completion: watch::Sender<(Instant, Option<Duration>)>,
    handling: watch::Sender<&'static str>,
    world: World,
    dice: SystemDice,
    /// Choosing a save destination must not consume a combat or loot roll.
    respawn_dice: SystemDice,
    limits: WorldLimits,
    shops: BTreeMap<String, Arc<ShopSnapshot>>,
    movements: Arc<MovementSlots>,
    publication: Option<reload::Publication>,
    attacks: Attacks,
    experience: Option<Experience>,
    monster_loot: Option<MonsterLoot>,
    experience_stats: watch::Sender<ExperienceStats>,
    /// Exits whose final state waits for experience already owed to the leaver.
    exiting: Vec<(PlayerId, oneshot::Sender<snapshot::SaveSnapshot>)>,
    clients: BTreeMap<PlayerId, Client>,
    ground_items: BTreeMap<GroundIdentity, [u8; 7]>,
    ground_instances: BTreeMap<GroundIdentity, ground::GroundInstance>,
    loot: BTreeMap<GroundIdentity, ground::FloorLoot>,
    ground_revision: Arc<AtomicU64>,
    ground_holds: BTreeMap<PlayerId, u64>,
    trades: game::trade::TradeBook<PlayerId, u128, TradeItemSnapshot>,
    trade_reservations: BTreeMap<PlayerId, TradeReservation>,
    trade_invitations: BTreeMap<PlayerId, trade::PublishedInvitation>,
    parties: Option<Parties>,
    self_defense: Option<game::SelfDefense>,
    reputation_recovery: Option<game::ReputationRecovery>,
    /// Where the time of the parties starts, read from the clock as each request is handled.
    party_epoch: Instant,
    next_ground_hold: u64,
    next_death: u64,
    pending: BTreeMap<PlayerId, VecDeque<Movement>>,
    gear: BTreeMap<PlayerId, wear::GearTracking>,
    wear_schedule: wear::Schedule,
    now: Duration,
    stopping: Arc<AtomicBool>,
    turns: Arc<AtomicU64>,
    active_names: watch::Sender<Vec<String>>,
    active_count: watch::Sender<u32>,
}

fn collect_npc_losses(facts: &[Fact], lost: &mut Vec<(PlayerId, Vec<u16>)>) {
    for fact in facts {
        if let Fact::NpcRangeLost { to, keys } | Fact::NpcsDisappeared { to, keys } = fact {
            lost.push((*to, keys.clone()));
        }
    }
}

/// Queues what a movement told, with what it cost before or after it.
fn tell(
    deliveries: &mut Deliveries<'_>,
    world: &World,
    facts: Vec<Fact>,
    (player, paid, cost_first): (PlayerId, Option<Vitals>, bool),
) {
    let cost = paid.map(mana_left);
    let (before, after) = if cost_first { (cost, None) } else { (None, cost) };
    before.into_iter().for_each(|packet| deliveries.push(player, packet));
    deliveries.queue(world, facts, None);
    after.into_iter().for_each(|packet| deliveries.push(player, packet));
}

/// What a share of a turn leaves: a jump to make, and the movements that wait for the next one.
fn keep_rest(
    pending: &mut BTreeMap<PlayerId, VecDeque<Movement>>,
    jumps: &mut Vec<(PlayerId, Jump)>,
    (player, mut movements): (PlayerId, VecDeque<Movement>),
    jumped: bool,
) {
    if jumped && let Some(Movement::Teleport(jump)) = movements.pop_front() {
        jumps.push((player, jump));
    }
    if !movements.is_empty() {
        pending.insert(player, movements);
    }
}

fn reply_if_present<T>(reply: oneshot::Sender<T>, value: Option<T>) {
    if let Some(value) = value {
        let _ = reply.send(value);
    }
}

impl Simulation {
    fn run(mut self, mut receiver: mpsc::UnboundedReceiver<ToWorld>) {
        while let Some(message) = receiver.blocking_recv() {
            if self.stopping.load(Ordering::Acquire) || matches!(message, ToWorld::Stop) {
                break;
            }
            self.handling.send_replace(message.name());
            self.handle(message);
        }
        self.clients.clear();
        self.publish_presence();
    }

    fn show_equipment(&mut self, player: PlayerId, equipment: [u8; 17], changes: Vec<[u8; 7]>) {
        use protocol::profiles::custom_1_02_09::game::EquipmentShown;
        let Some(client) = self.clients.get_mut(&player) else {
            return;
        };
        client.equipment = equipment;
        let key = client.index.number();
        let packets = changes
            .into_iter()
            .map(|item| {
                EquipmentShown {
                    key,
                    item: item.to_vec(),
                }
                .write()
            })
            .collect::<Result<Vec<_>, _>>();
        let packets = match packets {
            Ok(packets) => packets,
            Err(error) => {
                tracing::warn!(%error, "cannot send equipment changes");
                return;
            }
        };
        for neighbor in self.world.player_observers(player) {
            if let Some(connection) = self.clients.get(&neighbor).and_then(Client::connection) {
                let _ = connection.outbox.push_all(packets.clone());
            }
        }
    }

    fn enter_unmanaged(
        &mut self,
        arrival: Arrival,
        player_index: u16,
        outbox: Outbox,
        entered: oneshot::Sender<Result<PlayerId, EnterError>>,
    ) {
        let output = JoiningOutput::new(
            VisibleIndex::Unmanaged(player_index),
            outbox,
            crate::profile::EMPTY_APPEARANCE,
        );
        self.enter(arrival, output, entered, |_, _| true);
    }

    fn handle(&mut self, message: ToWorld) {
        match message {
            ToWorld::Enter {
                arrival,
                player_index,
                outbox,
                entered,
            } => self.enter_unmanaged(arrival, player_index, outbox, entered),
            ToWorld::Join {
                arrival,
                slot,
                outbox,
                equipment,
                combat,
                trade_link,
                death,
                game_master,
                reputation,
                gear,
                introduce,
                entered,
            } => {
                let mut output = JoiningOutput::new(VisibleIndex::Reserved(slot), outbox, equipment);
                output.combat = Some(combat).map(|mut combat| {
                    combat.start_clock(self.now);
                    combat
                });
                output.trade_link = Some(trade_link);
                output.death = death;
                output.game_master = game_master;
                output.reputation = reputation;
                output.gear = Some(gear);
                self.enter(arrival, output, entered, introduce);
            }
            ToWorld::Snapshot { player, exiting, reply } => self.answer_snapshot(player, exiting, reply),
            ToWorld::StaffRoles(request) => self.handle_staff_roles(request),
            ToWorld::SetHidden {
                actor,
                hidden,
                deadline,
                reply,
                complete,
            } => {
                self.finish_visibility((actor, hidden), deadline, reply, complete);
            }
            #[cfg(test)]
            ToWorld::CombatValues { player, reply } => {
                let combat = self.clients.get(&player).and_then(|client| client.combat.as_ref());
                let _ = reply.send(combat.map(|combat| *combat.attributes()));
            }
            #[cfg(test)]
            ToWorld::Pause { reached, resume } => {
                let _ = reached.send(());
                let _ = resume.recv_timeout(Duration::from_secs(10));
            }
            other => self.handle_remaining(other),
        }
    }

    fn handle_reattach(&mut self, message: ToWorld) {
        let ToWorld::Reattach {
            player,
            player_index,
            outbox,
            session,
            introduce,
            attached,
        } = message
        else {
            return;
        };
        let mut connection = Connection::new(player_index, outbox);
        let game_master = session.map(|session| {
            connection.trade_link = Some(session.trade_link);
            (session.game_master, session.identity)
        });
        let returned = self.reattach(player, connection, introduce, attached);
        // No tick runs before this, so no monster sees the player with the previous role.
        if let Some((game_master, (world, account))) = game_master.filter(|_| returned) {
            let revealed = self.world.is_hidden(player) && !game_master;
            let mut facts = Vec::new();
            self.world.restore_staff_role(player, game_master, &mut facts);
            self.send_facts(facts, None);
            if revealed {
                self.publish_party_visibility(player);
                self.audit_staff_reveal(player, world, account);
            }
        }
    }

    fn handle_remaining(&mut self, message: ToWorld) {
        match message {
            ToWorld::ReputationConfirmed { player, rank } => self.reputation_confirmed(player, rank),
            message @ (ToWorld::Enter { .. } | ToWorld::Join { .. } | ToWorld::Snapshot { .. }) => self.handle(message),
            ToWorld::ValidateArrival { map, cell, checked } => {
                reply_if_present(checked, Some(self.world.validate_arrival(map, cell)))
            }
            message @ (ToWorld::SetHidden { .. } | ToWorld::StaffRoles(_)) => self.handle(message),
            ToWorld::Detach { player, safe } => reply_if_present(safe, self.detach(player)),
            reattach @ ToWorld::Reattach { .. } => self.handle_reattach(reattach),
            message @ (ToWorld::Walk { .. }
            | ToWorld::WalkFrom { .. }
            | ToWorld::TurnFrom { .. }
            | ToWorld::Teleport { .. }) => self.handle_movement_message(message),
            ToWorld::Attack(request) => self.queue_attack(request),
            message @ (ToWorld::Cast(_) | ToWorld::ArmedCast { .. } | ToWorld::Area(_) | ToWorld::Loose(_)) => {
                self.handle_skill_message(message)
            }
            ToWorld::EquipmentChanged { player, change } => self.change_equipment(player, change),
            ToWorld::Consume(request) => self.handle_consume(request),
            ToWorld::AddStatPoint(request) => self.handle_stat_point(request),
            ToWorld::Ground(command) => self.handle_ground(command),
            ToWorld::Trade(command) => self.handle_trade(command),
            ToWorld::Party {
                player,
                index,
                outbox,
                action,
            } => self.handle_party((player, index, &outbox), action, Instant::now()),
            ToWorld::Npc(request) => self.npc_command(request.player, request.player_index, request.command),
            ToWorld::Shop(ShopCommand::Reserve {
                player,
                world,
                index,
                slot,
                reply,
            }) => self.reserve_shop((player, world), index, slot, reply),
            message @ (ToWorld::TalkToNpc { .. }
            | ToWorld::PublishVault { .. }
            | ToWorld::VaultControl { .. }
            | ToWorld::VaultAction { .. }) => self.handle_vault_message(message),
            message @ (ToWorld::ZenChanged { .. }
            | ToWorld::ItemLost { .. }
            | ToWorld::DeathDropUnconfirmed { .. }
            | ToWorld::Damage { .. }
            | ToWorld::ChooseDeathItem { .. }) => self.handle_death_message(message),
            ToWorld::Position { player, reply } => reply_if_present(reply, self.position(player)),
            ToWorld::StopForExit { player, reply } => reply_if_present(reply, self.stop_for_exit(player)),
            ToWorld::Relocation(request) => self.handle_relocation(request),
            ToWorld::Leave { player } => self.leave(player),
            ToWorld::FinishExit {
                player,
                response,
                ended,
            } => self.finish_exit(player, response, ended),
            ToWorld::Time(now) => self.turn(now),
            #[cfg(test)]
            message @ (ToWorld::CombatValues { .. } | ToWorld::Pause { .. }) => self.handle(message),
            ToWorld::Publish(publication) => self.publication = Some(*publication),
            ToWorld::Stop => {}
        }
    }

    #[cfg(test)]
    fn pause_at(gate: &std::sync::Mutex<Option<VisibilityGate>>) {
        if let Some(gate) = gate.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
            let _ = gate.reached.send(());
            let _ = gate.resume.recv_timeout(Duration::from_secs(10));
        }
    }

    fn finish_visibility(
        &mut self,
        (actor, hidden): (ConnectionIdentity, bool),
        deadline: Instant,
        reply: oneshot::Sender<VisibilityAnswer>,
        complete: WorldChange<VisibilityCallback>,
    ) {
        #[cfg(test)]
        Self::pause_at(&self.test_hooks.visibility_gate);
        if reply.is_closed() {
            return;
        }
        let Some(complete) = complete.claim(deadline) else {
            return;
        };
        #[cfg(test)]
        Self::pause_at(&self.test_hooks.claimed_visibility_gate);
        let outcome = self.set_hidden(actor, hidden);
        let _ = reply.send(VisibilityAnswer {
            outcome,
            complete: Some(complete),
        });
    }

    fn set_hidden(&mut self, actor: ConnectionIdentity, hidden: bool) -> VisibilityOutcome {
        if self.active_connection(actor).is_none() {
            return VisibilityOutcome::Unavailable;
        }
        if hidden {
            if self.trades.participants(actor.player).is_some() && !self.cancel_trade(actor.player) {
                return VisibilityOutcome::TradeSettling;
            }
            self.cancel_party_invitation(actor.player);
        }
        let changed = self.world.is_hidden(actor.player) != hidden;
        let mut facts = Vec::new();
        let present = self.world.set_hidden(actor.player, hidden, &mut facts);
        self.send_facts(facts, None);
        if present && changed {
            self.publish_party_visibility(actor.player);
        }
        if present {
            VisibilityOutcome::Applied
        } else {
            VisibilityOutcome::Unavailable
        }
    }

    fn handle_movement_message(&mut self, message: ToWorld) {
        let (player, movement, index) = match message {
            ToWorld::Walk { player, path } => (player, Movement::Walk(path), None),
            ToWorld::WalkFrom {
                player,
                player_index,
                path,
            } => (player, Movement::Walk(path), Some(player_index)),
            ToWorld::TurnFrom {
                player,
                player_index,
                facing,
            } => (player, Movement::Turn(facing), Some(player_index)),
            ToWorld::Teleport {
                player,
                player_index,
                jump,
            } => (player, Movement::Teleport(jump), Some(player_index)),
            _ => return,
        };
        self.queue_movement(player, movement, index);
    }

    fn handle_vault_message(&mut self, message: ToWorld) {
        // A lapsed invitation keeps nobody busy, even before the next turn.
        self.expire_party_invitations(Instant::now());
        match message {
            ToWorld::TalkToNpc {
                player,
                player_index,
                npc_index,
                reply,
            } => {
                if !reply.is_closed() {
                    reply_if_present(reply, Some(self.talk_to_npc(player, player_index, npc_index)));
                }
            }
            ToWorld::PublishVault {
                actor,
                publication,
                reply,
            } if !reply.is_closed() => {
                reply_if_present(reply, Some(self.publish_vault(actor, publication)));
            }
            ToWorld::VaultControl {
                player,
                player_index,
                control,
                reply,
            } => {
                let cleanup = matches!(control, VaultControl::FinishSelection | VaultControl::CancelOpen { .. });
                if cleanup || !reply.is_closed() {
                    reply_if_present(reply, Some(self.vault_control(player, player_index, control)));
                }
            }
            ToWorld::VaultAction {
                player,
                world,
                player_index,
                require_unlocked,
                reply,
            } if !reply.is_closed() => reply_if_present(
                reply,
                Some(self.reserve_vault_action((player, world), player_index, require_unlocked)),
            ),
            _ => {}
        }
    }

    fn clear_npc_interaction(&mut self, player: PlayerId) {
        if let Some(Client {
            attachment: Attachment::Online(connection),
            ..
        }) = self.clients.get_mut(&player)
        {
            connection.interaction = None;
            connection.vault_selecting = false;
        }
    }

    /// A trading, fallen or party-invited player opens nothing.
    fn occupied(&self, player: PlayerId) -> bool {
        self.trades.participants(player).is_some() || self.is_dead(player) || self.party_pending(player)
    }

    fn has_open_vault(&self, player: PlayerId) -> bool {
        matches!(
            self.clients.get(&player).and_then(Client::connection),
            Some(Connection {
                interaction: Some(NpcInteraction::VaultOpening { .. } | NpcInteraction::VaultOpen(_)),
                ..
            })
        )
    }

    fn talk_to_npc(&mut self, player: PlayerId, index: u16, key: u16) -> NpcTalkResult {
        if self.occupied(player) {
            return NpcTalkResult::Rejected;
        }
        let Some(position) = self.position(player) else {
            return NpcTalkResult::Rejected;
        };
        let visible = self.world.npc_sightings(player);
        let Some(npc) = self.world.npc(key) else {
            return NpcTalkResult::Rejected;
        };
        if !visible.contains(&key) || !npc.reachable(position.map, position.cell) {
            return NpcTalkResult::Rejected;
        }
        let Some(Client {
            attachment: Attachment::Online(connection),
            ..
        }) = self.clients.get_mut(&player)
        else {
            return NpcTalkResult::Rejected;
        };
        if connection.index != index
            || connection.outbox.is_closed()
            || connection.interaction.is_some()
            || connection.vault_selecting
        {
            return NpcTalkResult::Rejected;
        }
        let service = match &npc.kind {
            game::NpcKind::Shop(_) => game::ReputationService::Shop,
            game::NpcKind::Vault => game::ReputationService::Vault,
        };
        if self.world.reputation_blocks(player, service) {
            return NpcTalkResult::ReputationDenied(service);
        }
        match &npc.kind {
            game::NpcKind::Shop(shop) => {
                let Some(stock) = self.shops.get(shop) else {
                    return NpcTalkResult::Rejected;
                };
                Self::open_shop(connection, key, stock)
            }
            game::NpcKind::Vault => {
                let opening = Arc::new(());
                connection.interaction = Some(NpcInteraction::VaultOpening {
                    npc: key,
                    token: Arc::clone(&opening),
                });
                NpcTalkResult::VaultReserved(VaultOpeningReservation {
                    npc_index: key,
                    token: opening,
                })
            }
        }
    }

    fn open_shop(connection: &mut Connection, npc: u16, stock: &Arc<ShopSnapshot>) -> NpcTalkResult {
        use protocol::profiles::custom_1_02_09::game::{NpcWindow, ShopTax};
        let Ok(window) = (NpcWindow { window: 0 }).write() else {
            return NpcTalkResult::Rejected;
        };
        let Ok(tax) = (ShopTax { rate: 0 }).write() else {
            return NpcTalkResult::Rejected;
        };
        if connection
            .outbox
            .push_all(vec![tax, window, stock.packet.clone()])
            .is_err()
        {
            return NpcTalkResult::Rejected;
        }
        connection.interaction = Some(NpcInteraction::Shop(ActiveShop {
            npc,
            revision: Arc::clone(stock),
            valid: Arc::new(AtomicBool::new(true)),
        }));
        NpcTalkResult::ShopOpened
    }

    fn publish_vault(&mut self, actor: ConnectionIdentity, publication: VaultPublication) -> VaultPublishResult {
        let player = actor.player;
        let key = publication.npc_index;
        let reachable = self.position(player).is_some_and(|position| {
            self.world.npc_sightings(player).contains(&key)
                && self
                    .world
                    .npc(key)
                    .is_some_and(|npc| npc.kind == game::NpcKind::Vault && npc.reachable(position.map, position.cell))
        });
        if !reachable {
            return VaultPublishResult::Unavailable;
        }
        let denied = self.world.reputation_blocks(player, game::ReputationService::Vault);
        let Some(Client {
            attachment: Attachment::Online(connection),
            ..
        }) = self.clients.get_mut(&player)
        else {
            return VaultPublishResult::Unavailable;
        };
        if connection.index != actor.index
            || connection.outbox.is_closed()
            || !connection
                .interaction
                .as_ref()
                .is_some_and(|active| active.is_vault_opening(key, &publication.opening))
        {
            return VaultPublishResult::Unavailable;
        }
        if denied {
            connection.interaction = None;
            return VaultPublishResult::ReputationDenied;
        }
        if connection.publish_vault(key, &publication.opening, publication.summary, publication.packets) {
            VaultPublishResult::Opened
        } else {
            VaultPublishResult::Unavailable
        }
    }

    fn vault_control(&mut self, player: PlayerId, index: u16, control: VaultControl) -> bool {
        if matches!(&control, VaultControl::ReserveSelection) && self.occupied(player) {
            return false;
        }
        let Some(Client {
            attachment: Attachment::Online(connection),
            ..
        }) = self.clients.get_mut(&player)
        else {
            return false;
        };
        if connection.index != index || connection.outbox.is_closed() {
            return false;
        }
        match control {
            VaultControl::ReserveSelection => {
                if connection.interaction.is_some() || connection.vault_selecting {
                    return false;
                }
                connection.vault_selecting = true;
                true
            }
            VaultControl::FinishSelection => {
                let reserved = connection.vault_selecting;
                connection.vault_selecting = false;
                reserved
            }
            VaultControl::CancelOpen { npc_index, opening } => {
                if connection
                    .interaction
                    .as_ref()
                    .is_some_and(|active| active.is_vault_opening(npc_index, &opening))
                {
                    connection.interaction = None;
                    true
                } else {
                    false
                }
            }
            VaultControl::SetState {
                position,
                valid,
                unlocked,
                has_pin,
            } => connection.set_vault_state(position, &valid, unlocked, has_pin),
        }
    }

    fn reserve_vault_action(
        &mut self,
        actor: (PlayerId, WorldHandle),
        index: u16,
        require_unlocked: bool,
    ) -> Result<VaultWindowLease, VaultActionRefusal> {
        let (player, world) = actor;
        let Some(Client {
            attachment: Attachment::Online(connection),
            ..
        }) = self.clients.get(&player)
        else {
            return Err(VaultActionRefusal::Unavailable);
        };
        if connection.index != index || connection.outbox.is_closed() {
            return Err(VaultActionRefusal::Unavailable);
        }
        let Some(NpcInteraction::VaultOpen(vault)) = connection.interaction.as_ref() else {
            return Err(VaultActionRefusal::Unavailable);
        };
        if require_unlocked && !vault.unlocked {
            return Err(VaultActionRefusal::Locked);
        }
        let position = vault.position;
        let unlocked = vault.unlocked;
        let has_pin = vault.has_pin;
        let valid = Arc::clone(&vault.valid);
        let movement = self
            .hold_ground_player(player, index)
            .ok_or(VaultActionRefusal::Unavailable)?;
        Ok(VaultWindowLease {
            movement,
            player,
            player_index: index,
            world,
            valid,
            position,
            unlocked,
            has_pin,
        })
    }

    fn npc_command(&mut self, player: PlayerId, index: u16, command: NpcCommand) {
        if self.trades.participants(player).is_some() {
            return;
        }
        let Some(Client {
            attachment: Attachment::Online(connection),
            ..
        }) = self.clients.get_mut(&player)
        else {
            return;
        };
        if connection.index != index || connection.outbox.is_closed() {
            return;
        }
        match command {
            NpcCommand::CloseShop => {
                if matches!(connection.interaction, Some(NpcInteraction::Shop(_))) {
                    connection.interaction = None;
                }
            }
            NpcCommand::CloseVault => {
                if matches!(
                    connection.interaction,
                    Some(NpcInteraction::VaultOpening { .. } | NpcInteraction::VaultOpen(_))
                ) {
                    connection.interaction = None;
                }
                if let Ok(response) = Packet::short(0x82, &[]) {
                    let _ = connection.outbox.push_all(vec![response]);
                }
            }
        }
    }

    fn queue_movement(&mut self, player: PlayerId, movement: Movement, index: Option<u16>) {
        let reserved = self.ground_holds.contains_key(&player) || self.trades.participants(player).is_some();
        // What continues a paid skill starts nothing new, so no reservation stops it.
        if self.is_dead(player) || (reserved && !movement.is_paid()) {
            self.movements.release(player, 1);
            self.refuse_movement(player, &movement, index);
            return;
        }
        let Some(client) = self.clients.get(&player) else {
            return;
        };
        let Attachment::Online(connection) = &client.attachment else {
            return;
        };
        if index.is_some_and(|index| index != connection.index) {
            return;
        }
        if connection.outbox.is_closed() {
            self.disconnect(player);
            return;
        }
        self.pending.entry(player).or_default().push_back(movement);
    }

    /// What a busy or fallen player is told about a movement that gets no turn.
    fn refuse_movement(&mut self, player: PlayerId, movement: &Movement, index: Option<u16>) {
        let current = self.clients.get(&player).and_then(Client::connection);
        if current.is_none_or(|connection| index.is_some_and(|index| index != connection.index)) {
            return;
        }
        match movement {
            Movement::Walk(_) => {
                if let Some(position) = self.position(player) {
                    let at = position.cell;
                    self.send_facts(vec![Fact::WalkRefused { player, at }], None);
                }
            }
            Movement::Teleport(_) => self.refuse_teleport(player),
            Movement::Turn(_)
            | Movement::Attack(_)
            | Movement::Cast(_)
            | Movement::Area(_)
            | Movement::Loose { .. } => {}
        }
    }

    /// The target is bound on arrival, before the turns that may replace the monster.
    fn queue_attack(&mut self, mut request: AttackRequest) {
        let mut swing = Swing::admit(&self.world, &request);
        swing.hold = request.hold.take();
        if let Some(change) = request.emptied.take() {
            self.change_equipment(request.player, change);
        }
        self.queue_movement(request.player, Movement::Attack(swing), Some(request.player_index));
    }

    /// Like an attack, the target is bound on arrival.
    fn queue_cast(&mut self, request: CastRequest, arming: Arming) {
        let (player, index) = (request.player, request.player_index);
        if self.asked_on_a_left_map(player, index, request.received) {
            return;
        }
        let mut queued = QueuedCast::admit(&self.world, request).armed(arming);
        // A support meant caster and receiver as they were when asked, however late it is admitted.
        let received = queued.received;
        queued.receiver = queued
            .receiver
            .filter(|named| !self.renewed_since(player, received) && !self.renewed_since(named.player, received));
        self.queue_movement(player, Movement::Cast(queued), Some(index));
    }

    fn queue_area(&mut self, request: AreaRequest) {
        let (player, index) = (request.player, request.player_index);
        if self.asked_on_a_left_map(player, index, request.received) {
            return;
        }
        let queued = QueuedArea::admit(&self.world, request);
        self.queue_movement(player, Movement::Area(queued), Some(index));
    }

    fn renewed_since(&self, player: PlayerId, received: Instant) -> bool {
        let connection = self.clients.get(&player).and_then(Client::connection);
        connection.is_some_and(|connection| received < connection.renewed)
    }

    /// A skill received before the player changed map meant that map; its place in the queue is freed.
    fn asked_on_a_left_map(&self, player: PlayerId, index: u16, received: Instant) -> bool {
        let stale = self
            .clients
            .get(&player)
            .and_then(Client::connection)
            .is_some_and(|connection| {
                connection.index == index && connection.left_map.is_some_and(|left| received < left)
            });
        if stale {
            self.movements.release(player, 1);
        }
        stale
    }

    fn queue_loose(&mut self, request: LooseRequest) {
        let LooseRequest {
            player,
            player_index,
            emptied,
            projectile,
            announced,
        } = request;
        if let Some(change) = emptied {
            self.change_equipment(player, change);
        }
        self.queue_movement(player, Movement::Loose { announced, projectile }, Some(player_index));
    }

    fn handle_skill_message(&mut self, message: ToWorld) {
        match message {
            ToWorld::Cast(request) => self.queue_cast(request, Arming::bare()),
            ToWorld::ArmedCast { request, arming } => self.queue_cast(request, arming),
            ToWorld::Area(request) => self.queue_area(request),
            ToWorld::Loose(request) => self.queue_loose(request),
            _ => {}
        }
    }

    fn enter(
        &mut self,
        arrival: Arrival,
        JoiningOutput {
            index,
            outbox,
            equipment,
            combat,
            trade_link,
            death,
            game_master,
            reputation,
            gear,
        }: JoiningOutput,
        entered: oneshot::Sender<Result<PlayerId, EnterError>>,
        introduce: impl FnOnce(PlayerId, &Outbox) -> bool,
    ) {
        if entered.is_closed() || outbox.is_closed() {
            return;
        }
        self.prune_disconnected();
        let name = arrival.name.clone();
        let mut facts = Vec::new();
        let player = match self.world.enter_indexed(arrival, index.number(), &mut facts) {
            Ok(player) => player,
            Err(error) => {
                let _ = entered.send(Err(error));
                return;
            }
        };
        let mut connection = Connection::new(index.number(), outbox);
        connection.trade_link = trade_link;
        let retained = index.retains_player();
        if entered.is_closed() || !introduce(player, &connection.outbox) {
            self.world.leave(player, &mut Vec::new());
            return;
        }
        connection.renewed = Instant::now();
        self.world.set_game_master(player, game_master);
        if let Some(rank) = reputation {
            self.world.set_reputation(player, rank);
        }
        self.movements.connect(
            player,
            connection.index,
            &connection.outbox,
            self.limits.pending_messages_per_player,
        );
        self.clients.insert(
            player,
            Client {
                name,
                index,
                attachment: Attachment::Online(connection),
                equipment,
                combat,
                concealed_aid: BTreeMap::new(),
                death,
                fallen: None,
                reputation_clock: reputation::RecoveryClock::running_from(self.now),
            },
        );
        if let Some(gear) = gear {
            self.track_gear(player, *gear);
        }
        self.publish_presence();
        // A lost reply after a confirmed entry is a disconnect, so the session owns cleanup.
        if entered.send(Ok(player)).is_err() && !retained {
            self.world.leave(player, &mut Vec::new());
            self.movements.disconnect(player);
            self.clients.remove(&player);
            self.gear.remove(&player);
            self.publish_presence();
            return;
        }
        self.send_facts(facts, Some(player));
    }

    fn position(&self, player: PlayerId) -> Option<PlayerPosition> {
        let (map, cell) = self.world.where_is(player)?;
        let facing = self.world.facing(player)?;
        Some(PlayerPosition { map, cell, facing })
    }

    fn detach(&mut self, player: PlayerId) -> Option<bool> {
        self.cancel_trade(player);
        self.cancel_party_invitation(player);
        self.clients.get_mut(&player)?.take_connection();
        self.world.set_connected(player, false);
        self.stop_walking(player);
        self.retire_summon(player);
        Some(self.world.is_in_a_safe_zone(player))
    }

    fn stop_for_exit(&mut self, player: PlayerId) -> Option<PlayerPosition> {
        self.cancel_trade(player);
        self.cancel_party_invitation(player);
        // A character never leaves fallen: the saved position is the respawn one.
        self.stand_up(player, None);
        let client = self.clients.get_mut(&player)?;
        if let Some(combat) = client.combat_mut() {
            combat.clear_kill_recoveries();
        }
        client.attachment = Attachment::Leaving(client.take_connection());
        // No death confirmed from here on counts the leaver, as with a lost connection.
        self.world.set_connected(player, false);
        let jumps = self.waiting_jumps(player);
        self.stop_walking(player);
        self.answer_jumps(player, jumps);
        self.position(player)
    }

    fn stop_walking(&mut self, player: PlayerId) {
        self.movements.disconnect(player);
        self.pending.remove(&player);
        let mut facts = Vec::new();
        self.world.stop_walking(player, &mut facts);
        self.send_facts(facts, None);
    }

    fn reattach(
        &mut self,
        player: PlayerId,
        mut connection: Connection,
        introduce: Introduction<Reentry>,
        attached: oneshot::Sender<PlayerPosition>,
    ) -> bool {
        if self.trades.participants(player).is_some() {
            return false;
        }
        let Some(position) = self.position(player) else {
            return false;
        };
        let Some(client) = self.clients.get_mut(&player) else {
            return false;
        };
        if !matches!(client.attachment, Attachment::Detached) || connection.outbox.is_closed() || attached.is_closed() {
            return false;
        }
        let entry = Reentry {
            position,
            combat: client.combat.clone(),
            reputation: self.world.reputation(player),
        };
        if !introduce(entry, &connection.outbox) {
            return false;
        }
        connection.renewed = Instant::now();
        self.movements.connect(
            player,
            connection.index,
            &connection.outbox,
            self.limits.pending_messages_per_player,
        );
        if attached.send(position).is_err() {
            self.movements.disconnect(player);
            return false;
        }
        client.attach(connection, self.now);
        self.world.set_connected(player, true);
        if client.fallen.is_some() {
            self.show_own_death(player);
        }
        self.restore_party_list(player);
        self.send_facts(
            vec![
                Fact::GroundAppeared {
                    to: player,
                    items: self.world.ground_sightings(player),
                    new: false,
                },
                Fact::NpcsAppeared {
                    to: player,
                    npcs: self.world.npc_sightings(player),
                },
                Fact::MonstersAppeared {
                    to: player,
                    monsters: self.world.monster_sightings(player),
                },
                Fact::Appeared {
                    to: player,
                    who: self.world.sightings(player),
                },
            ],
            None,
        );
        true
    }

    fn disconnect(&mut self, player: PlayerId) {
        if self
            .clients
            .get(&player)
            .is_some_and(|client| client.index.retains_player())
        {
            self.detach(player);
        } else {
            self.leave(player);
        }
    }

    fn finish_exit(&mut self, player: PlayerId, response: Packet, ended: oneshot::Sender<bool>) {
        let _ = ended.send(self.leave_with_response(player, Some(response)));
    }

    fn leave(&mut self, player: PlayerId) {
        self.leave_with_response(player, None);
    }

    fn leave_with_response(&mut self, player: PlayerId, response: Option<Packet>) -> bool {
        if !self.clients.contains_key(&player) {
            return false;
        }
        self.forget_self_defense(player);
        let sent = response.is_some_and(|response| {
            // The client has to hear that its party ended before it hears that it left.
            self.quit_party(player);
            let connection = self.clients.get_mut(&player).and_then(Client::take_connection);
            connection.is_some_and(|connection| connection.outbox.push(response).is_ok())
        });
        self.remove_player(player);
        self.publish_presence();
        sent
    }

    fn remove_player(&mut self, player: PlayerId) {
        self.cancel_trade(player);
        self.quit_party(player);
        self.ground_holds.remove(&player);
        let mut facts = Vec::new();
        self.world.leave(player, &mut facts);
        self.send_facts(facts, None);
        self.movements.disconnect(player);
        self.clients.remove(&player);
        self.attacks.forget(player);
        self.pending.remove(&player);
        self.gear.remove(&player);
    }

    fn prune_disconnected(&mut self) {
        let disconnected: Vec<_> = self
            .clients
            .iter()
            .filter_map(|(&player, client)| client.connection()?.outbox.is_closed().then_some(player))
            .collect();
        for player in disconnected {
            self.disconnect(player);
        }
    }

    fn turn(&mut self, now: Duration) {
        let started = Instant::now();
        self.prune_disconnected();
        self.now = self.now.max(now);
        self.tick_reputation();
        self.publish_rules();
        self.expire_loot();
        for players in self.trades.expire(trade::ticks(self.now)) {
            self.trade_reservations.remove(&players[0]);
            if self.trade_invitations.remove(&players[0]).is_some() {
                self.trade_result(players, 3);
            }
        }
        self.expire_party_invitations(started);
        // Before anything that levels up, fights or recovers, so that an ended support counts no more.
        self.expire_aid(self.now);
        self.settle_experience();
        self.recover_players();
        self.sweep_self_defense();
        self.respawn_due();
        self.wear_due_gear();
        self.world
            .release_unavailable_summon_targets(self.now, &versus::Fighters::new(&self.clients, self.parties.as_ref()));
        let mut facts = Vec::new();
        let mut lost_npcs = Vec::new();
        let mut deaths = self.advance_world(&mut facts);
        collect_npc_losses(&facts, &mut lost_npcs);
        let mut expired: Vec<_> = experience::expired_in(&facts).collect();
        let summon_blows = summons::blows_in(&facts);
        let summon_player_blows = summons::player_blows_in(&facts);
        self.land_monster_blows(facts);
        self.land_summon_player_blows(summon_player_blows);
        // After the monsters, so that a fallen owner's summon lands nothing.
        let felled = self.land_summon_blows(summon_blows);
        let moved = self.play_movements(felled, &mut lost_npcs);
        self.keep_payments(moved.paid);
        for player in moved.closed_interactions {
            self.clear_npc_interaction(player);
        }
        for (player, jump) in moved.jumps {
            self.teleport(player, jump);
        }
        expired.extend(moved.expired);
        self.count_expired_experience(&expired);
        deaths.extend(moved.deaths);
        self.offer_experience(deaths);
        self.drop_zen();
        self.release_exits();
        self.show_party_life();
        self.forget_lost_npcs(lost_npcs);
        let finished = Instant::now();
        let finished_wall =
            tracing::enabled!(target: "mu_world::load_metrics", tracing::Level::TRACE).then(SystemTime::now);
        let elapsed = finished - started;
        let (previous, _) = self.completion.send_replace((finished, Some(elapsed)));
        self.publish_experience();
        let turn = self.turns.fetch_add(1, Ordering::Release) + 1;
        self.trace_load_turn(
            turn,
            elapsed,
            finished.saturating_duration_since(previous),
            finished_wall,
        );
    }

    fn advance_world(&mut self, facts: &mut Vec<Fact>) -> Vec<experience::ConfirmedDeath> {
        self.world.begin_advance(self.now, facts);
        let before_steps = facts.len();
        let mut deaths = self.confirm_deaths(experience::kills_in(facts));
        self.world.finish_advance(self.now, &mut self.dice, facts);
        deaths.extend(self.confirm_deaths(experience::kills_in(&facts[before_steps..])));
        deaths
    }

    /// Each player's share of the turn; a jump ends it, so that what follows sees the new cell.
    fn take_shares(&mut self, jumps: &mut Vec<(PlayerId, Jump)>) -> Vec<(PlayerId, Movement)> {
        let mut shares = Vec::new();
        for (player, mut movements) in std::mem::take(&mut self.pending) {
            let limit = movements.len().min(self.limits.messages_per_player_per_turn.get());
            let jump = movements
                .iter()
                .take(limit)
                .position(|movement| matches!(movement, Movement::Teleport(_)));
            let ahead = jump.unwrap_or(limit);
            self.movements.release(player, ahead + usize::from(jump.is_some()));
            shares.extend(movements.drain(..ahead).map(|movement| (player, movement)));
            keep_rest(&mut self.pending, jumps, (player, movements), jump.is_some());
        }
        shares
    }

    fn play_movements(&mut self, mut moved: Moved, lost_npcs: &mut Vec<(PlayerId, Vec<u16>)>) -> Moved {
        let shares = self.take_shares(&mut moved.jumps);
        let (encoding, skills) = (self.limits.text_encoding, self.skills());
        let mut deliveries = Deliveries::new(&self.clients, &self.ground_items, encoding, Arc::clone(&skills));
        // What the casts of a player's share have left, until it is kept.
        let mut purse: Option<(PlayerId, Vitals)> = None;
        for (player, movement) in shares {
            moved.paid.extend(purse.take_if(|(owner, _)| *owner != player));
            if self.settles_between_movements(&movement) {
                drop(deliveries);
                moved.paid.extend(purse.take());
                self.keep_payments(std::mem::take(&mut moved.paid));
                self.settle_movement(player, movement, &mut moved);
                deliveries = Deliveries::new(&self.clients, &self.ground_items, encoding, Arc::clone(&skills));
                continue;
            }
            let mut facts = Vec::new();
            let (mut struck, mut paid) = (Vec::new(), None);
            let actor = Actor {
                player,
                now: self.now,
                combat: self.clients.get(&player).and_then(|client| client.combat.as_ref()),
                dice: &mut self.dice,
                combatants: &versus::Fighters::new(&self.clients, self.parties.as_ref()),
                attacks: &mut self.attacks,
                struck: &mut struck,
                purse: purse.map(|(_, left)| left),
                paid: &mut paid,
            };
            moved
                .closed_interactions
                .extend(movement::apply(&mut self.world, actor, movement, &mut facts).then_some(player));
            moved.deaths.extend(self.confirm_deaths(experience::kills_in(&facts)));
            moved.expired.extend(experience::expired_in(&facts));
            collect_npc_losses(&facts, lost_npcs);
            let payment = (player, paid, false);
            purse = paid.map(|left| (player, left)).or(purse);
            if struck.is_empty()
                && !facts.iter().any(|fact| {
                    matches!(
                        fact,
                        Fact::PlayerBlow { .. } | Fact::SummonKilled { .. } | Fact::SummonAggression { .. }
                    )
                })
            {
                tell(&mut deliveries, &self.world, facts, payment);
                continue;
            }
            drop(deliveries);
            self.keep_payments(std::mem::take(&mut moved.paid));
            // Record skill costs before refitting the gear, which can change resource maxima.
            self.keep_payments(purse.take());
            self.wear_before_telling(player, struck, &mut facts, None);
            self.tell_player_battle(facts, payment);
            deliveries = Deliveries::new(&self.clients, &self.ground_items, encoding, Arc::clone(&skills));
        }
        moved.paid.extend(purse);
        moved
    }

    fn settles_between_movements(&self, movement: &Movement) -> bool {
        match movement {
            Movement::Cast(queued) => self.is_aid(queued),
            Movement::Area(_) | Movement::Loose { .. } => true,
            _ => false,
        }
    }

    fn settle_movement(&mut self, player: PlayerId, movement: Movement, moved: &mut Moved) {
        match movement {
            Movement::Cast(queued) => {
                let (facts, paid) = self.cast_aid(player, &queued);
                self.tell_movement_facts(facts, (player, paid, false));
            }
            Movement::Area(queued) => self.settle_area(player, queued, moved),
            Movement::Loose { announced, projectile } => self.settle_release(player, (announced, projectile), moved),
            _ => {}
        }
    }

    fn keep_payments(&mut self, paid: impl IntoIterator<Item = (PlayerId, Vitals)>) {
        for (player, left) in paid {
            if let Some(combat) = self.clients.get_mut(&player).and_then(|client| client.combat.as_mut()) {
                combat.spend(left);
            }
        }
    }

    /// Empty when nobody can fight, and then no skill is ever cast.
    fn skills(&self) -> Arc<SkillCatalog> {
        self.attacks
            .rules
            .as_ref()
            .map(|rules| Arc::clone(&rules.skills))
            .unwrap_or_default()
    }

    fn forget_lost_npcs(&mut self, lost_npcs: Vec<(PlayerId, Vec<u16>)>) {
        for (player, keys) in lost_npcs {
            if let Some(Client {
                attachment: Attachment::Online(connection),
                ..
            }) = self.clients.get_mut(&player)
                && connection
                    .interaction
                    .as_ref()
                    .is_some_and(|active| keys.contains(&active.key()))
            {
                connection.interaction = None;
            }
        }
    }

    fn publish_presence(&self) {
        let mut names: Vec<_> = self.clients.values().map(|client| client.name.clone()).collect();
        names.sort_unstable();
        let count = u32::try_from(names.len()).unwrap_or(u32::MAX);
        self.active_names.send_replace(names);
        self.active_count.send_if_modified(|active| {
            let changed = *active != count;
            *active = count;
            changed
        });
    }

    fn send_facts(&self, facts: Vec<Fact>, newcomer: Option<PlayerId>) {
        Deliveries::new(
            &self.clients,
            &self.ground_items,
            self.limits.text_encoding,
            self.skills(),
        )
        .queue(&self.world, facts, newcomer);
    }
}

#[cfg(test)]
mod vault_opening_tests {
    use super::NpcInteraction;
    use std::sync::Arc;

    #[test]
    fn old_opening_cannot_publish_or_cancel_a_new_reservation() {
        let old = Arc::new(());
        let current = Arc::new(());
        let interaction = NpcInteraction::VaultOpening {
            npc: 17,
            token: Arc::clone(&current),
        };

        assert!(!interaction.is_vault_opening(17, &old));
        assert!(!interaction.is_vault_opening(18, &current));
        assert!(interaction.is_vault_opening(17, &current));
    }
}

#[cfg(test)]
mod visibility_answer_tests {
    use super::{VisibilityAnswer, VisibilityOutcome, oneshot};

    #[test]
    fn dropping_the_waiter_cancels_even_if_the_world_already_reached_the_request() {
        let (waiting, queued) = super::WorldChange::prepare("hide");
        let running = queued.0.upgrade().expect("the world reached the queued request");
        drop(waiting);
        assert!(running.lock().unwrap().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_claimed_change_keeps_waiting_for_the_world_after_its_deadline() {
        let (waiting, queued) = super::WorldChange::prepare("hide");
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(1);
        assert_eq!(queued.claim(deadline.into_std()), Some("hide"));
        let (answer, result) = oneshot::channel();
        let wait = tokio::spawn(waiting.wait(deadline, result));
        tokio::time::advance(std::time::Duration::from_secs(2)).await;
        tokio::task::yield_now().await;
        assert!(!wait.is_finished());
        answer.send("applied").unwrap();
        assert_eq!(wait.await.unwrap(), Ok("applied"));
    }

    #[test]
    fn dropping_an_applied_visibility_answer_preserves_its_audit_outcome() {
        let (send, mut recorded) = oneshot::channel();
        let answer = VisibilityAnswer {
            outcome: VisibilityOutcome::Applied,
            complete: Some(Box::new(move |outcome| {
                let _ = send.send(outcome);
            })),
        };

        drop(answer);

        assert!(matches!(
            recorded.try_recv(),
            Ok(VisibilityOutcome::AppliedWithoutAnswer)
        ));
    }
}
