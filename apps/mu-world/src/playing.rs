use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use content::Generation;
use game::inventory::{Grid, Inventory, Size};
use game::items::{ItemCatalog, ItemInstance, ItemKey, OptionKind};
use game::{Arrival, Cell, ClassKey, EnterError, MapNumber, Path, PlayerId};
use game::{VaultFee, VaultTransfer, VaultTransferError};
use muna::VaultWithdrawalKind;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{
    ContainerItems, Notice, NpcWindow, QuestState, VaultPinResult, VaultZenResult, Walk,
};
use protocol::{Packet, TextEncoding};
use runtime::{CloseReason, Flow, Outbox};
use storage::{
    Database, GuardedVaultPinCheck, GuardedVaultPinRequest, Selection, StorageError, StoredCharacter,
    VaultBalanceChange, VaultChange, VaultContentsLoad, VaultFeeSource, VaultItemLocation, VaultOpen, VaultOperation,
    VaultOperationOutcome, VaultOperationRecovery, VaultOperationResult, VaultPinChange, VaultPinChangeResult,
    VaultPinCheck, VaultPinCheckResult, VaultPinRequest, VaultPosition, VaultSelection,
};
use tokio::sync::oneshot;
use tokio::time::Instant;
use tracing::{error, warn};

use crate::character_inventory::{
    CharacterInventory, GroundRequestKind, InventoryLoadError, SharedInventory, granted_skills,
};
use crate::combat::PlayerCombat;
use crate::config::{Config, FEE_PLACEHOLDER, render_notice};
use crate::live_character::{EntryVip, LiveCharacter};
use crate::presence::VaultActionGuard;
use crate::presence::{PresenceSession, Resume, RetainedSelection, SaveSettings, UseRules, settings_packet};
use crate::profile::items::{Item, appearance_equipment, inventory_bytes};
use crate::profile::{direction, name_fits};
use crate::vault_fee::VaultFees;

mod vault_transfer;

pub(crate) struct VerifiedVaultPinAction {
    pub(crate) action: protocol::profiles::custom_1_02_09::game::VaultPinAction,
    pub(crate) personal_code_verified: bool,
    pub(crate) live: VaultActionGuard,
}

pub(crate) struct VaultActionContext<'a> {
    pub(crate) lease: &'a crate::world_thread::VaultWindowLease,
    pub(crate) live: VaultActionGuard,
}

struct PlannedZenOperation {
    lease: crate::world_thread::VaultWindowLease,
    live: VaultActionGuard,
    snapshot: storage::VaultOperationSnapshot,
    transfer: VaultTransfer,
    operation: VaultOperation,
}

use crate::death::{DeathHandle, reputation_of};
use crate::death_zen::DeathZen;
use crate::presence::death::DeathSession;
use crate::revision::Published;
use crate::session::PlayerSlot;
use crate::world_thread::wear::GearTracking;
use crate::world_thread::{
    ConnectionIdentity, PlayerPosition, ToWorld, VaultActionRefusal, VaultPublication, WorldHandle,
};
use game::DeathRules;

use self::intro::EntryPackets;

mod attack;
mod facing;
mod intro;
mod skills;
#[cfg(test)]
mod tests;

type LoadedInventory = (SharedInventory, (Packet, u64), [u8; 17]);

pub(crate) struct PlayingService {
    database: Database,
    pub(crate) world: WorldHandle,
    pub(crate) travel_denied_ranks: Arc<[game::Reputation]>,
    intro: Arc<EntryPackets>,
    catalog: Arc<ItemCatalog>,
    /// Absent when the world's profile has no `[death]` rules, so nobody can die in it.
    death_rules: Option<Arc<DeathRules>>,
    death_zen: Arc<DeathZen>,
    reputation_recovery: bool,
    walk_receive_interval: Duration,
    database_timeout: Duration,
    pub(crate) trade_offer_zen_max: u32,
    pub(crate) trade_balance_max: u32,
    database_notice: Notice,
    encoding: TextEncoding,
    vault_extra_count: u16,
    published: Arc<Published>,
    vault_fee_notice: String,
    vault_locked_notice: String,
}

pub(crate) struct Playing {
    pub(crate) player: PlayerId,
    pub(crate) inventory: SharedInventory,
}

impl PlayingService {
    pub(crate) fn new(
        database: Database,
        generation: &Generation,
        config: &Config,
        world: WorldHandle,
        (published, death_zen): (Arc<Published>, DeathZen),
    ) -> Self {
        Self {
            database,
            world,
            travel_denied_ranks: generation
                .game_rules()
                .reputation_enforcement
                .as_ref()
                .filter(|_| config.world.pvp)
                .map_or_else(Arc::default, |rules| Arc::from(rules.deny_travel.as_slice())),
            death_rules: generation.game_rules().death.clone().map(Arc::new),
            death_zen: Arc::new(death_zen),
            reputation_recovery: generation.game_rules().reputation_recovery.is_some(),
            intro: Arc::new(EntryPackets::new(generation)),
            catalog: Arc::new(generation.items().clone()),
            walk_receive_interval: generation.walk_receive_interval,
            database_timeout: Duration::from_secs(config.database.acquire_seconds.get()),
            trade_offer_zen_max: config.limits.trade_offer_zen_max,
            trade_balance_max: config.limits.trade_balance_max,
            database_notice: Notice {
                text: config.login.database_notice.clone(),
            },
            encoding: config.client.text_encoding,
            vault_extra_count: config.vaults.extra_count,
            published,
            vault_fee_notice: config.vaults.fee_notice.clone(),
            vault_locked_notice: config.vaults.locked_notice.clone(),
        }
    }

