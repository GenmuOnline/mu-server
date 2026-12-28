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

const NO_PERMISSION: &str = "The player.move permission is required.";
const UNAVAILABLE: &str = "The move could not be confirmed.";

pub(crate) struct MoveService {
    rules: Arc<MoveRules>,
    world_id: u16,
    command_classes: BTreeSet<String>,
}

pub(crate) struct ChatCommand<'a> {
    pub(crate) actor: ConnectionIdentity,
    pub(crate) text: &'a str,
    pub(crate) encoding: TextEncoding,
}

struct MoveActor<'a> {
    presence: &'a PresenceSession,
    world: &'a WorldHandle,
    connection: ConnectionIdentity,
}

struct MoveAudit {
    world: u16,
    account: AccountId,
    character: String,
    arguments: String,
    player: PlayerId,
    target: String,
    map: String,
    x: String,
    y: String,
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
        let actor = MoveActor {
            presence,
            world,
            connection: command.actor,
        };
        let Some(route) = self
            .rules
            .registry
            .resolve(command.text)
            .filter(|route| route.name() == "move")
        else {
            return Flow::Ignore;
        };
        let arguments = route.arguments();
        let request = match MoveRequest::parse(arguments) {
            Ok(request) => request,
            Err(reason) => {
                self.audit_staff_syntax(&actor, arguments, reason).await;
                return notice(reason.to_owned(), command.encoding);
            }
        };
        let mut audit = match request {
            MoveRequest::Travel { .. } => None,
            MoveRequest::Staff(request) => Some(MoveAudit::new(self.world_id, &actor, arguments, Some(request)).await),
        };
        let result = self.run(&actor, command.text, request, &mut audit).await;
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

    async fn audit_staff_syntax(&self, actor: &MoveActor<'_>, arguments: &str, reason: &'static str) {
        if arguments.split_whitespace().nth(2).is_none() || !actor.presence.allow_move_syntax_audit() {
            return;
        }
        match actor.presence.staff_role().await {
            Ok(Some(_)) => {
                let mut audit = MoveAudit::new(self.world_id, actor, arguments, None).await;
                audit.outcome = reason;
            }
            Ok(None) => {}
            Err(problem) => warn!(?problem, "cannot read the staff level for movement syntax audit"),
        }
    }

    async fn may_move(&self, actor: &MoveActor<'_>) -> Result<bool, &'static str> {
        let Some(roles) = &self.rules.staff else {
            return Ok(false);
        };
        let role = actor.presence.staff_role().await.map_err(|problem| {
            warn!(?problem, "cannot read movement permissions");
            UNAVAILABLE
        })?;
        Ok(roles.may_move(role))
    }
}

impl MoveAudit {
    async fn new(world: u16, actor: &MoveActor<'_>, arguments: &str, request: Option<StaffRequest<'_>>) -> Self {
        let character = actor.presence.active_character_name(actor.connection.player).await;
        Self {
            world,
            account: actor.presence.account_id(),
            character: character.unwrap_or_else(|| "unknown".to_owned()),
            arguments: arguments.to_owned(),
            player: actor.connection.player,
            target: request.map_or("", |request| request.target).to_owned(),
            map: request.map_or("", |request| request.map).to_owned(),
            x: request.map_or("", |request| request.x).to_owned(),
            y: request.map_or("", |request| request.y).to_owned(),
            outcome: "cancelled",
        }
    }
}

impl Drop for MoveAudit {
    fn drop(&mut self) {
        info!(target: "audit",
            world = self.world,
            account = ?self.account,
            character = %self.character,
            arguments = ?self.arguments,
            player = ?self.player,
            target = ?self.target,
            map = ?self.map,
            x = ?self.x,
            y = ?self.y,
            outcome = self.outcome,
            "staff move command"
        );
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
