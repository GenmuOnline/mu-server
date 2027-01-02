//! The hello index belongs to a connection until it leaves, including during a countdown.

use crate::characters::{CharacterSession, ListedLevels};
use crate::config::{Config, RuleModule};
use crate::death_zen::DeathZen;
use crate::login::{LoginAttempts, LoginRefusal, LoginService};
use crate::luau_module::Scripts;
use crate::monster_experience::MonsterExperienceRule;
use crate::move_command::{ChatCommand, MoveService};
use crate::presence::{Candidate, Cut, OpenPresence, Presence, PresenceSession, VaultPlayerUnavailable};
use crate::protocol_trace::Peer;
use crate::registry::Presence as RegistryPresence;
use ::game::{KillRates, ProgressionRules};
use std::path::PathBuf;

use crate::characters::classes::Classes;
use crate::revision::{GameRevision, Published};
use crate::staff_command::StaffCommand;
use crate::vault_command::{self, VaultCommand};
use crate::vault_fee::VaultFees;
use crate::world_thread::stats::refused_stat;
use crate::world_thread::{ConnectionIdentity, WorldHandle};
use protocol::profiles::custom_1_02_09::game::Notice;
use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use storage::Database;
use tokio::sync::watch;
use tokio_util::task::AbortOnDropHandle;

use ::game::Stat;
use protocol::profiles::custom_1_02_09::game::{self, ClientMessage, Hello, LoginResult};
use protocol::{Kind, Packet, TextEncoding};
use runtime::{CloseReason, Flow, ObserveOutput, Outbox, Session};
use tracing::error;

mod exit;
mod party;

const FIRST_PLAYER: usize = 4800;
const LAST_PLAYER: usize = 0x7fff;
pub(crate) const MAX_CONNECTIONS: usize = LAST_PLAYER - FIRST_PLAYER + 1;

pub(crate) struct Place {
    _permit: tokio::sync::OwnedSemaphorePermit,
    registry: watch::Sender<RegistryPresence>,
}

impl Place {
    pub(crate) fn can_transfer(&self) -> bool {
        self.registry.borrow().is_accepting_players
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.registry
            .send_modify(|row| row.player_count = row.player_count.saturating_sub(1));
    }
}

pub(super) struct SessionRules {
    moves: Option<MoveService>,
    refused_name_parts: Vec<String>,
    vault_fees: VaultFees,
    death_zen: DeathZen,
    rates: KillRates,
    experience: Arc<MonsterExperienceRule>,
    progression: Option<ProgressionRules>,
    /// The modules that were read, in order: two equal lists decide the same.
    sources: Vec<(PathBuf, String)>,
}

impl SessionRules {
    /// What the death Zen rule was prepared from, to compare a later reading with.
    pub(super) fn death_script(&self) -> Option<String> {
        self.death_zen.source().map(str::to_owned)
    }

    /// The bytes the staff permissions were built from, to compare a later reading with.
    pub(super) fn staff_roles(&self) -> Option<Vec<u8>> {
        let source = self.moves.as_ref().and_then(MoveService::staff_source);
        source.map(|source| source.as_bytes().to_vec())
    }

    /// The rule the simulation starts with; a `reload` publishes the ones after it.
    pub(super) fn experience_rule(&self) -> Arc<MonsterExperienceRule> {
        Arc::clone(&self.experience)
    }
}

pub(super) struct GameServices {
    characters: crate::characters::CharacterService,
    playing: crate::playing::PlayingService,
    published: Arc<Published>,
}

impl GameServices {
    #[cfg(test)]
    pub(super) fn prepare_rules(config: &Config, generation: &content::Generation) -> Result<SessionRules, String> {
        Self::prepare_rules_from(config, generation, &Scripts::of(&config.world.generation))
    }

    /// Fails on the first invalid rate or rule, leaving nothing to serve.
    pub(super) fn prepare_rules_from(
        config: &Config,
        generation: &content::Generation,
        scripts: &Scripts,
    ) -> Result<SessionRules, String> {
        let refused_name_parts = config.client.effective_refused_name_parts(&generation.protocol)?;
        let rates = crate::preparation::kill_rates(generation)?;
        let (moves, vault_fees) = Self::prepare_reloadable(config, scripts, generation)?;
        let experience = Self::prepare_experience(config, scripts, generation)
            .map_err(|error| format!("monster experience: {error}"))?;
        // Taken before the death rule, which only a restart replaces.
        let sources = scripts.reads();
        // Keep last: only its failed reading leaves the world open, and a later rule would reread that file.
        let death_zen = Self::prepare_death_zen(config, scripts, generation)?;
        Ok(SessionRules {
            moves,
            refused_name_parts,
            vault_fees,
            death_zen,
            rates,
            experience,
            progression: generation.game_rules().progression.clone(),
            sources,
        })
    }

    /// The rules that a `reload` can replace while the world runs.
    pub(super) fn prepare_reloadable(
        config: &Config,
        scripts: &Scripts,
        generation: &content::Generation,
    ) -> Result<(Option<MoveService>, VaultFees), String> {
        let moves = Self::prepare_moves(config, scripts, generation)
            .map_err(|error| format!("/move: {}{error}", config.move_origin(&error)))?;
        let vault_fees = VaultFees::prepare(&config.vaults, scripts).map_err(|error| {
            let origin = config.module_origin(RuleModule::VaultFee);
            format!("vault withdrawal fees: {origin}{error}")
        })?;
        Ok((moves, vault_fees))
    }

