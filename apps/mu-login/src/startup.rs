//! Only the joint launch waits for a local world. Greetings and other requests stay independent.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use protocol::WorldCode;
use storage::{ListedWorld, RunId};
use tokio::sync::watch;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tracing::warn;

use crate::directory::{Directory, WorldState};

fn world_number(path: &Path) -> Result<WorldCode, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let file = text.parse::<toml::Table>().map_err(|error| {
        let offset = error.span().map_or(0, |span| span.start);
        let line = text.bytes().take(offset).filter(|byte| *byte == b'\n').count() + 1;
        format!("invalid TOML at line {line}")
    })?;
    let id = file
        .get("world")
        .and_then(|world| world.get("id"))
        .ok_or("missing world.id")?;
    id.as_integer()
        .and_then(|number| i16::try_from(number).ok())
        .and_then(|number| u16::try_from(number).ok())
        .map(WorldCode::new)
        .ok_or_else(|| "world.id must be an integer from 0 to 32767".into())
}

pub(crate) struct Startup {
    world: WorldCode,
    limit: Option<NonZeroU32>,
    run_file: Option<PathBuf>,
    confirmed: OnceLock<RunId>,
    ready: CancellationToken,
}

impl Startup {
    pub(crate) fn configured(seconds: u32) -> Option<Self> {
        let path = PathBuf::from(std::env::var_os("MU_LOGIN_WAIT_FOR_WORLD")?);
        let world = match world_number(&path) {
            Ok(world) => world,
            Err(error) => {
                warn!(path = %path.display(), %error, "cannot read world.id, serving the list without waiting");
                return None;
            }
        };
        Some(Self {
            world,
            limit: NonZeroU32::new(seconds),
            run_file: std::env::var_os("MU_JOINT_RUN_FILE").map(PathBuf::from),
            confirmed: OnceLock::new(),
            ready: CancellationToken::new(),
        })
    }

    pub(crate) async fn check_owner(&self, worlds: &mut [ListedWorld]) {
        let Some(path) = &self.run_file else { return };
        let Some(local) = worlds
            .iter_mut()
            .find(|row| u16::try_from(row.id.number()) == Ok(self.world.number()))
        else {
            return;
        };
        if local.is_accepting_players {
            local.is_accepting_players = self.matches_owner(path, local.run).await;
        }
    }

    async fn matches_owner(&self, path: &Path, run: Option<RunId>) -> bool {
        let Some(run) = run else { return false };
        if let Some(confirmed) = self.confirmed.get() {
            return run == *confirmed;
        }
        let path = path.to_owned();
        let owner = tokio::task::spawn_blocking(move || std::fs::read_to_string(path)).await;
        if matches!(owner, Ok(Ok(id)) if id == run.to_string()) {
            let _ = self.confirmed.set(run);
            return true;
        }
        false
    }

    pub(crate) fn ready(&self) -> CancellationToken {
        self.ready.clone()
    }

    pub(crate) async fn wait(&self, mut directory: watch::Receiver<Arc<Directory>>, shutdown: CancellationToken) {
        let _release = self.ready.clone().drop_guard();
        let Some(seconds) = self.limit else { return };
        let limit = Duration::from_secs(u64::from(seconds.get()));
        let world = self.world.number();
        let available = directory.wait_for(|list| {
            list.worlds()
                .iter()
                .any(|entry| entry.code == self.world && entry.state != WorldState::Closed)
        });
        if let Some(Err(_)) = shutdown.run_until_cancelled(timeout(limit, available)).await {
            warn!(world, "local world did not open in time, serving the current list");
        }
    }
}
