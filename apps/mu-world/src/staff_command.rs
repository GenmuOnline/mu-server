use game::PlayerId;
use storage::AccountId;
use tracing::info;

use crate::presence::PresenceSession;
use crate::world_thread::{ConnectionIdentity, WorldHandle};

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
        let mut audit = Audit {
            world: presence.world_id(),
            account: presence.account_id(),
            player: actor.player,
            command: self.verb,
            outcome: "cancelled",
        };
        audit.outcome = self.apply(world, presence, actor).await;
        audit.outcome
    }

    async fn apply(self, world: &WorldHandle, presence: &PresenceSession, actor: ConnectionIdentity) -> &'static str {
        if self.verb == "/gm" {
            return "Staff permissions follow your character's role.";
        }
        if !self.arguments.is_empty() {
            return "Use /hide or /unhide without arguments.";
        }
        if !presence.is_game_master().await {
            return "Only game masters and administrators can hide or unhide.";
        }
        let hidden = self.verb == "/hide";
        if !world.set_hidden(actor, hidden).await {
            return "Could not change your visibility.";
        }
        if hidden { "You are hidden." } else { "You are visible." }
    }
}

struct Audit {
    world: i16,
    account: AccountId,
    player: PlayerId,
    command: &'static str,
    outcome: &'static str,
}

impl Drop for Audit {
    fn drop(&mut self) {
        info!(
            world = self.world,
            account = ?self.account,
            player = ?self.player,
            command = self.command,
            outcome = self.outcome,
            "staff chat command"
        );
    }
}