    fn prepare_death_zen(
        config: &Config,
        scripts: &Scripts,
        generation: &content::Generation,
    ) -> Result<DeathZen, String> {
        let origin = config.module_origin(RuleModule::DeathZen);
        DeathZen::prepare(
            config.death_zen_module.as_ref(),
            scripts,
            generation.game_rules().death.as_ref(),
            config.vaults.extra_count,
        )
        .map(|rule| rule.declared_at(&origin))
        .map_err(|error| format!("death Zen loss: {origin}{error}"))
    }

    /// The mandatory rule, part of every revision.
    pub(super) fn prepare_experience(
        config: &Config,
        scripts: &Scripts,
        generation: &content::Generation,
    ) -> Result<Arc<MonsterExperienceRule>, String> {
        let classes = generation.classes.iter().map(|class| class.key.0.clone()).collect();
        MonsterExperienceRule::prepare(scripts, &config.limits.monster_experience, classes)
            .map(Arc::new)
            .map_err(|error| format!("profile {}: {error}", config.world.game_profile))
    }

    fn prepare_moves(
        config: &Config,
        scripts: &Scripts,
        generation: &content::Generation,
    ) -> Result<Option<MoveService>, String> {
        let Some(rules) = config.commands.movement.as_ref() else {
            return Ok(None);
        };
        let world_id = u16::try_from(config.world.id).map_err(|_| "commands.move requires a nonnegative world id")?;
        MoveService::prepare(rules, scripts, generation, world_id, config.client.text_encoding)
    }

    pub(super) fn new(
        config: &Config,
        generation: &content::Generation,
        database: Database,
        world: WorldHandle,
        rules: SessionRules,
    ) -> Result<Self, regex::Error> {
        rules.death_zen.report_unloaded();
        let published = Published::new(GameRevision {
            number: 1,
            rates: rules.rates,
            sources: rules.sources,
            classes: Classes::from(&generation.classes[..]),
            moves: rules.moves,
            vault_fees: rules.vault_fees,
            experience: rules.experience,
            progression: rules.progression,
        });
        Ok(Self {
            characters: crate::characters::CharacterService::new(
                database.clone(),
                published.clone(),
                generation,
                config,
                rules.refused_name_parts,
            )?,
            playing: crate::playing::PlayingService::new(
                database,
                generation,
                config,
                world,
                (published.clone(), rules.death_zen),
            ),
            published,
        })
    }

    /// The revision in force, which a `reload` replaces.
    pub(super) fn published(&self) -> Arc<Published> {
        self.published.clone()
    }
}

pub(super) struct Services {
    pub(super) accepting: tokio_util::sync::CancellationToken,
    registry: watch::Sender<RegistryPresence>,
    login: Arc<LoginService>,
    game: Arc<GameServices>,
    pub(super) presence: Presence,
    duplicate_notice: Notice,
    version: String,
    encoding: TextEncoding,
    login_timeout: Duration,
    leave_delay: Duration,
    leave_notice: String,
}

impl Services {
    fn waiting_for_database(&self) -> bool {
        !self.accepting.is_cancelled() && !self.registry.borrow().is_accepting_players
    }

    fn try_admit(&self) -> Option<Place> {
        let permit = self.login.try_admit()?;
        let admitted = self.registry.send_if_modified(|row| {
            if !row.is_accepting_players {
                return false;
            }
            row.player_count += 1;
            true
        });
        admitted.then(|| Place {
            _permit: permit,
            registry: self.registry.clone(),
        })
    }

    pub(super) fn new(
        config: &Config,
        registry: watch::Sender<RegistryPresence>,
        database: Database,
        (world, run): (WorldHandle, storage::RunId),
        game: Arc<GameServices>,
    ) -> Self {
        Self {
            accepting: tokio_util::sync::CancellationToken::new(),
            presence: Presence::new(
                database.clone(),
                (
                    storage::WorldId::new(config.world.id),
                    run,
                    config.world.required_vip.clone(),
                    Arc::clone(&game.playing.travel_denied_ranks),
                ),
                world,
                config.into(),
                registry.subscribe(),
            ),
            game,
            registry,
            duplicate_notice: Notice {
                text: config.presence.duplicate_notice.clone(),
            },
            login: Arc::new(LoginService::new(database, config)),
            version: config.client.version.clone(),
            encoding: config.client.text_encoding,
            login_timeout: config.login.timeout(),
            leave_delay: Duration::from_secs(config.presence.leave_seconds.get()),
            leave_notice: config.presence.leave_notice.clone(),
        }
    }
}

struct Slots {
    available: Vec<u16>,
    connected: BTreeMap<u16, Client>,
    tracing_enabled: bool,
}

struct Client {
    outbox: Outbox,
    trace: Option<Arc<Peer>>,
}

#[derive(Clone)]
pub(super) struct Clients(Arc<Mutex<Slots>>);

impl Clients {
    pub(super) fn new(tracing_enabled: bool) -> Self {
        Self(Arc::new(Mutex::new(Slots {
            available: (FIRST_PLAYER..=LAST_PLAYER)
                .rev()
                .filter_map(|index| u16::try_from(index).ok())
                .collect(),
            connected: BTreeMap::new(),
            tracing_enabled,
        })))
    }