    pub(crate) async fn enter(
        &self,
        presence: &PresenceSession,
        slot: PlayerSlot,
        outbox: Outbox,
        (name, listed): (&str, Option<u16>),
    ) -> Result<Playing, Flow> {
        let intro = self.intro.clone();
        match presence
            .resume(name, move |character, position, inventory, combat, game_master| {
                intro
                    .write((character, listed, game_master), position, inventory, combat)
                    .inspect_err(log_write_failure)
                    .ok()
            })
            .await
        {
            Resume::Resumed(player, inventory) => {
                return Ok(Playing { player, inventory });
            }
            Resume::Unavailable => return Err(Flow::Close(CloseReason::Refused)),
            Resume::Missing => {}
        }
        let retained = presence.release_expired().await;
        if retained == RetainedSelection::ReleaseFailed {
            return Err(Flow::Close(CloseReason::Refused));
        }
        let Some(character) = self
            .query(self.database.load_character(presence.account_id(), name))
            .await?
        else {
            return Err(Flow::Close(CloseReason::Refused));
        };
        let arrival = self.arrival(&character).ok_or(Flow::Close(CloseReason::Refused))?;
        if retained == RetainedSelection::Waiting {
            self.world
                .validate_arrival(arrival.map, arrival.cell)
                .await
                .map_err(|_| Flow::Close(CloseReason::Shutdown))?
                .map_err(refuse_arrival)?;
        }
        self.join(presence, slot, outbox, ((character, listed), arrival)).await
    }

    async fn join(
        &self,
        presence: &PresenceSession,
        slot: PlayerSlot,
        outbox: Outbox,
        ((character, listed), arrival): ((StoredCharacter, Option<u16>), Arrival),
    ) -> Result<Playing, Flow> {
        let position = PlayerPosition {
            map: arrival.map,
            cell: arrival.cell,
            facing: arrival.facing,
        };
        // Entering must not depend on a table the rest of the entry never reads.
        let vip = presence.read_vip().await;
        let (loaded, combat) = self.load_inventory(&character, vip).await?;
        let (inventory, packet, equipment) = loaded;
        let settings = self
            .query(self.database.client_settings(character.id))
            .await?
            .and_then(|settings| settings_packet(character.id, &settings));
        let game_master = self.claim_character(presence, &character).await?;
        let death = self.death_session(&inventory, &character);
        let mut current = character.clone();
        if let Some(death) = &death {
            current.reputation = death.handle.reputation().stored_name().into();
        }
        let mut intro = self
            .intro
            .write((&current, listed, game_master), position, packet, &combat)
            .inspect_err(log_write_failure)
            .map_err(|_| Flow::Close(CloseReason::CannotSend))?;
        intro.extend(settings.iter().cloned());
        let death_handle = death.as_ref().map(|session| session.handle.clone());
        let reputation = death_handle.as_ref().map(DeathHandle::reputation);
        let gear = Box::new(GearTracking {
            inventory: inventory.clone(),
            character: Arc::new(character.clone()),
        });
        let (_request, introduce) = presence
            .prepare_entry(character, inventory.clone(), (settings, death), intro)
            .await;
        let (entered, joining) = oneshot::channel();
        self.world
            .send(ToWorld::Join {
                arrival,
                slot,
                outbox,
                equipment,
                combat,
                trade_link: presence.trade_link(),
                death: death_handle,
                game_master,
                reputation,
                gear,
                introduce,
                entered,
            })
            .map_err(|_| Flow::Close(CloseReason::Shutdown))?;
        let player = joining
            .await
            .map_err(|_| Flow::Close(CloseReason::Shutdown))?
            .map_err(refuse_arrival)?;
        Ok(Playing { player, inventory })
    }

    fn death_session(&self, inventory: &SharedInventory, character: &StoredCharacter) -> Option<Arc<DeathSession>> {
        let rules = self.death_rules.clone()?;
        let state = Arc::clone(&inventory.state);
        let trade = Arc::clone(&inventory.trade);
        let carried = Arc::new(move || {
            let state = state.try_lock().ok()?;
            // Respawn needs settled Zen. A pending drop only moves an item.
            if trade.is_reserved()
                || state.pending.is_some()
                || state.vault_pending.is_some()
                || state.ground_pending == Some(GroundRequestKind::PickUp)
            {
                return None;
            }
            Some(u32::try_from(state.zen).unwrap_or(u32::MAX))
        });
        let stored_rank = reputation_of(&character.reputation);
        let rank = if self.reputation_recovery {
            stored_rank
        } else {
            rules.rank_on_load(stored_rank)
        };
        let mut handle = DeathHandle::new(rules, carried, character.level).ranked(rank);
        handle.reputation_ledger = Some(Arc::new(crate::reputation::ReputationLedger::loaded(
            character,
            rank,
            self.reputation_recovery,
        )));
        Some(Arc::new(DeathSession::new(handle, Arc::clone(&self.death_zen))))
    }

