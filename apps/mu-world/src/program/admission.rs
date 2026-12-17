use std::time::Duration;

use tokio::sync::watch;
use tokio::time::{Instant, sleep_until};
use tokio_util::task::AbortOnDropHandle;
use tracing::{info, warn};

use super::{Failure, Reply, StopReason};
use crate::registry::{Confirmation, Presence, Registration, Renewals};
use crate::server::Server;

pub(super) struct Admission {
    confirmations: watch::Receiver<Confirmation>,
    close_after: Duration,
    phase: Phase,
    continuous_since: Option<Instant>,
}

enum Phase {
    Open,
    Closed,
    Reconciling(AbortOnDropHandle<bool>),
}

impl Admission {
    pub(super) fn new(close_after: Duration) -> (Self, Renewals) {
        let now = Instant::now();
        let (confirmed, confirmations) = watch::channel(Confirmation {
            at: now,
            continuous_since: now,
            accepting: false,
        });
        let renewals = Renewals { confirmed, close_after };
        (
            Self {
                confirmations,
                close_after,
                phase: Phase::Open,
                continuous_since: None,
            },
            renewals,
        )
    }

    pub(super) fn stop(&mut self) {
        self.phase = Phase::Closed;
    }

    pub(super) async fn update(
        &mut self,
        server: Option<&Server>,
        presence: &watch::Sender<Presence>,
        registration: &watch::Receiver<Registration>,
    ) -> Reply {
        let Some(server) = server else { return Reply::Continue };
        match &mut self.phase {
            Phase::Open => {
                self.wait_for_expiry().await;
                self.phase = Phase::Closed;
                presence.send_modify(|row| row.is_accepting_players = false);
                warn!("admissions paused while waiting for a world renewal");
            }
            Phase::Closed => self.await_recovery(server).await,
            Phase::Reconciling(task) => {
                let Ok(done) = task.await else {
                    return Reply::Stop(StopReason::Crash(Failure::DatabaseTaskPanicked));
                };
                let registered = *registration.borrow() == Registration::Registered;
                self.finish_recovery(done && registered, presence);
            }
        }
        Reply::Continue
    }

    async fn await_recovery(&mut self, server: &Server) {
        if self.confirmations.changed().await.is_err() {
            return std::future::pending().await;
        }
        // A delayed renewal that advertised an open world cannot authorize recovery.
        let confirmation = *self.confirmations.borrow_and_update();
        if !confirmation.accepting && confirmation.at.elapsed() < self.close_after {
            self.continuous_since = Some(confirmation.continuous_since);
            let accounts = server.presence.clone();
            self.phase = Phase::Reconciling(AbortOnDropHandle::new(tokio::spawn(async move {
                accounts.reconcile_positions().await
            })));
        }
    }

    fn finish_recovery(&mut self, ready: bool, presence: &watch::Sender<Presence>) {
        let latest = *self.confirmations.borrow();
        let fresh = latest.at.elapsed() < self.close_after && Some(latest.continuous_since) == self.continuous_since;
        if ready && fresh {
            self.phase = Phase::Open;
            presence.send_modify(|row| row.is_accepting_players = true);
            note_reopened();
        } else {
            self.phase = Phase::Closed;
            warn!("admissions remain paused until the next world renewal");
        }
    }

    async fn wait_for_expiry(&mut self) {
        loop {
            let confirmation = *self.confirmations.borrow_and_update();
            let since = self.continuous_since.get_or_insert(confirmation.continuous_since);
            if *since != confirmation.continuous_since {
                return;
            }
            let last = confirmation.at;
            tokio::select! {
                () = sleep_until(last + self.close_after) => {
                    if self.confirmations.borrow().at == last {
                        return;
                    }
                }
                result = self.confirmations.changed() => {
                    if result.is_err() {
                        return std::future::pending().await;
                    }
                }
            }
        }
    }
}

fn note_reopened() {
    info!("admissions resumed after reconciling character positions");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn each_confirmation_restarts_the_full_configured_window() {
        let limit = Duration::from_secs(30);
        let (mut admission, renewals) = Admission::new(limit);
        renewals.confirm(Presence::CLOSED);
        let started = Instant::now();
        let renew = async {
            tokio::time::sleep(Duration::from_secs(12)).await;
            renewals.confirm(Presence::CLOSED);
        };
        tokio::join!(renew, admission.wait_for_expiry());
        assert_eq!(started.elapsed(), Duration::from_secs(42));
    }

    #[tokio::test(start_paused = true)]
    async fn a_second_outage_invalidates_an_earlier_recovery_even_after_a_fresh_renewal() {
        let limit = Duration::from_secs(30);
        let (mut admission, renewals) = Admission::new(limit);
        let (presence, _) = watch::channel(Presence::CLOSED);
        renewals.confirm(Presence::CLOSED);
        let _ = tokio::time::timeout(Duration::from_secs(1), admission.wait_for_expiry()).await;
        tokio::time::advance(limit).await;
        renewals.confirm(Presence::CLOSED);
        admission.finish_recovery(true, &presence);
        assert!(!presence.borrow().is_accepting_players);
    }
}
