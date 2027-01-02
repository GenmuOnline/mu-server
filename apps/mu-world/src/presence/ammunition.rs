//! The arrow or bolt that a ranged attack or skill spends before it has any effect.

use game::ammunition::{NoAmmunition, Shot, Weapon, plan_shot, weapon_reach};
use game::{Target, WeaponReach};
use runtime::Outbox;
use storage::{InventoryOperation, ItemId, SessionToken};
use tokio::sync::oneshot;
use tracing::warn;

use super::consume::{Spend, Unit, inventory_reserved, spend_operation, unit_packet};
use super::inventory::{combat_attributes, equipment_change};
use super::{Played, Playing, Presence, PresenceSession};
use crate::character_inventory::CharacterInventory;
use crate::profile::items::shown_equipment;
use crate::world_thread::{Arming, EquipmentChange, PaidProjectile, WorldGone};

/// The mark the original puts on ammunition spent by shooting it.
const SHOT: u8 = 0;
const RIGHT_HAND: u8 = 0;
const LEFT_HAND: u8 = 1;

/// What the weapons in hand ask for before an attack.
enum Aim {
    /// Neither hand holds a ranged weapon.
    Melee(WeaponReach),
    /// A ranged weapon without ammunition, or an inventory that cannot change now.
    Held,
    Ranged(AimedShot),
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct AimedShot {
    weapon: WeaponReach,
    shot: Shot,
    stack: ItemId,
}

impl AimedShot {
    fn unit(self) -> Unit {
        Unit {
            slot: self.shot.slot,
            remaining: self.shot.remaining,
        }
    }
}

fn aim(state: &CharacterInventory) -> Aim {
    let weapon = |slot: u8| {
        let item = state.slots.get(&slot)?;
        let definition = state.catalog.validate_instance(&item.instance).ok()?;
        Some(Weapon {
            definition,
            units: item.instance.durability,
        })
    };
    let (right, left) = (weapon(RIGHT_HAND), weapon(LEFT_HAND));
    let weapon = weapon_reach(right, left);
    match plan_shot(right, left) {
        Ok(None) => Aim::Melee(weapon),
        Ok(Some(shot)) => state.slots.get(&shot.slot).map_or(Aim::Held, |stack| {
            Aim::Ranged(AimedShot {
                weapon,
                shot,
                stack: stack.id,
            })
        }),
        Err(_) => Aim::Held,
    }
}

impl PresenceSession {
    /// Spend the shot under the playing lock. Never hold the inventory state lock across an await.
    pub(crate) async fn shoot<T: Send + 'static>(
        &self,
        index: u16,
        target: u16,
        swing: impl FnOnce(
            Option<Target>,
            (WeaponReach, Option<PaidProjectile>),
            Option<EquipmentChange>,
            Option<oneshot::Sender<()>>,
        ) -> T
        + Send
        + 'static,
        loose: impl FnOnce(PaidProjectile, Option<EquipmentChange>) -> T + Send + 'static,
    ) -> Option<T> {
        let wait = self.presence.0.limits.database_timeout;
        let session = tokio::time::timeout(wait, self.link.playing.clone().lock_owned())
            .await
            .ok()?;
        let presence = self.presence.clone();
        let token = self.token;
        let outbox = self.link.outbox.clone();
        let task = self.presence.0.jobs.spawn(async move {
            let Some(Playing::Active(played)) = session.as_ref() else {
                return None;
            };
            let aimed = match aim(&*played.inventory.state.lock().ok()?) {
                Aim::Melee(weapon) => return Some(swing(None, (weapon, None), None, None)),
                Aim::Held => return None,
                Aim::Ranged(aimed) => aimed,
            };
            let unit = aimed.unit();
            let weapon = aimed.weapon;
            let sighted = presence.sight(played, target).await?;
            if matches!(sighted, Target::Monster(_)) {
                let (spend, projectile) = presence.load_shot(played, token, index, aimed).await?;
                let fire = move |emptied| swing(Some(sighted), (weapon, Some(projectile)), emptied, None);
                return settle_shot(spend, played, &unit, &outbox, fire);
            }
            let (held, accepted) = oneshot::channel();
            let sent = swing(Some(sighted), (weapon, None), None, Some(held));
            if !matches!(tokio::time::timeout(wait, accepted).await, Ok(Ok(()))) {
                return Some(sent);
            }
            let (spend, projectile) = presence.load_shot(played, token, index, aimed).await?;
            settle_shot(spend, played, &unit, &outbox, |emptied| loose(projectile, emptied))
        });
        task?.await.ok()?
    }
}

