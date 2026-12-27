use game::PlayerId;
use storage::{AccountId, CharacterRole, LockedSessionRole};
use tracing::{info, warn};

use crate::presence::PresenceSession;
use crate::world_thread::{ConnectionIdentity, VisibilityOutcome, WorldHandle};

pub(crate) struct StaffCommand<'a> {
    verb: &'static str,
    arguments: &'a str,
}

impl<'a> StaffCommand<'a> {
    pub(crate) fn parse(text: &'a str) -> Option<Self> {
        let (verb, arguments) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
        let verb = ["/hide", "/unhide", "/gm"]
            .into_iter()
            .find(|name| verb.eq_ignore_ascii_case(name))?;
        Some(Self {
            verb,
            arguments: arguments.trim(),
        })
    }

    pub(crate) async fn execute(
        self,
        world: &WorldHandle,
        presence: &PresenceSession,
        actor: ConnectionIdentity,
    ) -> &'static str {
        let character = presence.active_character_name(actor.player).await;
        let known = character.is_some();
        let mut audit = Audit {
            world: presence.world_id(),
            account: presence.account_id(),
            character: character.unwrap_or_else(|| "unknown".to_owned()),
            player: actor.player,
            command: self.verb,
            outcome: "cancelled",
        };
        if !known {
            audit.outcome = "Your character is no longer in the world.";
            return audit.outcome;
        }
        let hidden = self.verb == "/hide";
        let role = match self.authorize(presence, hidden).await {
            Ok(role) => role,
            Err(reason) => {
                audit.outcome = reason;
                return reason;
            }
        };
        let deadline = presence.staff_role_deadline();
        let release = match role.map(|role| presence.hold_staff_role(role, deadline)) {
            Some(None) => {
                audit.outcome = "Could not change your visibility.";
                return audit.outcome;
            }
            Some(Some(release)) => Some(release),
            None => None,
        };
        let success = if hidden { "You are hidden." } else { "You are visible." };
        let applied = world
            .set_hidden(actor, hidden, deadline, move |outcome| {
                audit.finish(outcome, success);
                drop(release);
            })
            .await;
        if applied {
            success
        } else {
            "Could not change your visibility."
        }
    }

    async fn authorize(
        self,
        presence: &PresenceSession,
        hidden: bool,
    ) -> Result<Option<LockedSessionRole>, &'static str> {
        if self.verb == "/gm" {
            return Err("Staff permissions follow your character's role.");
        }
        if !self.arguments.is_empty() {
            return Err("Use /hide or /unhide without arguments.");
        }
        if !hidden {
            return Ok(None);
        }
        let role = presence
            .lock_staff_role()
            .await
            .map_err(|problem| {
                warn!(%problem, "cannot verify staff visibility permission");
                "Your staff level could not be verified."
            })?
            .ok_or("Your character is no longer in the world.")?;
        if !matches!(
            role.role(),
            Some(CharacterRole::GameMaster | CharacterRole::Administrator)
        ) {
            return Err("Only game masters and administrators can hide.");
        }
        Ok(Some(role))
    }
}

struct Audit {
    world: i16,
    account: AccountId,
    character: String,
    player: PlayerId,
    command: &'static str,
    outcome: &'static str,
}

impl Audit {
    fn finish(mut self, outcome: VisibilityOutcome, success: &'static str) {
        self.outcome = match outcome {
            VisibilityOutcome::Applied => success,
            VisibilityOutcome::AppliedWithoutAnswer => "applied, the answer was lost",
            VisibilityOutcome::Unavailable => "Could not change your visibility.",
            VisibilityOutcome::Cancelled => "cancelled",
        };
    }
}

impl Drop for Audit {
    fn drop(&mut self) {
        info!(target: "audit",
            world = self.world,
            account = ?self.account,
            character = %self.character,
            player = ?self.player,
            command = self.command,
            outcome = self.outcome,
            "staff chat command"
        );
    }
}
