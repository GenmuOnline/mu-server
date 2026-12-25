use std::collections::BTreeSet;
use std::sync::Arc;

use content::Generation;
use game::PlayerId;
use protocol::TextEncoding;
use protocol::profiles::custom_1_02_09::game::Notice;
use runtime::{CloseReason, Flow};
use storage::AccountId;
use tracing::{info, warn};

use crate::config::MoveConfig;
use crate::luau_module::Scripts;
use crate::presence::PresenceSession;
use crate::world_thread::{ConnectionIdentity, WorldHandle};

mod execute;
mod request;
mod roles;
mod rules;
mod startup;

/// The bytes of a permissions file that parses.
pub(crate) fn checked_roles(path: &std::path::Path) -> Result<Vec<u8>, String> {
    roles::Roles::checked_file(path)
}

/// Everything a new list and its destinations must prove without running any module.
pub(crate) fn check_declarations(config: &MoveConfig, generation: &Generation) -> Result<(), String> {
    config.check_aliases()?;
    if config.travel.enabled || config.staff.enabled {
        rules::Destinations::prepare(&config.travel, &generation.maps, &generation.map_keys)?;
    }
    Ok(())
}

/// The module must accept the names of `config`, whether they come from it or from the module.
pub(crate) fn check_names(config: &MoveConfig, scripts: &Scripts, generation: &Generation) -> Result<(), String> {
    MoveRules::check_names(config, scripts, &generation.classes)
}

use execute::Outcome;
use request::{MoveRequest, StaffRequest};
use rules::MoveRules;

const NO_PERMISSION: &str = "GM mode and the player.move permission are required.";
const UNAVAILABLE: &str = "The move could not be confirmed.";

pub(crate) struct MoveService {
    rules: Arc<MoveRules>,
    world_id: u16,
    command_classes: BTreeSet<String>,
}

pub(crate) struct ChatCommand<'a> {
    pub(crate) actor: ConnectionIdentity,
    pub(crate) gm_active: &'a mut bool,
    pub(crate) text: &'a str,
    pub(crate) encoding: TextEncoding,
}

struct MoveActor<'a> {
    presence: &'a PresenceSession,
    world: &'a WorldHandle,
    connection: ConnectionIdentity,
    gm_active: &'a mut bool,
}

enum AdminRequest {
    Staff {
        target: String,
        map: String,
        x: String,
        y: String,
    },
    GmMode {
        requested: Option<bool>,
        active: bool,
    },
}

struct MoveAudit {
    world: u16,
    account: AccountId,
    player: PlayerId,
    request: AdminRequest,
    outcome: &'static str,
}

impl MoveService {
    pub(crate) fn prepare(
        config: &MoveConfig,
        scripts: &Scripts,
        generation: &Generation,
        world_id: u16,
        encoding: TextEncoding,
    ) -> Result<Option<Self>, String> {
        config.check_aliases()?;
        if !config.travel.enabled && !config.staff.enabled {
            return Ok(None);
        }
        let rules = Arc::new(MoveRules::prepare(
            config,
            scripts,
            &generation.maps,
            &generation.map_keys,
            &generation.classes,
        )?);
        let command_classes = generation
            .classes
            .iter()
            .filter(|class| class.command != 0 || class.bp_weights[4] != 0)
            .map(|class| class.key.0.clone())
            .collect();
        let service = Self {
            rules,
            world_id,
            command_classes,
        };
        service.try_filter(generation, &config.module, encoding)?;
        Ok(Some(service))
    }

    /// The text of the permissions file in use, when staff moves are enabled.
    pub(crate) fn staff_source(&self) -> Option<&str> {
        self.rules.staff.as_ref().map(roles::Roles::source)
    }

    /// Permissions only change with a restart, even when the filter is replaced.
    pub(crate) fn keep_staff_of(&mut self, started: &Self) {
        if let Some(rules) = Arc::get_mut(&mut self.rules) {
            rules.staff.clone_from(&started.rules.staff);
        }
    }

    pub(crate) async fn chat(&self, world: &WorldHandle, presence: &PresenceSession, command: ChatCommand<'_>) -> Flow {
        let mut actor = MoveActor {
            presence,
            world,
            connection: command.actor,
            gm_active: command.gm_active,
        };
        let (verb, arguments) = command
            .text
            .split_once(char::is_whitespace)
            .unwrap_or((command.text, ""));
        if verb.eq_ignore_ascii_case("/gm") {
            let result = self.gm_command(&mut actor, arguments.trim()).await;
            return notice(result.unwrap_or_else(|reason| reason).to_owned(), command.encoding);
        }
        let Some(route) = self
            .rules
            .registry
            .resolve(command.text)
            .filter(|route| route.name() == "move")
        else {
            return Flow::Ignore;
        };
        let request = match self.parse_request(&actor, route.arguments()) {
            Ok(request) => request,
            Err(reason) => return notice(reason.to_owned(), command.encoding),
        };
        let mut audit = match request {
            MoveRequest::Travel { .. } => None,
            MoveRequest::Staff(request) => Some(MoveAudit::staff(self.world_id, &actor, request)),
        };
        let result = self.run(&mut actor, command.text, request, &mut audit).await;
        if let Some(audit) = &mut audit {
            audit.outcome = match &result {
                Ok(Outcome::Moved) => "moved",
                Ok(Outcome::Denied(_)) => "denied by rule",
                Ok(Outcome::Reply(_)) => "reply from rule",
                Err(reason) => reason,
            };
        }
        match result {
            Ok(Outcome::Moved) => Flow::Reply(Vec::new()),
            Ok(Outcome::Denied(text) | Outcome::Reply(text)) => notice(text, command.encoding),
            Err(reason) => notice(reason.to_owned(), command.encoding),
        }
    }