    /// Binds the session to the character and reads its game master status.
    async fn claim_character(&self, presence: &PresenceSession, character: &StoredCharacter) -> Result<bool, Flow> {
        if !presence.release_retained().await {
            return Err(Flow::Close(CloseReason::Refused));
        }
        let selection = self
            .query(self.database.play_character(presence.token(), Some(character.id)))
            .await?;
        if selection != Selection::Selected {
            return Err(Flow::Close(CloseReason::Refused));
        }
        Ok(presence.is_game_master().await)
    }

    async fn load_inventory(
        &self,
        character: &StoredCharacter,
        vip: EntryVip,
    ) -> Result<(LoadedInventory, PlayerCombat), Flow> {
        let class = self
            .intro
            .class_combat(&character.class)
            .ok_or(Flow::Close(CloseReason::Refused))?;
        let stored = self
            .query(self.database.load_inventory(character.id))
            .await?
            .ok_or(Flow::Close(CloseReason::Refused))?;
        let skills = self.load_skills(character).await?;
        let inventory = (|| {
            let state = CharacterInventory::load(self.catalog.clone(), stored)?;
            let equipped = state.restored_equipment(character)?;
            let packet = state.packet()?;
            let equipment = appearance_equipment(&equipped)?;
            let zen = state.zen;
            let attributes = state.combat_attributes(&class, character)?;
            let mut combat = PlayerCombat::entering(attributes, character.current_health, character.current_mana)
                .with_experience(character.experience)
                .with_skills(skills, self.intro.skills.catalog.clone())
                .of_class(&character.class);
            combat.wear_skills(&granted_skills(equipped))?;
            if let Some(rules) = self.intro.recovery() {
                let base = state.bare_attributes(&class, character)?;
                // Only the Knight gets AG back by a share of the total.
                combat = combat.recovering(rules, &base, character.class == "dark_knight");
            }
            let inventory = SharedInventory {
                character: character.id,
                state: Arc::new(Mutex::new(state)),
                trade: Arc::default(),
                class: Arc::new(class),
                takes_command: self.intro.takes_command(&character.class),
                rules: self.intro.wear_rules(),
                economy: Arc::default(),
                live: Arc::new(LiveCharacter::of_account(character, vip)),
            };
            Ok::<_, InventoryLoadError>(((inventory, (packet, zen), equipment), combat))
        })();
        inventory.map_err(|error| {
            error!(character = ?character.id, %error, "cannot load character inventory");
            Flow::Close(CloseReason::Refused)
        })
    }

    /// What decides the use of a potion, a scroll or an orb.
    pub(crate) fn use_rules(&self) -> UseRules {
        UseRules {
            recovery: self.intro.recovery(),
            skills: Arc::clone(&self.intro.skills.catalog),
        }
    }

    pub(crate) async fn save_settings(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        settings: Vec<u8>,
        leave_deadline: Option<Instant>,
    ) -> Flow {
        let character = playing.inventory.character;
        let Some(packet) = settings_packet(character, &settings) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        match presence
            .save_settings(character, settings, packet, leave_deadline)
            .await
        {
            Ok(SaveSettings::Saved) => Flow::Reply(Vec::new()),
            Ok(SaveSettings::SessionGone) => Flow::Close(CloseReason::Refused),
            Ok(SaveSettings::TooLate) => Flow::Ignore,
            Err(problem) => {
                warn!(%problem, "cannot save client settings");
                reply(self.database_notice.write(self.encoding))
            }
        }
    }

    fn arrival(&self, character: &StoredCharacter) -> Option<Arrival> {
        if character.is_blocked || !name_fits(&character.name, self.encoding) {
            return None;
        }
        Some(Arrival {
            name: character.name.clone(),
            class: ClassKey(character.class.clone()),
            map: MapNumber(character.map_number),
            cell: Cell {
                x: character.position_x,
                y: character.position_y,
            },
            facing: direction(character.facing_direction)?,
        })
    }

    pub(crate) async fn walk(&self, presence: &PresenceSession, playing: &Playing, index: u16, walk: Walk) -> Flow {
        tracing::trace!(character = ?playing.inventory.character, player_index = index, "received walk request");
        let received = self.world.movement_time();
        if !presence.admit_walk(Instant::now(), self.walk_receive_interval).await {
            return Flow::Ignore;
        }
        let Some(path) = walk_path(walk) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        match self.world.send(ToWorld::WalkFrom {
            player: playing.player,
            player_index: index,
            path,
            received,
        }) {
            Ok(()) => Flow::Reply(Vec::new()),
            Err(_) => Flow::Close(CloseReason::Shutdown),
        }
    }

    pub(crate) fn quests() -> Flow {
        reply(QuestState { count: 0 }.write())
    }

