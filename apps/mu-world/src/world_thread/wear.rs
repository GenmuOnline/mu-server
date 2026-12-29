//! Wears the equipment of connected players as time passes.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use content::WearSettings;
use game::durability::{HitWear, HitWearError, WearRules, WielderHands, armor_blow_wear, weapon_hit, weapon_item_wear};
use game::experience::Progress;
use game::inventory::equipment::EquipmentItem;
use game::items::CatalogError;
use game::{CombatAttributes, Dice, Fact, PlayerId, Stats};
use protocol::Packet;
use protocol::profiles::WriteError;
use runtime::Outbox;
use storage::StoredCharacter;
use tracing::warn;

use super::attack::Struck;
use super::{Attachment, Client, PlayerCombat, Simulation};
use crate::character_inventory::{CharacterInventory, SharedInventory};
use crate::combat::level_packet;
use crate::live_character::stat_points_of;
use crate::wear::{WeaponItems, item_durability};

const SECOND: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Schedule {
    banked: BTreeSet<PlayerId>,
    periodic_due: Duration,
}

/// What the world needs to wear one player's equipment.
pub struct GearTracking {
    pub(crate) inventory: SharedInventory,
    pub(crate) character: Arc<StoredCharacter>,
}

fn lose(state: &mut CharacterInventory, slot: u8, points: u32, limit: u32) -> Option<(u8, u8)> {
    let item = state.slots.get_mut(&slot)?;
    let durability = &mut item.instance.durability;
    let lost = state.wear.take_unit(item.id, durability, points, limit);
    lost.then_some((slot, *durability))
}

fn bank(state: &mut CharacterInventory, wear: HitWear) {
    if let Some(item) = state.slots.get(&wear.slot) {
        let durability = item.instance.durability;
        state.wear.bank(item.id, durability, wear.points, wear.limit);
    }
}

fn apply_hit(state: &mut CharacterInventory, wear: Option<HitWear>, frozen: bool) -> Vec<(u8, u8)> {
    let Some(wear) = wear else {
        return Vec::new();
    };
    if frozen {
        bank(state, wear);
        return Vec::new();
    }
    lose(state, wear.slot, wear.points, wear.limit).into_iter().collect()
}

fn wear_second(rules: &WearRules, state: &mut CharacterInventory, safe_zone: bool) -> Vec<(u8, u8)> {
    let equipped = |slot: u8| {
        let item = state.slots.get(&slot)?;
        let definition = state.catalog.validate_instance(&item.instance).ok()?;
        Some(definition.client)
    };
    let due = state.wear.second(rules, safe_zone, equipped);
    due.into_iter()
        .filter_map(|slot| {
            let item = state.slots.get_mut(&slot)?;
            let durability = &mut item.instance.durability;
            let lost = state.wear.wear_periodically(rules, item.id, durability);
            lost.then_some((slot, *durability))
        })
        .collect()
}

type GearValues = (CombatAttributes, WeaponItems);

fn gear_values(gear: &GearTracking, state: &CharacterInventory) -> Result<GearValues, CatalogError> {
    let attributes = state.combat_attributes(&gear.inventory.class, &gear.character)?;
    Ok((attributes, state.weapon_items()))
}

/// The attributes worn and the ones without equipment, at the level the character has now.
fn level_attributes(gear: &GearTracking) -> Option<(GearValues, CombatAttributes)> {
    let state = gear.inventory.state.lock().ok()?;
    let class = &gear.inventory.class;
    let worn = gear_values(gear, &state);
    let bare = state.bare_attributes(class, &gear.character);
    match (worn, bare) {
        (Ok(worn), Ok(bare)) => Some((worn, bare)),
        (Err(error), _) | (_, Err(error)) => {
            warn!(%error, "cannot recompute the attributes of a level");
            None
        }
    }
}

fn announce(outbox: &Outbox, lost: &[(u8, u8)]) {
    let packets: Result<Vec<_>, _> = lost
        .iter()
        .map(|&(slot, durability)| item_durability(slot, durability))
        .collect();
    match packets {
        // A full outbox closes the connection on its own.
        Ok(packets) => drop(outbox.push_all(packets)),
        Err(error) => warn!(%error, "cannot send equipment wear"),
    }
}

impl Simulation {
    pub(super) fn track_gear(&mut self, player: PlayerId, gear: GearTracking) {
        if self.clients.contains_key(&player) {
            let worn = gear
                .inventory
                .state
                .lock()
                .ok()
                .and_then(|state| gear_values(&gear, &state).ok());
            if let Some((attributes, items)) = worn
                && self.combat_of(player).is_some_and(|combat| combat.gear() == attributes)
            {
                self.set_weapon_items(player, items);
            }
            self.record_attributes(player, &gear.character, gear.inventory.takes_command);
            self.gear.insert(player, gear);
        }
    }

