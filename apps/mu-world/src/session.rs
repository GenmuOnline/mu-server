//! The hello index belongs to a connection until it leaves, including during a countdown.

use crate::config::Config;
use crate::login::{LoginAttempts, LoginRefusal, LoginService};
use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use storage::Database;
use tokio::sync::OwnedSemaphorePermit;
use tokio_util::task::AbortOnDropHandle;

use protocol::profiles::webzen_1_02i::game::{self, ClientMessage, Hello, LoginResult};
use protocol::{Packet, TextEncoding};
use runtime::{CloseReason, Flow, Outbox, Session};
use tracing::error;

const FIRST_PLAYER: usize = 4800;
const LAST_PLAYER: usize = 0x7fff;
pub(crate) const MAX_CONNECTIONS: usize = LAST_PLAYER - FIRST_PLAYER + 1;

pub(super) struct Services {
    login: LoginService,
    version: String,
    encoding: TextEncoding,
    login_timeout: Duration,
}

impl Services {
    pub(super) fn new(config: &Config, database: Database) -> Self {
        Self {
            login: LoginService::new(database, config),
            version: config.client.version.clone(),
            encoding: config.client.text_encoding,
            login_timeout: config.login.timeout(),
        }
    }
}

struct Slots {
    available: Vec<u16>,
    connected: BTreeMap<u16, Outbox>,
}

#[derive(Clone)]
pub(super) struct Clients(Arc<Mutex<Slots>>);

impl Clients {
    pub(super) fn new() -> Self {
        Self(Arc::new(Mutex::new(Slots {
            available: (FIRST_PLAYER..=LAST_PLAYER)
                .rev()
                .filter_map(|index| u16::try_from(index).ok())
                .collect(),
            connected: BTreeMap::new(),
        })))
    }

    pub(super) fn connect(&self, address: IpAddr, outbox: Outbox, services: Arc<Services>) -> GameSession {
        let mut slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let index = slots.available.pop();
        if let Some(index) = index {
            slots.connected.insert(index, outbox.clone());
        } else {
            outbox.close();
        }
        let pending = outbox.clone();
        let deadline = tokio::time::sleep(services.login_timeout);
        let timeout = AbortOnDropHandle::new(tokio::spawn(async move {
            deadline.await;
            pending.close();
        }));
        GameSession {
            clients: self.clone(),
            index,
            outbox,
            services,
            address,
            state: State::Greeted {
                attempts: LoginAttempts::default(),
                _timeout: timeout,
            },
        }
    }

    fn release(&self, index: u16) {
        let mut slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(outbox) = slots.connected.remove(&index) {
            outbox.close();
            slots.available.push(index);
        }
    }

    pub(super) fn outboxes(&self) -> Vec<Outbox> {
        let slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        slots.connected.values().cloned().collect()
    }
}

pub(super) struct GameSession {
    clients: Clients,
    index: Option<u16>,
    outbox: Outbox,
    address: IpAddr,
    services: Arc<Services>,
    state: State,
}

enum State {
    Greeted {
        attempts: LoginAttempts,
        _timeout: AbortOnDropHandle<()>,
    },
    LoggedIn {
        _place: OwnedSemaphorePermit,
    },
}

impl Drop for GameSession {
    fn drop(&mut self) {
        if let Some(index) = self.index {
            self.clients.release(index);
        }
    }
}

impl Session for GameSession {
    fn greeting(&mut self) -> Vec<Packet> {
        let Some(player_index) = self.index else {
            return Vec::new();
        };
        let greeting = Hello {
            result: 1,
            player_index,
            version: self.services.version.clone(),
        };
        match greeting.write() {
            Ok(packet) => vec![packet],
            Err(problem) => {
                error!(%problem, "cannot write the world greeting");
                Vec::new()
            }
        }
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        if LoginService::is_request(&packet) {
            return self.log_in(&packet).await;
        }
        match game::read(&packet, self.services.encoding) {
            Ok(None) => Flow::Ignore,
            Ok(Some(ClientMessage::Keepalive(_))) => Flow::Reply(Vec::new()),
            _ => Flow::Close(CloseReason::BadPacket),
        }
    }
}

impl GameSession {
    async fn log_in(&mut self, packet: &Packet) -> Flow {
        let State::Greeted { attempts, .. } = &mut self.state else {
            return Flow::Close(CloseReason::BadPacket);
        };
        let service = &self.services.login;
        match service.authenticate(packet, self.address, attempts).await {
            Ok(authenticated) => {
                let Some(place) = service.try_admit() else {
                    return login_result(4);
                };
                tracing::debug!(account = ?authenticated.account.id, "account admitted");
                self.state = State::LoggedIn { _place: place };
                login_result(1)
            }
            Err(reason) => self.refuse_login(reason),
        }
    }

    fn refuse_login(&self, reason: LoginRefusal) -> Flow {
        let Some(result) = reason.code() else {
            return Flow::Close(CloseReason::BadPacket);
        };
        if matches!(reason, LoginRefusal::DatabaseUnavailable) {
            match self.services.login.database_notice() {
                Ok(notice) => {
                    let _ = self.outbox.push(notice);
                }
                Err(problem) => error!(%problem, "cannot send the database notice"),
            }
        }
        if !reason.closes() {
            return login_result(result);
        }
        if let Ok(packet) = (LoginResult { result }).write() {
            let _ = self.outbox.push(packet);
        }
        Flow::Close(CloseReason::Refused)
    }
}

fn login_result(result: u8) -> Flow {
    match (LoginResult { result }).write() {
        Ok(packet) => Flow::Reply(vec![packet]),
        Err(problem) => {
            error!(%problem, "cannot send the login result");
            Flow::Close(CloseReason::CannotSend)
        }
    }
}