    pub(crate) async fn select_vault(
        &self,
        presence: &PresenceSession,
        player: PlayerId,
        index: u16,
        position: u16,
    ) -> Flow {
        if !self.world.reserve_vault_selection(player, index).await {
            return Flow::Ignore;
        }
        let selected = presence
            .select_vault(VaultPosition::new(position), self.vault_extra_count)
            .await;
        self.world.finish_vault_selection(player, index).await;
        self.vault_selection_response(selected, position)
    }

    pub(crate) async fn open_vault(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        index: u16,
        opening: crate::world_thread::VaultOpeningReservation,
    ) -> Flow {
        let npc_index = opening.npc_index;
        let prepared = match self.prepare_vault_view(presence, playing).await {
            Ok(Some(prepared)) => prepared,
            Ok(None) => {
                self.world
                    .cancel_vault_open(playing.player, index, npc_index, Arc::clone(&opening.token))
                    .await;
                return Flow::Ignore;
            }
            Err(flow) => {
                self.world
                    .cancel_vault_open(playing.player, index, npc_index, Arc::clone(&opening.token))
                    .await;
                return flow;
            }
        };
        let published = self
            .world
            .publish_vault(
                ConnectionIdentity {
                    player: playing.player,
                    index,
                },
                VaultPublication {
                    npc_index,
                    opening: Arc::clone(&opening.token),
                    packets: prepared.1,
                    summary: prepared.0,
                },
            )
            .await;
        match published {
            crate::world_thread::VaultPublishResult::Opened => Flow::Ignore,
            crate::world_thread::VaultPublishResult::ReputationDenied => notice(
                crate::reputation::service_refusal(game::ReputationService::Vault).to_owned(),
                self.encoding,
            ),
            crate::world_thread::VaultPublishResult::Unavailable => {
                self.world
                    .cancel_vault_open(playing.player, index, npc_index, opening.token)
                    .await;
                Flow::Ignore
            }
        }
    }

    async fn prepare_vault_view(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
    ) -> Result<Option<(storage::VaultSummary, Vec<Packet>)>, Flow> {
        let Some(summary) = self.load_vault_summary(presence).await? else {
            return Ok(None);
        };
        let contents = match self
            .query(presence.load_selected_vault_contents(self.vault_extra_count))
            .await?
        {
            VaultContentsLoad::Loaded(contents) => contents,
            _ => return Ok(None),
        };
        match self.vault_packets(playing, summary, &contents) {
            Some(packets) => Ok(Some((summary, packets))),
            None => {
                error!("cannot validate account vault view");
                Ok(None)
            }
        }
    }

    pub(crate) async fn vault_pin_action(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        lease: &crate::world_thread::VaultWindowLease,
        verified: VerifiedVaultPinAction,
    ) -> Flow {
        let result = match verified.action.action {
            0 => match self.check_vault_pin(presence, playing, lease, verified).await {
                Ok(result) => result,
                Err(flow) => return flow,
            },
            1 | 2 => match self.change_vault_pin(presence, playing, lease, verified).await {
                Ok(result) => result,
                Err(flow) => return flow,
            },
            _ => 0x0b,
        };
        if !lease.is_current() {
            return Flow::Ignore;
        }
        reply(VaultPinResult { result }.write())
    }

    async fn check_vault_pin(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        lease: &crate::world_thread::VaultWindowLease,
        verified: VerifiedVaultPinAction,
    ) -> Result<u8, Flow> {
        let authorization = GuardedVaultPinCheck {
            character: playing.inventory.character,
            check: VaultPinCheck {
                position: lease.position,
                extra_count: self.vault_extra_count,
                pin: verified.action.pin,
            },
        };
        let guard = lease.guard();
        match self
            .query(presence.check_vault_pin_guarded(authorization, move || {
                guard.load(Ordering::Acquire) && verified.live.is_current()
            }))
            .await?
        {
            VaultPinCheckResult::NoPin | VaultPinCheckResult::Unlocked => {
                if !lease.is_current() || !self.world.set_vault_state(lease, true, lease.has_pin).await {
                    return Err(Flow::Ignore);
                }
                Ok(if lease.has_pin { 0x0c } else { 0 })
            }
            VaultPinCheckResult::WrongPin | VaultPinCheckResult::InvalidPin => Ok(0x0a),
            _ => Err(Flow::Ignore),
        }
    }

    async fn change_vault_pin(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        lease: &crate::world_thread::VaultWindowLease,
        verified: VerifiedVaultPinAction,
    ) -> Result<u8, Flow> {
        if !lease.unlocked || !lease.is_current() || !verified.live.is_current() {
            return Ok(0x0b);
        }
        let change = match verified.action.action {
            1 if valid_vault_pin(verified.action.pin) => VaultPinChange::Set(verified.action.pin),
            1 => return Ok(0x0b),
            2 => VaultPinChange::Remove,
            _ => return Ok(0x0b),
        };
        let has_pin = verified.action.action == 1;
        let authorization = GuardedVaultPinRequest {
            character: playing.inventory.character,
            request: VaultPinRequest {
                position: lease.position,
                extra_count: self.vault_extra_count,
                change,
                personal_code_verified: verified.personal_code_verified,
                vault_unlocked: true,
            },
        };
        let guard = lease.guard();
        let result = self
            .query(presence.update_vault_pin_guarded(authorization, move || {
                guard.load(Ordering::Acquire) && verified.live.is_current()
            }))
            .await?;
        match result {
            VaultPinChangeResult::Changed => {
                if !lease.is_current() || !self.world.set_vault_state(lease, true, has_pin).await {
                    return Err(Flow::Ignore);
                }
                Ok(if has_pin { 0x0c } else { 0 })
            }
            VaultPinChangeResult::Unauthorized => Ok(0x0d),
            VaultPinChangeResult::Locked | VaultPinChangeResult::InvalidPin => Ok(0x0b),
            _ => Err(Flow::Ignore),
        }
    }

