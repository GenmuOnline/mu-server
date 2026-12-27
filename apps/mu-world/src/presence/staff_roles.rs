use std::sync::{Arc, Weak};
use std::time::Duration;

use storage::{AccountId, CharacterRole, LockedSessionRole, SessionToken, StorageError};
use tokio::time::{Instant, MissedTickBehavior, interval_at};
use tokio_util::sync::CancellationToken;
use tracing::warn;

use super::{Account, Link, OwnerState, Playing, Presence, WorldPresence, database_deadline};
use crate::world_thread::{ConnectionIdentity, StaffChange, WorldGone};

#[derive(Debug, thiserror::Error)]
enum RefreshError {
    #[error(transparent)]
    Database(#[from] StorageError),
    #[error("the world did not answer the staff role check")]
    World(#[from] WorldGone),
}

pub(crate) struct StaffRoleGuard {
    role: Option<LockedSessionRole>,
    runtime: tokio::runtime::Handle,
}

impl StaffRoleGuard {
    pub(crate) fn new(role: LockedSessionRole) -> Self {
        Self {
            role: Some(role),
            runtime: tokio::runtime::Handle::current(),
        }
    }
}

impl Drop for StaffRoleGuard {
    fn drop(&mut self) {
        // A SQLx pooled connection must be returned from within a Tokio context.
        let _runtime = self.runtime.enter();
        drop(self.role.take());
    }
}

impl Presence {
    #[cfg(all(test, feature = "obfuscation"))]
    pub(crate) async fn refresh_staff_roles_for_test(&self) -> bool {
        self.0.refresh_staff_roles().await.is_ok()
    }

    pub(super) fn watch_staff_roles(&self) {
        let world = Arc::downgrade(&self.0);
        let shutdown = self.0.jobs.shutdown.clone();
        let every = self.0.limits.staff_role_check;
        let _ = self.0.jobs.spawn(watch(world, shutdown, every));
    }
}

async fn watch(world: Weak<WorldPresence>, shutdown: CancellationToken, every: Duration) {
    let mut ticks = interval_at(Instant::now() + every, every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut failed = false;
    loop {
        if shutdown.run_until_cancelled(ticks.tick()).await.is_none() {
            break;
        }
        let Some(world) = world.upgrade() else { break };
        let Some(result) = shutdown.run_until_cancelled(world.refresh_staff_roles()).await else {
            break;
        };
        if let Err(problem) = &result
            && !failed
        {
            warn!(world = world.world_id.number(), %problem, "cannot refresh character staff roles");
        }
        failed = result.is_err();
    }
}

impl WorldPresence {
    async fn refresh_staff_roles(&self) -> Result<(), RefreshError> {
        if *self.world.subscribe_player_count().borrow() == 0 {
            return Ok(());
        }
        let marked = self.world.marked_staff(self.limits.database_timeout).await?;
        let granted = database_deadline(
            self.limits.database_timeout,
            "discover character staff roles",
            self.database.active_staff_accounts(self.world_id, self.run),
        )
        .await?;
        let mut failure = Ok(());
        for account in self.accounts.live() {
            let Some((token, link, actor)) = connected_character(&account) else {
                continue;
            };
            let shows_mark = marked.contains(&actor.player);
            if shows_mark == granted.contains(&account.id) {
                continue;
            }
            if let Err(error) = self.refresh_role((account.id, token), &link, actor, shows_mark).await {
                failure = Err(error);
            }
        }
        failure
    }

    async fn refresh_role(
        &self,
        (account, token): (AccountId, SessionToken),
        link: &Link,
        actor: ConnectionIdentity,
        shows_mark: bool,
    ) -> Result<(), RefreshError> {
        let Some(role) = database_deadline(
            self.limits.database_timeout,
            "lock character staff role",
            self.database
                .lock_active_session_role(account, self.world_id, self.run, token),
        )
        .await?
        else {
            return Ok(());
        };
        let marked = matches!(
            role.role(),
            Some(CharacterRole::GameMaster | CharacterRole::Administrator)
        );
        if marked == shows_mark {
            return Ok(());
        }
        let deadline = Instant::now() + self.limits.database_timeout;
        let staff = StaffChange {
            actor,
            outbox: link.outbox.clone(),
            account,
            world: self.world_id,
            marked,
            deadline,
            role: StaffRoleGuard::new(role),
        };
        self.world.apply_staff_role(staff).await?;
        Ok(())
    }
}

fn connected_character(account: &Account) -> Option<(SessionToken, Arc<Link>, ConnectionIdentity)> {
    let (token, link) = {
        let owner = account.owner.try_lock().ok()?;
        let owner = owner.as_ref()?;
        let OwnerState::Online(link) = &owner.state else {
            return None;
        };
        (!link.gone.is_cancelled()).then_some((owner.token, Arc::clone(link)))?
    };
    let player = match link.playing.try_lock().ok()?.as_ref()? {
        Playing::Active(played) => played.player,
        Playing::Waiting(_) => return None,
    };
    let actor = ConnectionIdentity {
        player,
        index: link.player_index,
    };
    Some((token, link, actor))
}
