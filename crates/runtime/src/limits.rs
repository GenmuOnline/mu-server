use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::stats::{CloseReason, Stats};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub connections: usize,
    pub connections_per_address: usize,
    pub request_bytes: usize,
    /// Logical bytes queued by the program, including the batch currently being written.
    pub outbox_bytes: usize,
    pub requests_per_second: u32,
    pub first_request: Duration,
    pub idle: Duration,
    pub write: Duration,
}

/// Counts the places taken per address, so one address cannot take them all.
#[derive(Default)]
pub(crate) struct Places {
    per_address: Mutex<HashMap<IpAddr, usize>>,
}

impl Places {
    pub(crate) fn take(self: &Arc<Self>, address: IpAddr, limits: &Limits, stats: &Stats) -> Option<Place> {
        let mut per_address = self.per_address.lock().unwrap_or_else(PoisonError::into_inner);
        let taken = per_address.get(&address).copied().unwrap_or(0);
        if stats.connections() >= limits.connections || taken >= limits.connections_per_address {
            return None;
        }
        *per_address.entry(address).or_insert(0) += 1;
        stats.connection_opened();
        Some(Place {
            places: Arc::clone(self),
            address,
            stats: stats.clone(),
            reason: CloseReason::Ended,
        })
    }
}

/// Gives the place back when dropped, whatever ended the connection.
pub(crate) struct Place {
    places: Arc<Places>,
    address: IpAddr,
    stats: Stats,
    reason: CloseReason,
}

impl Place {
    pub(crate) fn close(mut self, reason: CloseReason) {
        self.reason = reason;
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut per_address = self.places.per_address.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(taken) = per_address.get_mut(&self.address) {
            *taken -= 1;
            if *taken == 0 {
                per_address.remove(&self.address);
            }
        }
        // A panic during setup or request handling leaves the default reason.
        self.stats.record_close(self.reason);
        self.stats.connection_closed();
    }
}