    pub(crate) async fn vault_zen_transfer(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        player_index: u16,
        request: protocol::profiles::custom_1_02_09::game::VaultZenRequest,
    ) -> Flow {
        if request.mode > 1 {
            return vault_zen_reply(0, 0, 0);
        }
        // The withdrawal pays what the rules in force when it was asked for say.
        let revision = self.published.current();
        let prepared = match self
            .prepare_vault_zen_operation(presence, playing, (player_index, &revision.vault_fees), &request)
            .await
        {
            Ok(prepared) => prepared,
            Err(flow) => return flow,
        };
        let operation_id = prepared.operation.id;
        let context = VaultActionContext {
            lease: &prepared.lease,
            live: prepared.live.clone(),
        };
        let outcome = match Self::apply_guarded_vault_operation(
            presence,
            playing,
            &context,
            prepared.snapshot.clone(),
            prepared.operation,
        )
        .await
        {
            Ok(Some(outcome)) => outcome,
            Ok(None) => return vault_zen_reply(0, 0, 0),
            Err(flow) => return flow,
        };
        if outcome != VaultOperationOutcome::Applied {
            clear_vault_pending(playing, operation_id);
            return vault_zen_reply(0, 0, 0);
        }
        // The commit is a fact: install it before judging the window, which a death closes.
        let Ok(mut state) = playing.inventory.state.lock() else {
            return Flow::Close(CloseReason::Refused);
        };
        if state.zen != u64::from(prepared.snapshot.carried_zen)
            || state
                .vault_pending
                .as_ref()
                .is_none_or(|pending| pending.id != operation_id)
        {
            return Flow::Close(CloseReason::Refused);
        }
        state.zen = u64::from(prepared.transfer.carried_zen());
        state.vault_pending = None;
        drop(state);
        if !prepared.lease.is_current() || !prepared.live.is_current() {
            return Flow::Close(CloseReason::Refused);
        }
        vault_zen_reply(1, prepared.transfer.vault_zen(), prepared.transfer.carried_zen())
    }

    async fn prepare_vault_zen_operation(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        (player_index, fees): (u16, &VaultFees),
        request: &protocol::profiles::custom_1_02_09::game::VaultZenRequest,
    ) -> Result<PlannedZenOperation, Flow> {
        let Ok(live) = presence.vault_action_guard().await else {
            return Err(vault_zen_reply(0, 0, 0));
        };
        if !live.is_current() {
            return Err(vault_zen_reply(0, 0, 0));
        }
        let lease = match self
            .world
            .reserve_vault_action(playing.player, player_index, request.mode == 1)
            .await
        {
            Ok(lease) => lease,
            Err(VaultActionRefusal::Locked) => return Err(self.locked_vault_refusal(vault_zen_reply(0, 0, 0))),
            Err(VaultActionRefusal::Unavailable) => return Err(vault_zen_reply(0, 0, 0)),
        };
        let snapshot = match self
            .query(presence.load_selected_vault_contents(self.vault_extra_count))
            .await?
        {
            VaultContentsLoad::Loaded(snapshot) => snapshot,
            _ => return Err(vault_zen_reply(0, 0, 0)),
        };
        let summary = storage::VaultSummary {
            position: lease.position,
            zen: u64::from(snapshot.vault_zen),
            has_pin: lease.has_pin,
        };
        if snapshot.items_locked
            || snapshot.has_pin != lease.has_pin
            || !lease.is_current()
            || self.vault_packets(playing, summary, &snapshot).is_none()
        {
            return Err(vault_zen_reply(0, 0, 0));
        }
        let level = playing.inventory.live.level();
        let (transfer, change) = self.quote_zen_change((level, fees), &snapshot, request).await?;
        let id = self.query(self.database.new_operation_id()).await?;
        let operation = VaultOperation {
            id,
            character: snapshot.character,
            vault_position: snapshot.vault_position,
            balances: VaultBalanceChange {
                expected_carried: snapshot.carried_zen,
                carried: transfer.carried_zen(),
                expected_vault: snapshot.vault_zen,
                vault: transfer.vault_zen(),
            },
            change,
        };
        Ok(PlannedZenOperation {
            lease,
            live,
            snapshot,
            transfer,
            operation,
        })
    }

    fn vault_fee_refusal(&self, refusal: Flow, problem: VaultTransferError, fee: VaultFee) -> Flow {
        if problem == VaultTransferError::NoPositiveFeeSource {
            return self.with_vault_fee_notice(refusal, fee);
        }
        refusal
    }

