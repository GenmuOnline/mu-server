//! Only the joint launch waits for a local world. Greetings and other requests stay independent.

use std::sync::Arc;
use std::time::Duration;

use protocol::WorldCode;
use serde::Deserialize;
use tokio::sync::watch;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tracing::warn;

use crate::directory::{Directory, WorldState};

#[derive(Deserialize)]
struct WorldFile {
    world: LocalWorld,
}

#[derive(Deserialize)]
struct LocalWorld {
    id: u16,
}

pub(crate) struct Startup {
    world: WorldCode,
    limit: Duration,
    ready: CancellationToken,
}

impl Startup {
    pub(crate) fn configured(seconds: u32) -> Option<Self> {
        let path = std::env::var_os("MU_LOGIN_WAIT_FOR_WORLD")?;
        if seconds == 0 {
            return None;
        }
        let file = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str::<WorldFile>(&text).ok());
        let Some(file) = file else {
            warn!("cannot read the local world number, serving the list without waiting");
            return None;
        };
        Some(Self {
            world: WorldCode::new(file.world.id),
            limit: Duration::from_secs(u64::from(seconds)),
            ready: CancellationToken::new(),
        })
    }

    pub(crate) fn ready(&self) -> CancellationToken {
        self.ready.clone()
    }

    pub(crate) async fn wait(self, mut directory: watch::Receiver<Arc<Directory>>, shutdown: CancellationToken) {
        let _release = self.ready.drop_guard();
        let world = self.world.number();
        let available = directory.wait_for(|list| {
            list.worlds()
                .iter()
                .any(|entry| entry.code == self.world && entry.state != WorldState::Closed)
        });
        if let Some(Err(_)) = shutdown.run_until_cancelled(timeout(self.limit, available)).await {
            warn!(world, "local world did not open in time, serving the current list");
        }
    }
}