    /// What the rules of free points read, taken from the stored character.
    fn record_attributes(&mut self, player: PlayerId, character: &StoredCharacter, takes_command: bool) {
        let progress = Progress {
            level: character.level,
            experience: character.experience,
            unspent_stat_points: character.unspent_stat_points,
        };
        self.world.set_progress(player, progress);
        let stats = Stats {
            strength: character.strength,
            agility: character.agility,
            vitality: character.vitality,
            energy: character.energy,
            command: takes_command.then_some(character.command),
        };
        self.world.set_stats(player, stats);
    }

    pub(super) fn wear_due_gear(&mut self) {
        for player in std::mem::take(&mut self.wear_schedule.banked) {
            self.apply_banked_wear(player);
        }
        if self.now < self.wear_schedule.periodic_due {
            return;
        }
        self.wear_schedule.periodic_due = self.now.saturating_add(SECOND);
        let players: Vec<_> = self.gear.keys().copied().collect();
        for player in players {
            self.wear_with_time(player);
        }
    }

    fn apply_banked_wear(&mut self, player: PlayerId) {
        if self
            .clients
            .get(&player)
            .is_none_or(|client| matches!(client.attachment, Attachment::Leaving(_)))
        {
            return;
        }
        self.change_gear(
            player,
            Self::refit_player,
            |_: &WearSettings, state: &mut CharacterInventory, _: &mut dyn Dice, _| Ok(state.settle_banked_wear()),
        );
    }

    /// Recalculates wear before the victim's armor reads the attacker and the blow is announced.
    pub(super) fn wear_before_telling(
        &mut self,
        player: PlayerId,
        blows: impl IntoIterator<Item = Struck>,
        facts: &mut [Fact],
        paid: Option<&CombatAttributes>,
    ) -> Option<CombatAttributes> {
        let before = self.combat_of(player).map(PlayerCombat::revision);
        for struck in blows {
            self.wear_weapon(player, struck);
        }
        let combat = self
            .combat_of(player)
            .filter(|combat| Some(combat.revision()) != before)?;
        let gear = combat.gear();
        let worn = combat.under_aid(paid.map_or(gear, |paid| gear.with_paid_ammunition(paid)));
        let minimum = worn.counted_hands.minimum(worn.right_hand[0], worn.left_hand[0]);
        for fact in facts {
            if let Fact::PlayerBlow {
                attacker,
                attacker_min_damage,
                ..
            } = fact
                && *attacker == player
            {
                *attacker_min_damage = minimum;
            }
        }
        Some(worn)
    }

    fn wear_with_time(&mut self, player: PlayerId) {
        let online = |client: &Client| matches!(client.attachment, Attachment::Online(_));
        if !self.clients.get(&player).is_some_and(online) {
            return;
        }
        let safe_zone = self.world.is_in_a_safe_zone(player);
        self.change_gear(
            player,
            Self::refit_player,
            move |rules: &WearSettings, state: &mut CharacterInventory, _: &mut dyn Dice, frozen: bool| {
                if frozen {
                    return Ok(Vec::new());
                }
                Ok(wear_second(&rules.wear, state, safe_zone))
            },
        );
    }

    fn wear_weapon(&mut self, player: PlayerId, struck: Struck) {
        self.change_gear(
            player,
            Self::refit_after_weapon_wear,
            move |rules: &WearSettings, state: &mut CharacterInventory, dice: &mut dyn Dice, frozen: bool| {
                let [right, left] = struck.weapons.items.map(|item| item.map(|(_, kind)| kind));
                let hands = WielderHands {
                    right,
                    left,
                    dual_wielder: struck.weapons.both_hands,
                };
                let Some(hand) = weapon_hit(hands, struck.stroke, dice) else {
                    return Ok(Vec::new());
                };
                let Some((id, _)) = struck.weapons.items.get(usize::from(hand.slot)).copied().flatten() else {
                    return Ok(Vec::new());
                };
                let Some((&slot, item)) = state.slots.iter().find(|(_, item)| item.id == id) else {
                    return Ok(Vec::new());
                };
                let item = EquipmentItem {
                    definition: state.catalog.validate_instance(&item.instance)?,
                    instance: &item.instance,
                };
                let wear = weapon_item_wear(
                    &rules.wear,
                    state.catalog.durability_rules(),
                    item,
                    hand,
                    struck.defense,
                )?
                .map(|wear| HitWear { slot, ..wear });
                Ok(apply_hit(state, wear, frozen))
            },
        );
    }

    /// Wears the piece struck by an attacker; call it once for every hit that damaged, the lethal one included.
    pub(super) fn wear_received_hit(&mut self, player: PlayerId, attacker_min_damage: u32) {
        self.change_gear(
            player,
            Self::refit_player,
            move |rules: &WearSettings, state: &mut CharacterInventory, dice: &mut dyn Dice, frozen: bool| {
                let catalog = state.catalog.clone();
                let equipment = state.equipment_items()?;
                let wear = armor_blow_wear(
                    &rules.wear,
                    catalog.durability_rules(),
                    &equipment,
                    attacker_min_damage,
                    dice,
                )?;
                Ok(apply_hit(state, wear, frozen))
            },
        );
    }