    fn with_vault_fee_notice(&self, refusal: Flow, fee: VaultFee) -> Flow {
        let text = render_notice(&self.vault_fee_notice, FEE_PLACEHOLDER, u64::from(fee.amount()));
        self.with_notice(refusal, text)
    }

    fn locked_vault_refusal(&self, refusal: Flow) -> Flow {
        self.with_notice(refusal, self.vault_locked_notice.clone())
    }

    fn with_notice(&self, response: Flow, text: String) -> Flow {
        let Flow::Reply(mut packets) = response else {
            return response;
        };
        if let Ok(packet) = (Notice { text }).write(self.encoding).inspect_err(log_write_failure) {
            packets.push(packet);
        }
        Flow::Reply(packets)
    }

    pub(super) async fn apply_guarded_vault_operation(
        presence: &PresenceSession,
        playing: &Playing,
        context: &VaultActionContext<'_>,
        snapshot: storage::VaultOperationSnapshot,
        operation: VaultOperation,
    ) -> Result<Option<VaultOperationOutcome>, Flow> {
        if !context.lease.is_current() || !context.live.is_current() {
            return Ok(None);
        }
        let operation_id = operation.id;
        if !admit_vault_operation(playing, &context.live, snapshot.carried_zen, &operation)? {
            return Ok(None);
        }
        let pending_operation = operation.clone();
        let guard = context.lease.guard();
        let live = context.live.clone();
        let expected = snapshot;
        match presence
            .apply_vault_operation(operation, move |current| {
                guard.load(Ordering::Acquire) && live.is_current() && current == &expected
            })
            .await
        {
            Ok(VaultOperationResult::Resolved(outcome)) => Ok(Some(outcome)),
            Ok(VaultOperationResult::NotPlaying | VaultOperationResult::VaultNotSelected) => {
                clear_vault_pending(playing, operation_id);
                Err(Flow::Close(CloseReason::Refused))
            }
            Ok(VaultOperationResult::IdConflict) => Err(Flow::Close(CloseReason::Refused)),
            Err(problem) => {
                error!(%problem, "vault operation failed; resolving receipt");
                recover_vault_operation(presence, playing, context, &pending_operation).await
            }
        }
    }

    fn vault_selection_response(&self, selected: Result<VaultSelection, StorageError>, position: u16) -> Flow {
        match selected {
            Ok(VaultSelection::Selected) => notice(format!("Vault {position} selected."), self.encoding),
            Ok(VaultSelection::PositionUnavailable) => notice("That vault is not available.".to_owned(), self.encoding),
            Ok(VaultSelection::SessionGone) => Flow::Ignore,
            Err(_) => {
                error!("cannot select account vault");
                reply(self.database_notice.write(self.encoding))
            }
        }
    }

    async fn quote_zen_change(
        &self,
        (level, fees): (u16, &VaultFees),
        snapshot: &storage::VaultOperationSnapshot,
        request: &protocol::profiles::custom_1_02_09::game::VaultZenRequest,
    ) -> Result<(VaultTransfer, VaultChange), Flow> {
        let refused = || vault_zen_reply(0, 0, 0);
        let no_fee = plan_zen_change(snapshot, request, VaultFee::fixed(0)).map_err(|_| refused())?;
        if request.mode == 0 {
            return Ok(no_fee);
        }
        let fee = fees
            .quote(level, snapshot.has_pin, VaultWithdrawalKind::Zen)
            .await
            .ok_or_else(refused)?;
        if fee.amount() == 0 {
            return Ok(no_fee);
        }
        plan_zen_change(snapshot, request, fee).map_err(|problem| self.vault_fee_refusal(refused(), problem, fee))
    }

    async fn load_vault_summary(&self, presence: &PresenceSession) -> Result<Option<storage::VaultSummary>, Flow> {
        match presence.open_selected_vault(self.vault_extra_count).await {
            Ok(VaultOpen::Opened(summary)) => Ok(Some(summary)),
            Ok(VaultOpen::SessionGone | VaultOpen::PositionUnavailable) => Ok(None),
            Err(_) => {
                error!("cannot load account vault");
                Err(reply(self.database_notice.write(self.encoding)))
            }
        }
    }

    fn vault_packets(
        &self,
        playing: &Playing,
        summary: storage::VaultSummary,
        contents: &storage::VaultOperationSnapshot,
    ) -> Option<Vec<Packet>> {
        if contents.character != playing.inventory.character
            || contents.vault_position != summary.position
            || contents.has_pin != summary.has_pin
        {
            return None;
        }
        let state = playing.inventory.state.lock().ok()?;
        if playing.inventory.trade.is_reserved() || state.pending.is_some() || state.economic_operation_is_pending() {
            return None;
        }
        let carried_zen = contents.carried_zen;
        let vault_zen = contents.vault_zen;
        if state.zen != u64::from(carried_zen) || u64::from(vault_zen) != summary.zen {
            return None;
        }
        let mut rows = VaultViewRows::default();
        for stored in &contents.items {
            let entry = validate_vault_view_item(&self.catalog, &state, stored)?;
            rows.add(stored.id, entry)?;
        }
        if rows.character_items != state.slots.len() {
            return None;
        }
        let mut vault_items = rows.validate_layout()?;
        vault_items.sort_by_key(|item| item.slot);
        let window = (NpcWindow { window: 2 }).write().ok()?;
        let items = (ContainerItems {
            grid: 0,
            items: vault_items,
        })
        .write()
        .ok()?;
        let zen = (VaultZenResult {
            result: 1,
            vault_zen,
            character_zen: carried_zen,
        })
        .write()
        .ok()?;
        let pin = (VaultPinResult {
            result: u8::from(summary.has_pin),
        })
        .write()
        .ok()?;
        Some(vec![window, items, zen, pin])
    }

