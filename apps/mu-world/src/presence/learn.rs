//! Spends a scroll or an orb and teaches its skill.

use game::ClassKey;
use game::inventory::equipment::EquipmentItem;
use game::skills::{SkillBook, SkillCatalog, SkillPlace, plan_learning};
use protocol::Packet;
use runtime::{CloseReason, Flow};
use storage::{InventoryOperation, OperationId, SessionToken, StoredSkill};
use tracing::warn;

use super::consume::{BACKPACK, PLACES, Spend, USED_UP, Unit, inventory_reserved, item_position, refused, unit_packet};
use super::{Played, Presence, database_deadline};
use crate::character_inventory::{CharacterInventory, wearer};
use crate::world_thread::{ConsumeRequest, Readiness};

/// What one request to use an item settled before touching the inventory.
#[derive(Clone, Copy)]
pub(super) struct Use {
    pub(super) id: OperationId,
    pub(super) slot: u8,
    pub(super) ready: Readiness,
}

struct Lesson {
    operation: InventoryOperation,
    unit: Unit,
    place: SkillPlace,
}

/// Whether using the item in this place would teach something.
pub(super) fn holds_teaching_item(played: &Played, slot: u8) -> bool {
    played.inventory.state.lock().is_ok_and(|state| {
        let definition = state
            .slots
            .get(&slot)
            .and_then(|item| state.catalog.get(&item.instance.definition.0));
        definition.is_some_and(|definition| definition.taught_skill().is_some())
    })
}

/// The vetoes of a potion: the character lives, nothing holds the inventory and the item is in the backpack.
fn may_study(ready: Readiness, reserved: bool, slot: u8) -> bool {
    ready.alive && !ready.busy && !reserved && (BACKPACK..PLACES).contains(&slot)
}

impl Presence {
    pub(super) async fn study(&self, played: &Played, token: SessionToken, used: Use, catalog: &SkillCatalog) -> Flow {
        let asked = self.0.world.skill_book(played.player);
        let Ok(Some(book)) = tokio::time::timeout(self.0.limits.database_timeout, asked).await else {
            return refused(used.ready.life);
        };
        let Some(lesson) = reserve_lesson(played, used, catalog, &book) else {
            return refused(used.ready.life);
        };
        match self.spend(played, token, lesson.operation, &lesson.unit).await {
            Spend::Spent => self.teach(played, lesson.place, &lesson.unit).await,
            Spend::Refused => refused(used.ready.life),
            Spend::Lost => Flow::Close(CloseReason::Refused),
        }
    }

    /// Lists the skill only once it is saved and the item gone.
    async fn teach(&self, played: &Played, place: SkillPlace, unit: &Unit) -> Flow {
        let Some(item) = unit_packet(unit, USED_UP) else {
            return Flow::Close(CloseReason::CannotSend);
        };
        match self.0.world.learn(played.player, place, item.clone()).await {
            Some(true) => Flow::Reply(Vec::new()),
            Some(false) => self.relist(played, item).await,
            None => Flow::Close(CloseReason::Shutdown),
        }
    }

    /// The list in memory had no room for what was saved, so the saved one replaces it.
    async fn relist(&self, played: &Played, item: Packet) -> Flow {
        let query = self.0.database.load_skills(played.character.id);
        let saved = database_deadline(self.0.limits.database_timeout, "read the skills again", query).await;
        let saved = match saved {
            Ok(saved) => saved.into_iter().map(listed_place).collect(),
            Err(error) => {
                // The skill is saved: the next entry reads it.
                warn!(%error, "cannot read the skills again");
                return Flow::Close(CloseReason::Refused);
            }
        };
        let request = ConsumeRequest::Relist {
            player: played.player,
            saved,
            item,
        };
        match self.0.world.consume(request) {
            Ok(()) => Flow::Reply(Vec::new()),
            Err(_) => Flow::Close(CloseReason::Shutdown),
        }
    }
}

fn listed_place(skill: StoredSkill) -> SkillPlace {
    SkillPlace {
        position: skill.position,
        number: skill.number,
        level: skill.level,
    }
}

/// Decides and reserves under one lock, so that nothing else can take the item in between.
fn reserve_lesson(played: &Played, used: Use, catalog: &SkillCatalog, book: &SkillBook) -> Option<Lesson> {
    let mut state = played.inventory.state.lock().ok()?;
    if !may_study(used.ready, inventory_reserved(played, &state), used.slot) {
        return None;
    }
    let place = planned_place(played, &state, used.slot, (catalog, book))?;
    let item = state.slots.get(&used.slot)?;
    let skill = StoredSkill {
        number: place.number,
        position: place.position,
        level: place.level,
    };
    let operation = InventoryOperation::learn_from_item(used.id, item.id, item_position(played, used.slot)?, skill);
    state.pending = Some(operation.clone());
    let unit = Unit {
        slot: used.slot,
        remaining: 0,
    };
    Some(Lesson { operation, unit, place })
}

/// A refusal keeps the item and says nothing more than that nothing was used.
fn planned_place(
    played: &Played,
    state: &CharacterInventory,
    slot: u8,
    (catalog, book): (&SkillCatalog, &SkillBook),
) -> Option<SkillPlace> {
    let instance = &state.slots.get(&slot)?.instance;
    let definition = state.catalog.validate_instance(instance).ok()?;
    let class = ClassKey(played.character.class.clone());
    let item = EquipmentItem { definition, instance };
    plan_learning(item, catalog, book, &wearer(&played.character, &class)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const READY: Readiness = Readiness {
        alive: true,
        busy: false,
        life: 40,
    };

    #[test]
    fn only_a_living_free_character_studies_from_the_backpack() {
        assert!(may_study(READY, false, BACKPACK));
        assert!(may_study(READY, false, PLACES - 1));
        assert!(!may_study(Readiness { alive: false, ..READY }, false, BACKPACK));
        assert!(!may_study(Readiness { busy: true, ..READY }, false, BACKPACK));
        assert!(!may_study(READY, true, BACKPACK));
        assert!(!may_study(READY, false, BACKPACK - 1));
        assert!(!may_study(READY, false, PLACES));
    }
}
