use std::sync::Arc;

use storage::Database;
use tokio::task::JoinHandle;

use crate::command::Command;

pub(super) struct VipConsole {
    pub(super) database: Database,
    pub(super) vip: Arc<content::VipCatalog>,
    pub(super) world: storage::WorldId,
    /// Absent while the world is not accepting players.
    pub(super) presence: Option<crate::presence::Presence>,
}

pub(super) async fn wait_vip_job(job: &mut Option<JoinHandle<String>>) -> String {
    match job.as_mut() {
        Some(job) => job
            .await
            .unwrap_or_else(|_| "VIP operation stopped; check status before retrying".to_owned()),
        None => std::future::pending().await,
    }
}

impl VipConsole {
    pub(super) async fn run(&self, command: Command) -> String {
        match command {
            Command::VipStatus { account } => self.vip_status(&account).await,
            Command::VipGrant {
                account,
                package,
                days,
                global,
                overlap,
            } => {
                self.vip_grant(
                    &account,
                    storage::VipTerms {
                        package: &package,
                        days,
                        world: if global { None } else { Some(self.world) },
                        schedule: if overlap {
                            storage::VipSchedule::Concurrent
                        } else {
                            storage::VipSchedule::Consecutive
                        },
                    },
                )
                .await
            }
            _ => "invalid VIP command".to_owned(),
        }
    }

    async fn vip_grant(&self, account: &str, terms: storage::VipTerms<'_>) -> String {
        let Some(package) = self.vip.package(terms.package) else {
            return format!("unknown VIP package: {}", terms.package);
        };
        if terms.schedule == storage::VipSchedule::Concurrent && !package.allow_overlap {
            return format!("VIP package {} does not permit overlap", terms.package);
        }
        let account = match self.database.find_account(account).await {
            Ok(Some(account)) => account,
            Ok(None) => return "account not found".to_owned(),
            Err(error) => return format!("cannot find account: {error}"),
        };
        match self.database.grant_vip(account.id, terms).await {
            Ok(grant) => {
                if let Some(presence) = &self.presence {
                    presence.vip_granted(account.id).await;
                }
                format!(
                    "VIP {} granted to {} from {} until {}",
                    grant.package, account.login_name, grant.starts_at, grant.expires_at
                )
            }
            Err(error) => format!("cannot confirm VIP grant: {error}; check status before retrying"),
        }
    }

    async fn vip_status(&self, name: &str) -> String {
        let account = match self.database.find_account(name).await {
            Ok(Some(account)) => account,
            Ok(None) => return "account not found".to_owned(),
            Err(error) => return format!("cannot find account: {error}"),
        };
        let grants = match self.database.vip_grants(account.id, self.world).await {
            Ok(grants) => grants,
            Err(error) => return format!("cannot read VIP grants: {error}"),
        };
        let bonuses = self.vip.bonuses(
            grants
                .iter()
                .filter(|grant| grant.active)
                .map(|grant| (grant.package.as_str(), grant.overlap)),
        );
        let mut lines = vec![format!("VIP status for {}", account.login_name)];
        lines.extend(grants.iter().map(|grant| {
            format!(
                "{} ({}, {}): {} to {} [{}]",
                grant.package,
                if grant.world.is_some() { "world" } else { "global" },
                if grant.active { "active" } else { "scheduled" },
                grant.starts_at,
                grant.expires_at,
                self.vip
                    .package(&grant.package)
                    .map_or("absent from local catalog", |package| package.name.as_str())
            )
        }));
        lines.push(format!(
            "configured bonuses: experience +{}%, item drop +{}%",
            bonuses.experience_bonus_percent, bonuses.item_drop_bonus_percent
        ));
        lines.join("\n")
    }
}