    async fn query<T>(&self, query: impl Future<Output = Result<T, StorageError>>) -> Result<T, Flow> {
        tokio::time::timeout(self.database_timeout, query)
            .await
            .map_err(|_| {
                error!("character selection timed out");
                reply(self.database_notice.write(self.encoding))
            })?
            .map_err(|problem| {
                error!(%problem, "character selection failed");
                reply(self.database_notice.write(self.encoding))
            })
    }
}

async fn recover_vault_operation(
    presence: &PresenceSession,
    playing: &Playing,
    context: &VaultActionContext<'_>,
    operation: &VaultOperation,
) -> Result<Option<VaultOperationOutcome>, Flow> {
    match presence.recover_vault_operation(operation).await {
        Ok(VaultOperationRecovery::Resolved(outcome)) => Ok(Some(outcome)),
        Ok(VaultOperationRecovery::NoReceipt) => {
            // Nothing was written, whether or not the window is still there to be told.
            clear_vault_pending(playing, operation.id);
            if context.lease.is_current() && context.live.is_current() {
                Ok(None)
            } else {
                Err(Flow::Close(CloseReason::Refused))
            }
        }
        Ok(VaultOperationRecovery::IdConflict) | Err(_) => Err(Flow::Close(CloseReason::Refused)),
    }
}

fn plan_zen_change(
    snapshot: &storage::VaultOperationSnapshot,
    request: &protocol::profiles::custom_1_02_09::game::VaultZenRequest,
    fee: VaultFee,
) -> Result<(VaultTransfer, VaultChange), VaultTransferError> {
    let withdrawing = request.mode == 1;
    let transfer = if withdrawing {
        VaultTransfer::withdraw(snapshot.carried_zen, snapshot.vault_zen, request.amount, fee)?
    } else {
        VaultTransfer::deposit(snapshot.carried_zen, snapshot.vault_zen, request.amount)?
    };
    let change = match withdrawing {
        true => {
            let fee_source = match transfer.fee_source() {
                game::VaultFeeSource::Carried => VaultFeeSource::Carried,
                game::VaultFeeSource::Vault => VaultFeeSource::Vault,
            };
            VaultChange::WithdrawZen {
                amount: request.amount,
                fee: fee.amount(),
                fee_source,
            }
        }
        false => VaultChange::DepositZen { amount: request.amount },
    };
    Ok((transfer, change))
}

fn notice(text: String, encoding: TextEncoding) -> Flow {
    reply(Notice { text }.write(encoding))
}

fn vault_zen_reply(result: u8, vault_zen: u32, character_zen: u32) -> Flow {
    reply(
        VaultZenResult {
            result,
            vault_zen,
            character_zen,
        }
        .write(),
    )
}

fn vault_item_instance(item: &storage::VaultItemState) -> Option<ItemInstance> {
    let mut options = BTreeMap::new();
    for option in &item.options {
        let kind = OptionKind::from_key(&option.definition)?;
        if options.insert(kind, option.rank).is_some() {
            return None;
        }
    }
    Some(ItemInstance {
        definition: ItemKey(item.definition.clone()),
        level: item.level,
        durability: u8::try_from(item.durability).ok()?,
        options,
    })
}

#[derive(Default)]
struct VaultViewRows {
    seen: HashSet<storage::ItemId>,
    backpack: Vec<(storage::ItemId, game::inventory::Position, Size)>,
    vault: Vec<(storage::ItemId, game::inventory::Position, Size)>,
    vault_items: Vec<protocol::profiles::custom_1_02_09::game::ContainerItemsItem>,
    character_items: usize,
}

enum VaultViewEntry {
    Backpack(storage::ItemId, game::inventory::Position, Size),
    Equipment,
    Vault(
        storage::ItemId,
        game::inventory::Position,
        Size,
        protocol::profiles::custom_1_02_09::game::ContainerItemsItem,
    ),
}

impl VaultViewRows {
    fn add(&mut self, id: storage::ItemId, entry: VaultViewEntry) -> Option<()> {
        if !self.seen.insert(id) {
            return None;
        }
        match entry {
            VaultViewEntry::Backpack(id, position, size) => {
                self.backpack.push((id, position, size));
                self.character_items += 1;
            }
            VaultViewEntry::Equipment => self.character_items += 1,
            VaultViewEntry::Vault(id, position, size, packet) => {
                self.vault.push((id, position, size));
                self.vault_items.push(packet);
            }
        }
        Some(())
    }

