use std::collections::BTreeMap;
use std::time::Duration;

use game::PlayerId;
use protocol::profiles::custom_1_02_09::game::Notice;
use runtime::Outbox;
use storage::{AccountId, WorldId};
use tokio::sync::oneshot;
use tracing::info;

use super::{ConnectionIdentity, Simulation, ToWorld, WorldChange, WorldGone, WorldHandle};

pub enum StaffRequest {
    Marked(oneshot::Sender<BTreeMap<PlayerId, bool>>),
    Apply {
        staff: WorldChange<StaffChange>,
        deadline: std::time::Instant,
        reply: oneshot::Sender<()>,
    },
}

pub struct StaffChange {
    pub(crate) actor: ConnectionIdentity,
    pub(crate) outbox: Outbox,
    pub(crate) world: WorldId,
    pub(crate) account: AccountId,
    pub(crate) marked: bool,
    pub(crate) deadline: tokio::time::Instant,
    pub(crate) role: crate::presence::StaffRoleGuard,
}

impl WorldHandle {
    pub(crate) async fn marked_staff(&self, timeout: Duration) -> Result<BTreeMap<PlayerId, bool>, WorldGone> {
        let (reply, result) = oneshot::channel();
        self.send(ToWorld::StaffRoles(StaffRequest::Marked(reply)))?;
        tokio::time::timeout(timeout, result)
            .await
            .map_err(|_| WorldGone)?
            .map_err(|_| WorldGone)
    }

    pub(crate) async fn apply_staff_role(&self, staff: StaffChange) -> Result<(), WorldGone> {
        let (reply, result) = oneshot::channel();
        let deadline = staff.deadline;
        let (waiting, staff) = WorldChange::prepare(staff);
        self.send(ToWorld::StaffRoles(StaffRequest::Apply {
            staff,
            deadline: deadline.into_std(),
            reply,
        }))?;
        waiting.wait(deadline, result).await.map_err(|_| WorldGone)
    }
}

impl Simulation {
    pub(super) fn handle_staff_roles(&mut self, request: StaffRequest) {
        match request {
            StaffRequest::Marked(reply) => {
                let marked = self
                    .clients
                    .iter()
                    .filter_map(|(&player, client)| {
                        client.online_connection()?;
                        let marked = self.world.is_game_master(player);
                        (marked || self.world.is_hidden(player)).then_some((player, marked))
                    })
                    .collect();
                let _ = reply.send(marked);
            }
            StaffRequest::Apply { staff, deadline, reply } => {
                if !reply.is_closed()
                    && let Some(staff) = staff.claim(deadline)
                {
                    self.apply_staff_change(staff);
                    let _ = reply.send(());
                }
            }
        }
    }

    fn apply_staff_change(&mut self, staff: StaffChange) {
        let StaffChange {
            actor,
            outbox,
            world,
            account,
            marked,
            role,
            ..
        } = staff;
        if !self
            .active_connection(actor)
            .is_some_and(|active| active.outbox.same_connection(&outbox))
        {
            return;
        }
        let revealed = self.world.is_hidden(actor.player) && !marked;
        let mut facts = Vec::new();
        self.world.restore_staff_role(actor.player, marked, &mut facts);
        self.send_facts(facts, None);
        if revealed {
            self.publish_party_visibility(actor.player);
        }
        if revealed {
            let notice = Notice {
                text: "You are visible: your staff level changed.".to_owned(),
            };
            if let Ok(packet) = notice.write(self.limits.text_encoding) {
                let _ = outbox.push(packet);
            }
            self.audit_staff_reveal(actor.player, world.number(), account);
        }
        drop(role);
    }
}

impl Simulation {
    pub(super) fn audit_staff_reveal(&self, player: PlayerId, world: i16, account: AccountId) {
        if let Some(client) = self.clients.get(&player) {
            info!(target: "audit", world, ?account, character = %client.name, "staff role revoked; character revealed");
        }
    }
}