    pub(super) fn connect(&self, address: IpAddr, outbox: Outbox, services: Arc<Services>) -> GameSession {
        let mut slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let index = slots.available.pop();
        let trace = index
            .filter(|_| slots.tracing_enabled)
            .map(|_| Arc::new(Peer::default()));
        if let Some(index) = index {
            slots.connected.insert(
                index,
                Client {
                    outbox: outbox.clone(),
                    trace: trace.clone(),
                },
            );
        } else {
            outbox.close();
        }
        let pending = outbox.clone();
        let expires = tokio::time::Instant::now() + services.login_timeout;
        let deadline = tokio::time::sleep_until(expires);
        let timeout = AbortOnDropHandle::new(tokio::spawn(async move {
            deadline.await;
            pending.close();
        }));
        GameSession {
            slot: index.map(|index| {
                PlayerSlot(Arc::new(Reservation {
                    clients: self.clone(),
                    index,
                }))
            }),
            outbox,
            services,
            address,
            last_message: None,
            trace,
            listed: ListedLevels::default(),
            exit: exit::Exit::None,
            state: State::Greeted {
                attempts: LoginAttempts::default(),
                expires,
                _timeout: timeout,
            },
        }
    }

    fn disconnect(&self, index: u16) {
        let mut slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(client) = slots.connected.remove(&index) {
            client.outbox.close();
        }
    }

    pub(super) fn outboxes(&self) -> Vec<Outbox> {
        let slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        slots.connected.values().map(|client| client.outbox.clone()).collect()
    }

    pub(super) fn trace_target(&self, name: &str) -> Option<(Arc<Peer>, u64)> {
        let slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        slots
            .connected
            .values()
            .filter_map(|client| client.trace.as_ref())
            .find_map(|peer| peer.entry_for(name).map(|entry| (Arc::clone(peer), entry)))
    }
}

struct Reservation {
    clients: Clients,
    index: u16,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut slots = self.clients.0.lock().unwrap_or_else(PoisonError::into_inner);
        slots.available.push(self.index);
    }
}

/// The greeting index stays reserved while the character is visible without its connection.
#[derive(Clone)]
pub struct PlayerSlot(Arc<Reservation>);

impl PlayerSlot {
    pub fn index(&self) -> u16 {
        self.0.index
    }
}

pub(super) struct GameSession {
    slot: Option<PlayerSlot>,
    outbox: Outbox,
    address: IpAddr,
    services: Arc<Services>,
    last_message: Option<u8>,
    trace: Option<Arc<Peer>>,
    listed: ListedLevels,
    state: State,
    exit: exit::Exit,
}

enum State {
    Greeted {
        attempts: LoginAttempts,
        expires: tokio::time::Instant,
        _timeout: AbortOnDropHandle<()>,
    },
    LoggedIn(
        PresenceSession,
        storage::AccountForLogin,
        Option<crate::playing::Playing>,
    ),
    Closed,
}

impl Drop for GameSession {
    fn drop(&mut self) {
        if let Some(peer) = &self.trace {
            peer.left("connection dropped");
        }
        if let Some(slot) = &self.slot {
            slot.0.clients.disconnect(slot.index());
        }
    }
}

impl Session for GameSession {
    fn output_observer(&self) -> Option<Arc<dyn ObserveOutput>> {
        self.trace.clone().map(|peer| -> Arc<dyn ObserveOutput> { peer })
    }

    fn greeting(&mut self) -> Vec<Packet> {
        let Some(player_index) = self.slot.as_ref().map(PlayerSlot::index) else {
            return Vec::new();
        };
        let greeting = Hello {
            result: 1,
            player_index,
            version: self.services.version.clone(),
        };
        match greeting.write() {
            Ok(packet) => vec![packet],
            Err(problem) => {
                error!(%problem, "cannot write the world greeting");
                Vec::new()
            }
        }
    }

    fn next_deadline(&self) -> Option<tokio::time::Instant> {
        self.exit.deadline()
    }

    fn pause_idle_timeout(&self) -> bool {
        self.exit.deadline().is_some()
    }

    async fn on_deadline(&mut self) -> Flow {
        self.complete_exit().await
    }

    fn cancel_on_disconnect(&self) -> bool {
        matches!(self.state, State::Greeted { .. } | State::LoggedIn(_, _, None))
    }

    fn disconnected(&mut self, reason: CloseReason) {
        if let Some(peer) = &self.trace {
            peer.left(reason.name());
        }
        let cut = Cut::Transport {
            reason,
            last_message: self.last_message,
        };
        if let State::LoggedIn(session, _, _) = std::mem::replace(&mut self.state, State::Closed) {
            session.disconnect(cut);
        } else if let Some(slot) = &self.slot {
            cut.log(slot.index());
        }
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        // A pickup names only a key, so what it may mean is fixed before anything else is done.
        let seen = self.services.game.playing.world.ground_revision();
        self.last_message = Some(packet.code());
        if let State::LoggedIn(session, _, _) = &self.state {
            session.received(packet.code());
        }
        if LoginService::is_request(&packet) {
            return self.log_in(&packet).await;
        }
        if let State::LoggedIn(presence, account, None) = &self.state {
            let characters = &self.services.game.characters;
            let session = CharacterSession {
                account,
                presence,
                address: self.address,
            };
            let _request = presence.handling_character_request();
            match (packet.code(), packet.body().first()) {
                (0xf3, Some(0)) => {
                    self.exit = exit::Exit::None;
                    return characters.list(account.id, &packet, &mut self.listed).await;
                }
                (0xf3, Some(1)) => return characters.create(&session, &packet).await,
                (0xf3, Some(2)) => return characters.delete(&session, &self.services.login, &packet).await,
                _ => {}
            }
        }
        self.game_message(&packet, seen).await
    }
}

