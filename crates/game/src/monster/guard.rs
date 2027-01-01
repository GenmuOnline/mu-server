//! The species and reputation grades a world's enforcement profile selects.

use crate::Reputation;

/// Reputation-based hunting and access rules.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReputationEnforcement {
    /// Generation keys of species that act as guards.
    pub guard_species: Vec<String>,
    /// Ranks a guard may pursue.
    pub guard_targets: Vec<Reputation>,
    /// Ranks denied access to NPC shops.
    pub deny_shop: Vec<Reputation>,
    /// Ranks denied access to the vault.
    pub deny_vault: Vec<Reputation>,
    /// Ranks denied player travel commands.
    pub deny_travel: Vec<Reputation>,
}

/// A service that may refuse a character based on rank.
#[derive(Clone, Copy, Debug)]
pub enum ReputationService {
    /// NPC shop.
    Shop,
    /// Personal vault.
    Vault,
    /// Player-initiated command travel.
    Travel,
}
