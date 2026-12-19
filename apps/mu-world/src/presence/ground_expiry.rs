use game::{GroundDropReservation, GroundPickupReservation};
use storage::{GroundExpiry, GroundOperation};
use tokio_util::sync::CancellationToken;
use tracing::warn;

use super::{Presence, database_deadline};

impl Presence {
    pub(super) fn schedule_ground_expiration(
        &self,
        operation: GroundOperation,
        dropped: GroundDropReservation,
        lifetime: CancellationToken,
    ) {
        let presence = self.clone();
        let Some(deadline) = tokio::time::Instant::now().checked_add(self.0.limits.ground_lifetime) else {
            warn!("ground item lifetime exceeds the clock range");
            return;
        };
        drop(self.0.jobs.spawn(async move {
            tokio::select! {
                () = presence.0.jobs.shutdown.cancelled() => {},
                () = presence.0.simulation_lost.cancelled() => {},
                () = lifetime.cancelled() => {},
                () = async {
                    tokio::time::sleep_until(deadline).await;
                    presence.expire_ground(operation, dropped).await;
                } => {},
            }
        }));
    }

    async fn expire_ground(&self, operation: GroundOperation, dropped: GroundDropReservation) {
        let reservation = loop {
            match self.0.world.reserve_ground_expiration(dropped).await {
                Ok(Some(reservation)) => break reservation,
                Ok(None) => tokio::time::sleep(self.0.limits.retry_interval).await,
                Err(_) => return,
            }
        };
        self.remove_expired_ground(operation, reservation).await;
    }

    async fn remove_expired_ground(&self, operation: GroundOperation, reservation: GroundPickupReservation) {
        loop {
            let result = {
                let Ok(_permit) = self.0.expiry_writes.acquire().await else {
                    return;
                };
                let query = self
                    .0
                    .database
                    .expire_ground_item(operation.item, operation.ground, operation.id);
                database_deadline(self.0.limits.database_timeout, "expire ground item", query).await
            };
            match result {
                Ok(GroundExpiry::Expired | GroundExpiry::Gone) => {
                    let _ = self.0.world.finish_ground_pickup(reservation, true).await;
                    return;
                }
                Ok(GroundExpiry::Replaced) => return,
                Err(error) => warn!(%error, id = ?operation.id, "ground expiration is still uncertain"),
            }
            tokio::time::sleep(self.0.limits.retry_interval).await;
        }
    }
}