impl GameSession {
    async fn game_message(&mut self, packet: &Packet, seen: u64) -> Flow {
        let discard_bad_chat =
            packet.kind() == Kind::C1 && packet.code() == 0x00 && matches!(self.state, State::LoggedIn(_, _, Some(_)));
        match game::read(packet, self.services.encoding) {
            Ok(Some(message)) => {
                let ignored = self.exit.in_flight(&message);
                if let Some(peer) = &self.trace {
                    peer.received(packet, &message, ignored);
                }
                if ignored {
                    return Flow::Ignore;
                }
                self.dispatch_game_message(message, seen).await
            }
            Ok(None) => Flow::Ignore,
            Err(_) if discard_bad_chat => Flow::Ignore,
            Err(_) => {
                if let Some(peer) = &self.trace {
                    peer.read_error(packet);
                }
                Flow::Close(CloseReason::BadPacket)
            }
        }
    }

    async fn dispatch_game_message(&mut self, message: ClientMessage, seen: u64) -> Flow {
        match message {
            message @ (ClientMessage::ActionRequest(_)
            | ClientMessage::Walk(_)
            | ClientMessage::Attack(_)
            | ClientMessage::SkillAttack(_)
            | ClientMessage::AreaSkill(_)
            | ClientMessage::AreaSkillHits(_)) => self.movement_message(message).await,
            ClientMessage::SelectCharacter(request) => self.enter(&request.name).await,
            ClientMessage::SaveClientSettings(request) => self.save_settings(request.settings).await,
            message @ (ClientMessage::MoveItem(_)
            | ClientMessage::DropItem(_)
            | ClientMessage::PickUpItem(_)
            | ClientMessage::BuyItem(_)
            | ClientMessage::SellItem(_)
            | ClientMessage::UseItem(_)
            | ClientMessage::RepairItem(_)) => self.item_request(message, seen).await,
            ClientMessage::AddStatPoint(request) => self.add_stat_point(request).await,
            message @ (ClientMessage::TradeInvite(_)
            | ClientMessage::TradeAnswer(_)
            | ClientMessage::TradeCancel(_)
            | ClientMessage::TradeConfirm(_)
            | ClientMessage::TradeZenOffer(_)) => self.trade_message(message).await,
            ClientMessage::Chat(chat) => self.chat(&chat.text).await,
            message @ (ClientMessage::TalkToNpc(_)
            | ClientMessage::CloseShop(_)
            | ClientMessage::CloseVault(_)
            | ClientMessage::VaultPinAction(_)
            | ClientMessage::VaultZenRequest(_)) => self.dispatch_npc_message(message).await,
            message => self.immediate_message(&message),
        }
    }

    /// Answers what needs no waiting, and closes on a message that no dispatch claims.
    fn immediate_message(&mut self, message: &ClientMessage) -> Flow {
        match message {
            ClientMessage::Keepalive(_) => Flow::Reply(Vec::new()),
            ClientMessage::CloseRequest(request) => self.request_exit(request.mode),
            ClientMessage::QuestStateRequest(_) => self.quest_state(),
            ClientMessage::PingReply(_) => self.ping_reply(),
            ClientMessage::Teleport(request) => self.teleport(request),
            ClientMessage::PartyRequest(_)
            | ClientMessage::PartyAnswer(_)
            | ClientMessage::PartyListRequest(_)
            | ClientMessage::PartyLeave(_) => self.party_message(message),
            _ => Flow::Close(CloseReason::BadPacket),
        }
    }

    async fn movement_message(&self, message: ClientMessage) -> Flow {
        match message {
            ClientMessage::ActionRequest(request) => self.turn(request).await,
            ClientMessage::Walk(request) => self.walk(request).await,
            ClientMessage::Attack(request) => self.attack(request).await,
            ClientMessage::SkillAttack(request) => self.cast(request).await,
            ClientMessage::AreaSkill(request) => self.announce_area(request).await,
            ClientMessage::AreaSkillHits(request) => self.area_hits(request).await,
            _ => Flow::Ignore,
        }
    }