impl PresenceSession {
    /// Sends a skill with what the hands hold, and spends the shot only if the world then holds it.
    pub(crate) async fn shoot_skill(
        &self,
        index: u16,
        send: impl FnOnce(Arming) -> Result<(), WorldGone> + Send + 'static,
        loose: impl FnOnce(PaidProjectile, Option<EquipmentChange>) -> Result<(), WorldGone> + Send + 'static,
    ) -> Option<Result<(), WorldGone>> {
        let wait = self.presence.0.limits.database_timeout;
        let session = tokio::time::timeout(wait, self.link.playing.clone().lock_owned())
            .await
            .ok()?;
        let presence = self.presence.clone();
        let token = self.token;
        let outbox = self.link.outbox.clone();
        let task = self.presence.0.jobs.spawn(async move {
            let Some(Playing::Active(played)) = session.as_ref() else {
                return None;
            };
            let aimed = match aim(&*played.inventory.state.lock().ok()?) {
                Aim::Melee(_) => {
                    return Some(send(Arming {
                        shot: Ok(None),
                        held: None,
                    }));
                }
                Aim::Held => {
                    let shot = Err(NoAmmunition);
                    return Some(send(Arming { shot, held: None }));
                }
                Aim::Ranged(aimed) => aimed,
            };
            let unit = aimed.unit();
            let (held, accepted) = oneshot::channel();
            let shot = Ok(Some(aimed.shot));
            let sent = send(Arming { shot, held: Some(held) });
            // A dropped answer means the skill shoots nothing, or was refused.
            if sent.is_err() || !matches!(tokio::time::timeout(wait, accepted).await, Ok(Ok(()))) {
                return Some(sent);
            }
            let (spend, projectile) = presence.load_shot(played, token, index, aimed).await?;
            settle_shot(spend, played, &unit, &outbox, |emptied| loose(projectile, emptied))
        });
        task?.await.ok()?
    }
}

/// Shows what was spent and lets the attack go; a lost write ends the connection.
fn settle_shot<T>(
    spend: Spend,
    played: &Played,
    unit: &Unit,
    outbox: &Outbox,
    swing: impl FnOnce(Option<EquipmentChange>) -> T,
) -> Option<T> {
    match spend {
        Spend::Spent => {
            if let Some(packet) = unit_packet_for_shot(unit) {
                let _ = outbox.push_all(packet);
            }
            Some(swing(emptied_hand(played, unit)))
        }
        Spend::Refused => None,
        Spend::Lost | Spend::Disowned => {
            outbox.close();
            None
        }
    }
}

/// The original counts the last shot down to nothing before it takes the item away.
fn unit_packet_for_shot(unit: &Unit) -> Option<Vec<protocol::Packet>> {
    let mut packets = Vec::new();
    if unit.remaining == 0 {
        let empty = protocol::profiles::custom_1_02_09::game::ItemDurability {
            slot: unit.slot,
            durability: 0,
            flag: SHOT,
        };
        packets.push(
            empty
                .write()
                .inspect_err(|error| warn!(%error, "cannot tell a spent item"))
                .ok()?,
        );
    }
    packets.push(unit_packet(unit, SHOT)?);
    Some(packets)
}

impl Presence {
    async fn sight(&self, played: &Played, number: u16) -> Option<Target> {
        let asked = self.0.world.sight(played.player, number);
        tokio::time::timeout(self.0.limits.database_timeout, asked).await.ok()?
    }