    /// The inventory packet with the durability of this moment, for a player whose gear is tracked.
    pub(super) fn worn_inventory(&self, player: PlayerId) -> Option<Packet> {
        let state = self.gear.get(&player)?.inventory.state.lock().ok()?;
        state
            .packet()
            .inspect_err(|error| warn!(%error, "cannot send the worn inventory"))
            .ok()
    }

    #[cfg(test)]
    pub(super) fn gear_attributes(&self, player: PlayerId) -> Option<CombatAttributes> {
        self.current_gear(player).map(|(attributes, _)| attributes)
    }

    pub(super) fn current_gear(&self, player: PlayerId) -> Option<GearValues> {
        let gear = self.gear.get(&player)?;
        let state = gear.inventory.state.lock().ok()?;
        gear_values(gear, &state).ok()
    }

    pub(super) fn reach_level(&mut self, player: PlayerId, level: u16, unspent_stat_points: u16) {
        if let Some(death) = self.clients.get_mut(&player).and_then(|client| client.death.as_mut()) {
            death.set_level(level);
        }
        let attributes = self.gear.get_mut(&player).and_then(|gear| {
            let character = Arc::make_mut(&mut gear.character);
            character.level = level;
            character.unspent_stat_points = unspent_stat_points;
            gear.inventory.live.reach(stat_points_of(character));
            level_attributes(gear)
        });
        let Some(((attributes, items), base)) = attributes else {
            return;
        };
        let combat = self.clients.get(&player).and_then(|client| client.combat.as_ref());
        let told = combat.map_or(attributes, |combat| combat.under_aid(attributes));
        let level = level_packet(level, unspent_stat_points, &told);
        self.send_level(player, level.map(|packet| vec![packet]));
        self.set_weapon_items(player, items);
        self.refit_player(player, attributes);
        let Some(combat) = self.clients.get_mut(&player).and_then(Client::combat_mut) else {
            return;
        };
        combat.refill_for_level(&base);
        let resources = combat.current_resources().map(Vec::from);
        self.send_level(player, resources);
    }

    fn send_level(&self, player: PlayerId, packets: Result<Vec<Packet>, WriteError>) {
        match packets {
            Ok(packets) => {
                if let Some(connection) = self.clients.get(&player).and_then(Client::connection) {
                    let _ = connection.outbox.push_all(packets);
                }
            }
            Err(error) => warn!(%error, "cannot send a level"),
        }
    }

    // Changes the live durability, tells the player and recalculates what depends on it.
    fn change_gear(
        &mut self,
        player: PlayerId,
        refit: fn(&mut Self, PlayerId, CombatAttributes),
        change: impl GearChange,
    ) {
        let Some(gear) = self.gear.get(&player) else {
            return;
        };
        let Some(update) = changed(gear, &mut self.dice, change) else {
            return;
        };
        if update.banked {
            self.wear_schedule.banked.insert(player);
        }
        let Some((lost, attributes)) = update.worn else {
            return;
        };
        // A player cut off mid fight keeps wearing and sees it on return.
        if let Some(connection) = self.clients.get(&player).and_then(Client::connection) {
            announce(&connection.outbox, &lost);
        }
        match attributes {
            Ok((attributes, items)) => {
                self.set_weapon_items(player, items);
                refit(self, player, attributes);
            }
            Err(error) => warn!(%error, "cannot recompute worn equipment"),
        }
    }
}

/// Lowers durability in a player's inventory and says which slots lost units.
trait GearChange:
    FnOnce(&WearSettings, &mut CharacterInventory, &mut dyn Dice, bool) -> Result<Vec<(u8, u8)>, HitWearError>
{
}

impl<Change> GearChange for Change where
    Change: FnOnce(&WearSettings, &mut CharacterInventory, &mut dyn Dice, bool) -> Result<Vec<(u8, u8)>, HitWearError>
{
}

type Worn = (Vec<(u8, u8)>, Result<GearValues, CatalogError>);

struct WearUpdate {
    banked: bool,
    worn: Option<Worn>,
}

// The lost units and the values that follow from them, read under the same lock.
fn changed(gear: &GearTracking, dice: &mut dyn Dice, change: impl GearChange) -> Option<WearUpdate> {
    let rules = gear.inventory.rules.as_ref()?;
    let mut state = gear.inventory.state.lock().ok()?;
    let frozen = state.wear_is_frozen();
    let lost = change(rules, &mut state, dice, frozen)
        .inspect_err(|error| warn!(%error, "cannot wear equipment"))
        .ok()?;
    Some(WearUpdate {
        banked: state.wear.has_banked(),
        worn: (!lost.is_empty()).then(|| (lost, gear_values(gear, &state))),
    })
}