    fn teleport(&self, request: &game::Teleport) -> Flow {
        // A gate request waits for a gate table; only the skill, gate 0, is answered.
        if request.gate != 0 {
            return Flow::Ignore;
        }
        let (State::LoggedIn(_, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        let to = ::game::Cell {
            x: request.x,
            y: request.y,
        };
        self.services.game.playing.teleport(playing, slot.index(), to)
    }

    async fn trade_message(&self, message: ClientMessage) -> Flow {
        match message {
            ClientMessage::TradeInvite(request) => self.trade_invite(request.target).await,
            ClientMessage::TradeAnswer(request) => self.trade_answer(request.answer).await,
            ClientMessage::TradeCancel(_) => self.trade_cancel().await,
            ClientMessage::TradeConfirm(request) => self.trade_confirm(request.confirmed).await,
            ClientMessage::TradeZenOffer(request) => self.trade_zen(request.zen).await,
            _ => Flow::Ignore,
        }
    }

    async fn trade_invite(&self, target: u16) -> Flow {
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        if !self.services.presence.economy_open() || self.exit.deadline().is_some() {
            return Flow::Ignore;
        }
        let world = &self.services.game.playing.world;
        let player = playing.player;
        let index = slot.index();
        let outbox = self.outbox.clone();
        if !world.invite_trade_bound(player, index, outbox.clone(), target).await {
            return Flow::Ignore;
        }
        let peers = world.trade_peers(player, index, outbox.clone()).await;
        let reservation = match peers {
            Some(peers) => peers.reserve(presence.trade_timeout()).await,
            None => None,
        };
        let published = match reservation {
            Some(reservation) => {
                world
                    .publish_trade_invite(player, index, outbox.clone(), reservation)
                    .await
            }
            None => false,
        };
        if !published {
            world.cancel_trade_bound(player, index, outbox).await;
        }
        Flow::Ignore
    }

    async fn trade_answer(&self, answer: u8) -> Flow {
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        if self.exit.deadline().is_some() {
            return Flow::Ignore;
        }
        let world = &self.services.game.playing.world;
        let player = playing.player;
        let index = slot.index();
        let outbox = self.outbox.clone();
        if answer == 0 {
            world.decline_trade(player, index, outbox);
            return Flow::Ignore;
        }
        if answer != 1 || !self.services.presence.economy_open() {
            return Flow::Ignore;
        }
        if let Some(peers) = world.trade_peers(player, index, outbox.clone()).await
            && let Some(reservation) = peers.reserve(presence.trade_timeout()).await
        {
            world.accept_reserved_trade(player, index, outbox, reservation).await;
        }
        Flow::Ignore
    }

    async fn trade_zen(&self, zen: u32) -> Flow {
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        if self.exit.deadline().is_some() || !self.services.presence.economy_open() {
            return Flow::Ignore;
        }
        let world = &self.services.game.playing.world;
        let actor = (playing.player, slot.index(), self.outbox.clone());
        if let Some(peers) = world.trade_peers(actor.0, actor.1, actor.2.clone()).await
            && let Some(candidate) = peers.balance_for_offer(actor.0, presence.trade_timeout()).await
        {
            world.offer_trade_zen(
                actor,
                peers.id,
                candidate,
                (zen, self.services.game.playing.trade_offer_zen_max),
            );
        }
        Flow::Ignore
    }

    async fn trade_confirm(&self, confirmed: u8) -> Flow {
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        // Withdrawing adds no commitment, so it stays open while leaving or with the economy suspended.
        let blocked = self.exit.deadline().is_some() || !self.services.presence.economy_open();
        if confirmed > 1 || (confirmed == 1 && blocked) {
            return Flow::Ignore;
        }
        let world = &self.services.game.playing.world;
        let actor = (playing.player, slot.index(), self.outbox.clone());
        if let Some(peers) = world.trade_peers(actor.0, actor.1, actor.2.clone()).await {
            let player = actor.0;
            if let Some(plan) = world.confirm_trade(actor, peers.id, confirmed == 1).await {
                presence.start_trade_confirmation(
                    world.clone(),
                    peers,
                    (player, plan),
                    u64::from(self.services.game.playing.trade_balance_max),
                );
            }
        }
        Flow::Ignore
    }

    async fn trade_cancel(&self) -> Flow {
        let (State::LoggedIn(_, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        self.services
            .game
            .playing
            .world
            .cancel_trade_bound(playing.player, slot.index(), self.outbox.clone())
            .await;
        Flow::Ignore
    }

    fn ping_reply(&self) -> Flow {
        match &self.state {
            State::LoggedIn(session, _, _) => {
                session.pong();
                Flow::Reply(Vec::new())
            }
            _ => Flow::Close(CloseReason::BadPacket),
        }
    }

    async fn vault_pin_action(&self, action: game::VaultPinAction) -> Flow {
        let (State::LoggedIn(presence, account, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        if self.exit.deadline().is_some() {
            return Flow::Ignore;
        }
        let live = match presence.vault_action_guard().await {
            Ok(live) => live,
            Err(VaultPlayerUnavailable::Inactive) => return Flow::Ignore,
            Err(VaultPlayerUnavailable::Busy) => return self.database_unavailable(),
        };
        if !live.is_current() {
            return Flow::Ignore;
        }
        let Ok(lease) = self
            .services
            .game
            .playing
            .world
            .reserve_vault_action(playing.player, slot.index(), false)
            .await
        else {
            return Flow::Ignore;
        };
        let personal_code_verified = if action.action == 1 || action.action == 2 {
            let code = personal_code_secret(&action.personal_code);
            match self
                .services
                .login
                .verify_personal_code(code, account, self.address)
                .await
            {
                Ok(verified) => verified,
                Err(_) => return self.database_unavailable(),
            }
        } else {
            false
        };
        let _request = presence.handling_character_request();
        self.services
            .game
            .playing
            .vault_pin_action(
                presence,
                playing,
                &lease,
                crate::playing::VerifiedVaultPinAction {
                    action,
                    personal_code_verified,
                    live,
                },
            )
            .await
    }

    fn database_unavailable(&self) -> Flow {
        self.services
            .login
            .database_notice()
            .map(|packet| Flow::Reply(vec![packet]))
            .unwrap_or(Flow::Close(CloseReason::CannotSend))
    }

    async fn vault_zen_request(&self, request: game::VaultZenRequest) -> Flow {
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        if self.exit.deadline().is_some() {
            return Flow::Ignore;
        }
        let _request = presence.handling_character_request();
        self.services
            .game
            .playing
            .vault_zen_transfer(presence, playing, slot.index(), request)
            .await
    }

    async fn vault_item_move(&self, request: game::MoveItem) -> Flow {
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        if self.exit.deadline().is_some() {
            return Flow::Ignore;
        }
        let _request = presence.handling_character_request();
        self.services
            .game
            .playing
            .vault_item_transfer(presence, playing, slot.index(), request)
            .await
    }

    fn quest_state(&self) -> Flow {
        if matches!(self.state, State::LoggedIn(_, _, Some(_))) {
            crate::playing::PlayingService::quests()
        } else {
            Flow::Close(CloseReason::BadPacket)
        }
    }

    fn npc_command(&self, command: crate::world_thread::NpcCommand) -> Flow {
        let (State::LoggedIn(_, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        if self.exit.deadline().is_some() {
            return Flow::Ignore;
        }
        let _ =
            self.services
                .game
                .playing
                .world
                .send(crate::world_thread::ToWorld::Npc(crate::world_thread::NpcRequest {
                    player: playing.player,
                    player_index: slot.index(),
                    command,
                }));
        Flow::Ignore
    }

    fn close_npc_window(&self, message: ClientMessage) -> Flow {
        let command = match message {
            ClientMessage::CloseShop(_) => crate::world_thread::NpcCommand::CloseShop,
            ClientMessage::CloseVault(_) => crate::world_thread::NpcCommand::CloseVault,
            _ => return Flow::Ignore,
        };
        self.npc_command(command)
    }

    async fn dispatch_npc_message(&self, message: ClientMessage) -> Flow {
        match message {
            ClientMessage::TalkToNpc(request) => self.talk_to_npc(request.index).await,
            message @ (ClientMessage::CloseShop(_) | ClientMessage::CloseVault(_)) => self.close_npc_window(message),
            ClientMessage::VaultPinAction(action) => self.vault_pin_action(action).await,
            ClientMessage::VaultZenRequest(request) => self.vault_zen_request(request).await,
            _ => Flow::Ignore,
        }
    }

    async fn walk(&self, request: game::Walk) -> Flow {
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        self.services
            .game
            .playing
            .walk(presence, playing, slot.index(), request)
            .await
    }

    async fn shop_request(&self, request: crate::presence::shop::ShopRequest) -> Flow {
        let (State::LoggedIn(presence, _, Some(_)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        let _request = presence.handling_character_request();
        let open = self.services.presence.economy_open() && self.exit.deadline().is_none();
        presence.shop_request(request, slot.index(), open).await
    }

    async fn use_item(&self, request: game::UseItem) -> Flow {
        let (State::LoggedIn(presence, _, Some(_)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        let _request = presence.handling_character_request();
        // A player on the way out is told that nothing was used.
        let open = self.services.presence.economy_open() && self.exit.deadline().is_none();
        let rules = self.services.game.playing.use_rules();
        presence.use_item(request, rules, slot.index(), open).await
    }

    async fn repair_request(&self, request: game::RepairItem) -> Flow {
        let (State::LoggedIn(presence, _, Some(_)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        let _request = presence.handling_character_request();
        let open = self.services.presence.economy_open() && self.exit.deadline().is_none();
        presence.repair_request(request, slot.index(), open).await
    }

    async fn add_stat_point(&self, request: game::AddStatPoint) -> Flow {
        let (State::LoggedIn(presence, _, Some(_)), Some(slot)) = (&self.state, &self.slot) else {
            return refused_stat();
        };
        let _request = presence.handling_character_request();
        match Stat::from_code(request.stat) {
            Some(stat) if self.exit.deadline().is_none() => presence.add_stat_point(stat, slot.index()).await,
            _ => refused_stat(),
        }
    }

    async fn item_request(&self, message: ClientMessage, seen: u64) -> Flow {
        match message {
            ClientMessage::MoveItem(request) => self.move_item(request).await,
            ClientMessage::DropItem(request) => self.drop_ground_item(request).await,
            ClientMessage::UseItem(request) => self.use_item(request).await,
            ClientMessage::PickUpItem(request) => self.pick_up_ground_item(request, seen).await,
            ClientMessage::BuyItem(request) => {
                self.shop_request(crate::presence::shop::ShopRequest::Buy(request.slot))
                    .await
            }
            ClientMessage::SellItem(request) => {
                self.shop_request(crate::presence::shop::ShopRequest::Sell(request.slot))
                    .await
            }
            ClientMessage::RepairItem(request) => self.repair_request(request).await,
            _ => Flow::Close(CloseReason::BadPacket),
        }
    }

    async fn move_item(&self, request: game::MoveItem) -> Flow {
        if request.source_container == 2 || request.target_container == 2 {
            return self.vault_item_move(request).await;
        }
        if request.source_container == 0 && request.target_container == 1 {
            return self.trade_item(request).await;
        }
        if request.source_container == 1 && request.target_container <= 1 {
            return self.trade_move_offered(request).await;
        }
        let State::LoggedIn(presence, _, Some(_)) = &self.state else {
            return Flow::Close(CloseReason::BadPacket);
        };
        let _request = presence.handling_character_request();
        let open = self.services.presence.economy_open() && self.exit.deadline().is_none();
        presence.move_item(request, open).await
    }

    async fn trade_item(&self, request: game::MoveItem) -> Flow {
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Self::trade_item_refused();
        };
        if self.exit.deadline().is_some() || !self.services.presence.economy_open() {
            return Self::trade_item_refused();
        }
        let world = &self.services.game.playing.world;
        let actor = (playing.player, slot.index(), self.outbox.clone());
        let Some(peers) = world.trade_peers(actor.0, actor.1, actor.2.clone()).await else {
            return Self::trade_item_refused();
        };
        let Some(candidate) = peers
            .item_for_offer(actor.0, request.source_slot, &request.item, presence.trade_timeout())
            .await
        else {
            return Self::trade_item_refused();
        };
        if world
            .offer_trade_item(actor, peers.id, candidate, request.target_slot)
            .await
        {
            Flow::Ignore
        } else {
            Self::trade_item_refused()
        }
    }

    async fn trade_move_offered(&self, request: game::MoveItem) -> Flow {
        let (State::LoggedIn(_, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Self::trade_item_refused();
        };
        if self.exit.deadline().is_some() || !self.services.presence.economy_open() {
            return Self::trade_item_refused();
        }
        let world = &self.services.game.playing.world;
        let actor = (playing.player, slot.index(), self.outbox.clone());
        let Some(peers) = world.trade_peers(actor.0, actor.1, actor.2.clone()).await else {
            return Self::trade_item_refused();
        };
        if world.move_offered_item(actor, peers.id, request).await {
            Flow::Ignore
        } else {
            Self::trade_item_refused()
        }
    }

    fn trade_item_refused() -> Flow {
        let result = game::MoveItemResult {
            result: 0xff,
            slot: 0,
            item: vec![0; 7],
        };
        result
            .write()
            .map_or(Flow::Close(CloseReason::CannotSend), |packet| Flow::Reply(vec![packet]))
    }

    async fn drop_ground_item(&self, request: game::DropItem) -> Flow {
        let (State::LoggedIn(presence, _, Some(_)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        let _request = presence.handling_character_request();
        let open = self.services.presence.economy_open() && self.exit.deadline().is_none();
        presence.drop_ground_item(request, slot.index(), open).await
    }

    async fn pick_up_ground_item(&self, request: game::PickUpItem, seen: u64) -> Flow {
        let (State::LoggedIn(presence, _, Some(_)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        let _request = presence.handling_character_request();
        let open = self.services.presence.economy_open() && self.exit.deadline().is_none();
        presence.pick_up_ground_item(request, slot.index(), open, seen).await
    }

    async fn turn(&self, request: game::ActionRequest) -> Flow {
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        self.services
            .game
            .playing
            .turn(presence, playing, slot.index(), request)
            .await
    }

    async fn attack(&self, request: game::Attack) -> Flow {
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        self.services
            .game
            .playing
            .attack(presence, playing, slot.index(), request)
            .await
    }

    async fn cast(&self, request: game::SkillAttack) -> Flow {
        // The original drops a skill once the exit countdown runs.
        if self.exit.deadline().is_some() {
            return Flow::Ignore;
        }
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        self.services
            .game
            .playing
            .cast(presence, playing, slot.index(), request)
            .await
    }

    async fn announce_area(&self, request: game::AreaSkill) -> Flow {
        if self.exit.deadline().is_some() {
            return Flow::Ignore;
        }
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        self.services
            .game
            .playing
            .announce_area(presence, playing, slot.index(), request)
            .await
    }

    async fn area_hits(&self, request: game::AreaSkillHits) -> Flow {
        if self.exit.deadline().is_some() {
            return Flow::Ignore;
        }
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        self.services
            .game
            .playing
            .area_hits(presence, playing, slot.index(), request)
            .await
    }

    async fn chat(&mut self, text: &str) -> Flow {
        if self.exit.deadline().is_some() {
            return Flow::Ignore;
        }
        match vault_command::parse(text) {
            Some(VaultCommand::Select(position)) => return self.select_vault(position).await,
            Some(VaultCommand::Invalid) => return self.notice(vault_command::usage()),
            None => {}
        }
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        let actor = ConnectionIdentity {
            player: playing.player,
            index: slot.index(),
        };
        let game = &self.services.game;
        if let Some(command) = StaffCommand::parse(text) {
            let _request = presence.handling_character_request();
            let outcome = command.execute(&game.playing.world, presence, actor).await;
            return self.notice(outcome);
        }
        // The filter in force now decides, whatever is published while it runs.
        let revision = game.published.current();
        let Some(moves) = revision.moves.as_ref() else {
            return Flow::Ignore;
        };
        let _request = presence.handling_character_request();
        moves
            .chat(
                &game.playing.world,
                presence,
                ChatCommand {
                    actor,
                    text,
                    encoding: self.services.encoding,
                },
            )
            .await
    }

    async fn select_vault(&self, position: u16) -> Flow {
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        self.services
            .game
            .playing
            .select_vault(presence, playing.player, slot.index(), position)
            .await
    }

    async fn talk_to_npc(&self, npc_index: u16) -> Flow {
        let (State::LoggedIn(presence, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        let index = slot.index();
        match self
            .services
            .game
            .playing
            .world
            .talk_to_npc(playing.player, index, npc_index)
            .await
        {
            crate::world_thread::NpcTalkResult::ShopOpened => Flow::Ignore,
            crate::world_thread::NpcTalkResult::VaultReserved(opening) => {
                self.services
                    .game
                    .playing
                    .open_vault(presence, playing, index, opening)
                    .await
            }
            crate::world_thread::NpcTalkResult::ReputationDenied(service) => {
                self.notice(crate::reputation::service_refusal(service))
            }
            crate::world_thread::NpcTalkResult::Rejected => Flow::Ignore,
        }
    }

    fn notice(&self, text: &str) -> Flow {
        match (Notice { text: text.to_owned() }).write(self.services.encoding) {
            Ok(packet) => Flow::Reply(vec![packet]),
            Err(_) => Flow::Close(CloseReason::CannotSend),
        }
    }

    async fn save_settings(&self, settings: Vec<u8>) -> Flow {
        let State::LoggedIn(presence, _, Some(playing)) = &self.state else {
            return Flow::Close(CloseReason::BadPacket);
        };
        let _request = presence.handling_character_request();
        self.services
            .game
            .playing
            .save_settings(presence, playing, settings, self.next_deadline())
            .await
    }

    async fn enter(&mut self, name: &str) -> Flow {
        let (State::LoggedIn(session, _, playing @ None), Some(slot)) = (&mut self.state, &self.slot) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        let _request = session.handling_character_request();
        match self
            .services
            .game
            .playing
            .enter(session, slot.clone(), self.outbox.clone(), (name, self.listed.of(name)))
            .await
        {
            Ok(player) => {
                self.exit = exit::Exit::None;
                self.listed.forget(name);
                *playing = Some(player);
                if let Some(peer) = &self.trace {
                    peer.entered(name);
                }
                Flow::Reply(Vec::new())
            }
            Err(flow) => flow,
        }
    }

    async fn log_in(&mut self, packet: &Packet) -> Flow {
        let State::Greeted { attempts, expires, .. } = &mut self.state else {
            return Flow::Close(CloseReason::BadPacket);
        };
        if self.services.waiting_for_database() {
            return self.refuse_login(LoginRefusal::DatabaseUnavailable);
        }
        let service = &self.services.login;
        let result = service.authenticate(packet, self.address, attempts).await;
        if tokio::time::Instant::now() >= *expires || self.outbox.is_closed() {
            return Flow::Close(CloseReason::NeverAsked);
        }
        match result {
            Ok(_) if self.services.waiting_for_database() => self.refuse_login(LoginRefusal::DatabaseUnavailable),
            Ok(authenticated) => self.open_session(authenticated.account).await,
            Err(reason) => self.refuse_login(reason),
        }
    }

    async fn open_session(&mut self, account: storage::AccountForLogin) -> Flow {
        let Some(slot) = &self.slot else {
            return Flow::Close(CloseReason::Refused);
        };
        let Ok(notice) = self.services.duplicate_notice.write(self.services.encoding) else {
            return Flow::Close(CloseReason::CannotSend);
        };
        let services = self.services.clone();
        let candidate = Candidate {
            outbox: self.outbox.clone(),
            player_index: slot.index(),
            notice,
            admit: Box::new(move || services.try_admit()),
        };
        match self.services.presence.open(account.id, candidate).await {
            Ok(OpenPresence::Opened(session)) => self.finish_login(session, account),
            Ok(OpenPresence::AlreadyOpen) => login_result(3),
            Ok(OpenPresence::VipRequired) => {
                let notice = Notice {
                    text: "VIP membership required".to_owned(),
                };
                if let Ok(packet) = notice.write(self.services.encoding) {
                    let _ = self.outbox.push(packet);
                }
                login_result(10)
            }
            Ok(OpenPresence::Full) => self.admission_refusal(),
            Ok(OpenPresence::WorldTaken | OpenPresence::Cancelled) => Flow::Close(CloseReason::Refused),
            Err(problem) => {
                error!(%problem, "cannot open account session");
                self.refuse_login(LoginRefusal::DatabaseUnavailable)
            }
        }
    }

    fn finish_login(&mut self, session: PresenceSession, account: storage::AccountForLogin) -> Flow {
        if self.outbox.is_closed()
            || matches!(&self.state, State::Greeted {expires, ..} if tokio::time::Instant::now() >= *expires)
        {
            return Flow::Close(CloseReason::NeverAsked);
        }
        // A transfer may have waited for the previous character to leave.
        if !self.services.registry.borrow().is_accepting_players {
            return self.admission_refusal();
        }
        session.received(0xf1);
        self.state = State::LoggedIn(session, account, None);
        login_result(1)
    }

    fn admission_refusal(&self) -> Flow {
        if self.services.waiting_for_database() {
            self.refuse_login(LoginRefusal::DatabaseUnavailable)
        } else {
            login_result(4)
        }
    }

    fn refuse_login(&self, reason: LoginRefusal) -> Flow {
        let Some(result) = reason.code() else {
            return Flow::Close(CloseReason::BadPacket);
        };
        if matches!(reason, LoginRefusal::DatabaseUnavailable) {
            match self.services.login.database_notice() {
                Ok(notice) => {
                    let _ = self.outbox.push(notice);
                }
                Err(problem) => error!(%problem, "cannot send the database notice"),
            }
        }
        if !reason.closes() {
            return login_result(result);
        }
        if let Ok(packet) = (LoginResult { result }).write() {
            let _ = self.outbox.push(packet);
        }
        Flow::Close(CloseReason::Refused)
    }
}

fn login_result(result: u8) -> Flow {
    match (LoginResult { result }).write() {
        Ok(packet) => Flow::Reply(vec![packet]),
        Err(problem) => {
            error!(%problem, "cannot send the login result");
            Flow::Close(CloseReason::CannotSend)
        }
    }
}

fn personal_code_secret(bytes: &[u8]) -> Option<protocol::profiles::Secret> {
    if bytes.len() != 10 || bytes[7..].iter().any(|byte| *byte != 0) {
        return None;
    }
    let digits = std::str::from_utf8(&bytes[..7]).ok()?;
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(protocol::profiles::Secret::new(digits))
}