    async fn load_shot(
        &self,
        played: &Played,
        token: SessionToken,
        index: u16,
        aimed: AimedShot,
    ) -> Option<(Spend, PaidProjectile)> {
        let ready = self.readiness(played, index).await;
        if !self.economy_open() || !ready.is_some_and(|ready| ready.alive && !ready.busy) {
            return None;
        }
        // Kept until the outcome is installed, so no death charge takes this write for abandoned.
        let _hold = played.inventory.try_hold()?;
        // Unsaved wear would make the rows differ from memory, and the spend would end the connection.
        let _wear = self.flush_wear(played, token).await?;
        let (operation, projectile) = self.reserve_shot(played, aimed).await?;
        let spend = self.spend(played, token, operation, &aimed.unit()).await;
        Some((spend, projectile))
    }

    #[cfg(all(test, feature = "obfuscation"))]
    pub(super) async fn reserve_aimed_shot_for_test(&self, played: &Played) -> Option<bool> {
        let Aim::Ranged(aimed) = aim(&*played.inventory.state.lock().ok()?) else {
            return None;
        };
        Some(self.reserve_shot(played, aimed).await.is_some())
    }

    async fn reserve_shot(&self, played: &Played, aimed: AimedShot) -> Option<(InventoryOperation, PaidProjectile)> {
        let id = self.spend_id().await?;
        let mut state = played.inventory.state.lock().ok()?;
        if inventory_reserved(played, &state) || !matches!(aim(&state), Aim::Ranged(current) if current == aimed) {
            return None;
        }
        let unit = aimed.unit();
        let stack = state.slots.get(&unit.slot)?;
        let weapon_slot = if unit.slot == RIGHT_HAND { LEFT_HAND } else { RIGHT_HAND };
        let projectile = PaidProjectile {
            weapon: state.slots.get(&weapon_slot)?.id,
            grade: stack.instance.level,
        };
        let operation = spend_operation(&state.catalog, id, played, stack, &unit)?;
        state.pending = Some(operation.clone());
        Some((operation, projectile))
    }
}

/// An emptied hand changes what others see and what the character is worth.
fn emptied_hand(played: &Played, unit: &Unit) -> Option<EquipmentChange> {
    if unit.remaining > 0 {
        return None;
    }
    let state = played.inventory.state.lock().ok()?;
    let equipped = state.equipment().ok()?;
    let changes = vec![shown_equipment(unit.slot, equipped[usize::from(unit.slot)]).ok()?];
    let attributes = combat_attributes(played, &state)?;
    equipment_change(&equipped, changes, attributes)
}

#[cfg(all(test, feature = "obfuscation"))]
impl Presence {
    pub(crate) async fn spend_aimed_shot_for_test(
        &self,
        aimed: oneshot::Sender<()>,
        recheck: oneshot::Receiver<()>,
    ) -> Result<bool, &'static str> {
        let played = self.active_played_for_test().await;
        let accounts = self.0.accounts.live();
        let account = accounts.first().ok_or("no playing account")?;
        let token = account.owner.lock().await.as_ref().ok_or("no owner")?.token;
        let planned = {
            let state = played.inventory.state.lock().map_err(|_| "inventory poisoned")?;
            let Aim::Ranged(planned) = aim(&state) else {
                return Err("expected a ranged shot to plan");
            };
            planned
        };
        aimed.send(()).map_err(|_| "test missed the aim")?;
        recheck.await.map_err(|_| "test did not finish changing equipment")?;
        let Some((operation, _)) = self.reserve_shot(&played, planned).await else {
            return Ok(false);
        };
        match self.spend(&played, token, operation, &planned.unit()).await {
            Spend::Spent => Ok(true),
            Spend::Refused => Ok(false),
            Spend::Disowned | Spend::Lost => Err("the spend lost the inventory or its owner"),
        }
    }
}