    fn parse_request<'a>(&self, actor: &MoveActor<'_>, arguments: &'a str) -> Result<MoveRequest<'a>, &'static str> {
        MoveRequest::parse(arguments).inspect_err(|reason| {
            info!(
                world = self.world_id,
                account = ?actor.presence.account_id(),
                player = ?actor.connection.player,
                ?arguments,
                outcome = reason,
                "invalid move command"
            );
        })
    }

    async fn gm_command(&self, actor: &mut MoveActor<'_>, argument: &str) -> Result<&'static str, &'static str> {
        let requested = if argument.eq_ignore_ascii_case("on") {
            Some(true)
        } else if argument.eq_ignore_ascii_case("off") {
            Some(false)
        } else {
            None
        };
        let mut audit = MoveAudit::new(
            self.world_id,
            actor,
            AdminRequest::GmMode {
                requested,
                active: *actor.gm_active,
            },
        );
        let result = match requested {
            Some(true) => self.enable_gm(actor).await,
            Some(false) => {
                *actor.gm_active = false;
                Ok("GM mode disabled.")
            }
            None => Err("Use /gm on or /gm off."),
        };
        audit.request = AdminRequest::GmMode {
            requested,
            active: *actor.gm_active,
        };
        audit.outcome = result.unwrap_or_else(|reason| reason);
        result
    }

    async fn enable_gm(&self, actor: &mut MoveActor<'_>) -> Result<&'static str, &'static str> {
        if !self.may_move(actor).await? {
            return Err(NO_PERMISSION);
        }
        actor
            .world
            .online_target(actor.connection, None)
            .await
            .map_err(|_| UNAVAILABLE)?
            .ok_or(UNAVAILABLE)?;
        *actor.gm_active = true;
        Ok("GM mode enabled.")
    }

    async fn may_move(&self, actor: &mut MoveActor<'_>) -> Result<bool, &'static str> {
        let Some(roles) = &self.rules.staff else {
            return Ok(false);
        };
        let grants = actor.presence.move_roles().await.map_err(|problem| {
            warn!(?problem, "cannot read movement permissions");
            UNAVAILABLE
        })?;
        let permitted = grants.is_some_and(|grants| roles.may_move(&grants));
        if !permitted {
            *actor.gm_active = false;
        }
        Ok(permitted)
    }
}

impl MoveAudit {
    fn new(world: u16, actor: &MoveActor<'_>, request: AdminRequest) -> Self {
        Self {
            world,
            account: actor.presence.account_id(),
            player: actor.connection.player,
            request,
            outcome: "cancelled",
        }
    }

    fn staff(world: u16, actor: &MoveActor<'_>, request: StaffRequest<'_>) -> Self {
        Self::new(
            world,
            actor,
            AdminRequest::Staff {
                target: request.target.to_owned(),
                map: request.map.to_owned(),
                x: request.x.to_owned(),
                y: request.y.to_owned(),
            },
        )
    }

    fn log_staff(&self, request: StaffRequest<'_>) {
        info!(
            world = self.world,
            account = ?self.account,
            player = ?self.player,
            target = ?request.target,
            map = ?request.map,
            x = ?request.x,
            y = ?request.y,
            outcome = self.outcome,
            "staff move command"
        );
    }

    fn log_gm_mode(&self, requested: Option<bool>, active: bool) {
        info!(
            world = self.world,
            account = ?self.account,
            player = ?self.player,
            ?requested,
            active,
            outcome = self.outcome,
            "GM mode command"
        );
    }
}

impl Drop for MoveAudit {
    fn drop(&mut self) {
        match &self.request {
            AdminRequest::Staff { target, map, x, y } => self.log_staff(StaffRequest { target, map, x, y }),
            AdminRequest::GmMode { requested, active } => self.log_gm_mode(*requested, *active),
        }
    }
}

fn notice(text: String, encoding: TextEncoding) -> Flow {
    let attempted = Notice { text }.write(encoding);
    let packet = attempted.or_else(|problem| {
        warn!(%problem, "cannot encode move notice");
        Notice {
            text: UNAVAILABLE.to_owned(),
        }
        .write(encoding)
    });
    match packet {
        Ok(packet) => Flow::Reply(vec![packet]),
        Err(_) => Flow::Close(CloseReason::CannotSend),
    }
}