    fn validate_layout(&self) -> Option<Vec<protocol::profiles::custom_1_02_09::game::ContainerItemsItem>> {
        Inventory::<storage::ItemId>::from_rows(Grid::backpack(), self.backpack.clone()).ok()?;
        Inventory::<storage::ItemId>::from_rows(Grid::vault(), self.vault.clone()).ok()?;
        Some(self.vault_items.clone())
    }
}

fn validate_vault_view_item(
    catalog: &ItemCatalog,
    state: &CharacterInventory,
    stored: &storage::VaultItemState,
) -> Option<VaultViewEntry> {
    let (instance, definition) = checked_vault_definition(catalog, stored)?;
    let size = Size {
        width: stored.size[0],
        height: stored.size[1],
    };
    match stored.location {
        VaultItemLocation::Character(storage::ItemSlot::Inventory(slot)) if slot < 64 => {
            validate_character_view_item(state, stored, &instance, storage::ItemSlot::Inventory(slot))?;
            Some(VaultViewEntry::Backpack(
                stored.id,
                Grid::backpack().position(slot).ok()?,
                size,
            ))
        }
        VaultItemLocation::Character(storage::ItemSlot::Equipment(slot)) if slot < 12 => {
            validate_character_view_item(state, stored, &instance, storage::ItemSlot::Equipment(slot))?;
            Some(VaultViewEntry::Equipment)
        }
        VaultItemLocation::Vault(slot) if slot < 120 => {
            let bytes = inventory_bytes(Item {
                definition,
                instance: &instance,
            })
            .ok()?;
            let packet = protocol::profiles::custom_1_02_09::game::ContainerItemsItem {
                slot,
                item: bytes.to_vec(),
            };
            Some(VaultViewEntry::Vault(
                stored.id,
                Grid::vault().position(slot).ok()?,
                size,
                packet,
            ))
        }
        _ => None,
    }
}

fn checked_vault_definition<'a>(
    catalog: &'a ItemCatalog,
    stored: &storage::VaultItemState,
) -> Option<(ItemInstance, &'a game::items::ItemDefinition)> {
    let instance = vault_item_instance(stored)?;
    let definition = catalog.validate_instance(&instance).ok()?;
    (definition.size == stored.size
        && definition.client.group == stored.client_group
        && definition.client.number == stored.client_number
        && definition.client.level == stored.client_level)
        .then_some((instance, definition))
}

fn validate_character_view_item(
    state: &CharacterInventory,
    stored: &storage::VaultItemState,
    instance: &ItemInstance,
    slot: storage::ItemSlot,
) -> Option<()> {
    let wire = crate::character_inventory::wire_slot(slot).ok()?;
    let current = state.slots.get(&wire)?;
    (current.id == stored.id && current.instance == *instance).then_some(())
}

fn valid_vault_pin(pin: u16) -> bool {
    if !(1..=9_999).contains(&pin) {
        return false;
    }
    let digits = format!("{pin:04}");
    !digits.bytes().all(|digit| digit == digits.as_bytes()[0])
}

fn admit_vault_operation(
    playing: &Playing,
    live: &VaultActionGuard,
    carried_zen: u32,
    operation: &VaultOperation,
) -> Result<bool, Flow> {
    let mut state = playing
        .inventory
        .state
        .lock()
        .map_err(|_| Flow::Close(CloseReason::Refused))?;
    if playing.inventory.trade.is_reserved()
        || state.economic_operation_is_pending()
        || state.zen != u64::from(carried_zen)
    {
        return Err(Flow::Close(CloseReason::Refused));
    }
    let reserved_deposit = matches!(&operation.change, VaultChange::MoveItem { movement, .. }
        if matches!(movement.from, VaultItemLocation::Character(_)) && live.owes_death_item(movement.id));
    if state.pending.is_some() || reserved_deposit {
        return Ok(false);
    }
    state.vault_pending = Some(operation.clone());
    Ok(true)
}

fn clear_vault_pending(playing: &Playing, id: storage::OperationId) {
    if let Ok(mut state) = playing.inventory.state.lock()
        && state.vault_pending.as_ref().is_some_and(|pending| pending.id == id)
    {
        state.vault_pending = None;
    }
}

fn reply(packet: Result<Packet, WriteError>) -> Flow {
    match packet.inspect_err(log_write_failure) {
        Ok(packet) => Flow::Reply(vec![packet]),
        Err(_) => Flow::Close(CloseReason::CannotSend),
    }
}

fn log_write_failure(problem: &impl std::fmt::Display) {
    error!(%problem, "cannot write playing packet");
}

fn refuse_arrival(problem: EnterError) -> Flow {
    warn!(%problem, "cannot place character in the world");
    Flow::Close(CloseReason::Refused)
}

fn walk_path(walk: Walk) -> Option<Path> {
    Some(Path {
        from: Cell {
            x: walk.from_x,
            y: walk.from_y,
        },
        facing: direction(walk.facing)?,
        steps: walk.steps.into_iter().map(direction).collect::<Option<_>>()?,
    })
}
