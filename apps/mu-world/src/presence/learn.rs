//! Spends a scroll or an orb and teaches its skill.

use std::sync::atomic::Ordering;

use game::ClassKey;
use game::inventory::equipment::EquipmentItem;
use game::skills::{LearningRefusal, SkillBook, SkillCatalog, SkillKey, SkillPlace, plan_learning};
use protocol::Packet;
use runtime::{CloseReason, Flow};
use storage::{InventoryOperation, OperationId, SessionToken, StoredCharacter, StoredSkill};
use tracing::warn;

use super::consume::{
    BACKPACK, PLACES, Spend, USED_UP, Unit, inventory_reserved, item_position, kept_unused, refused, unit_packet,
};
use super::saves::Blocked;
use super::{Played, Presence, database_deadline};
use crate::character_inventory::{CharacterInventory, wearer};
use crate::world_thread::Readiness;

/// What one request to use an item settled before touching the inventory.
#[derive(Clone, Copy)]
pub(super) struct Use {
    pub(super) id: OperationId,
    pub(super) slot: u8,
    pub(super) ready: Readiness,
}

/// How the original answers a use that taught nothing.
enum Declined {
    /// A veto before the item is read: the use, nothing more, is refused.
    Vetoed,
    /// The item was read and does not fit this character: the client is told it is kept.
    Unfit,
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

fn admits(played: &Played, state: &CharacterInventory, used: Use) -> bool {
    // The answer of the world may be older than a blow that already killed the character.
    let ready = Readiness {
        alive: used.ready.alive && !played.is_dead(),
        ..used.ready
    };
    may_study(ready, inventory_reserved(played, state), used.slot)
}

impl Presence {
    pub(super) async fn study(&self, played: &Played, token: SessionToken, used: Use, catalog: &SkillCatalog) -> Flow {
        // A use that would be vetoed anyway writes nothing.
        if !played
            .inventory
            .state
            .lock()
            .is_ok_and(|state| admits(played, &state, used))
        {
            return refused(used.ready.life);
        }
        // A skill must not outlive a crash that forgets the level or the points that allowed it.
        let student = match self.save_and_confirm(played, token).await {
            Ok(student) => student,
            Err(blocked) => return self.blocked_use(played, token, blocked, used.ready.life).await,
        };
        let asked = self.0.world.skill_book(played.player);
        let Ok(Some(book)) = tokio::time::timeout(self.0.limits.database_timeout, asked).await else {
            return refused(used.ready.life);
        };
        let lesson = match reserve_lesson(played, used, &student, (catalog, &book)) {
            Ok(lesson) => lesson,
            Err(Declined::Vetoed) => return refused(used.ready.life),
            Err(Declined::Unfit) => return kept_unused(),
        };
        match self.spend(played, token, lesson.operation, &lesson.unit).await {
            Spend::Spent => self.teach(played, lesson.place, &lesson.unit).await,
            // The list in the world may have aimed at a place the saved one holds.
            Spend::Refused => once_listed(self.reload_book(played, None).await, refused(used.ready.life)),
            Spend::Lost => {
                // The skill may be saved all the same, so a return reads the list again.
                played.progress.skills_unsynced.store(true, Ordering::Release);
                Flow::Close(CloseReason::Refused)
            }
            Spend::Disowned => {
                self.blocked_use(played, token, Blocked::SelectionLost, used.ready.life)
                    .await
            }
        }
    }

    /// Lists the skill only once it is saved and the item gone.
    async fn teach(&self, played: &Played, place: SkillPlace, unit: &Unit) -> Flow {
        let Some(item) = unit_packet(unit, USED_UP) else {
            played.progress.skills_unsynced.store(true, Ordering::Release);
            return Flow::Close(CloseReason::CannotSend);
        };
        match self.0.world.learn(played.player, place, item.clone()).await {
            Some(true) => Flow::Reply(Vec::new()),
            Some(false) => once_listed(self.reload_book(played, Some(item)).await, Flow::Reply(Vec::new())),
            None => Flow::Close(CloseReason::Shutdown),
        }
    }

    /// Replaces the list in the world with the saved one, and keeps saying so until that was done.
    pub(super) async fn reload_book(&self, played: &Played, item: Option<Packet>) -> Option<bool> {
        played.progress.skills_unsynced.store(true, Ordering::Release);
        let query = self.0.database.load_skills(played.character.id);
        let saved = database_deadline(self.0.limits.database_timeout, "read the skills again", query).await;
        let saved = match saved {
            Ok(saved) => saved.into_iter().map(listed_place).collect(),
            Err(error) => {
                warn!(%error, "cannot read the skills again");
                return Some(false);
            }
        };
        let installed = self.0.world.relist(played.player, saved, item).await?;
        if installed {
            played.progress.skills_unsynced.store(false, Ordering::Release);
        }
        Some(installed)
    }
}

/// Answers with `flow` only if the saved list was installed; otherwise a return has to read it.
fn once_listed(installed: Option<bool>, flow: Flow) -> Flow {
    match installed {
        Some(true) => flow,
        Some(false) => Flow::Close(CloseReason::Refused),
        None => Flow::Close(CloseReason::Shutdown),
    }
}

fn listed_place(skill: StoredSkill) -> SkillPlace {
    SkillPlace {
        position: skill.position,
        skill: SkillKey(skill.key),
        level: skill.level,
    }
}

/// Decides and reserves under one lock, so that nothing else can take the item in between.
fn reserve_lesson(
    played: &Played,
    used: Use,
    student: &StoredCharacter,
    (catalog, book): (&SkillCatalog, &SkillBook),
) -> Result<Lesson, Declined> {
    let mut state = played.inventory.state.lock().map_err(|_| Declined::Vetoed)?;
    if !admits(played, &state, used) {
        return Err(Declined::Vetoed);
    }
    let place = planned_place(student, &state, used.slot, (catalog, book))?;
    let item = state
        .slots
        .get(&used.slot)
        .filter(|item| !played.owes_death_item(item.id))
        .ok_or(Declined::Vetoed)?;
    let skill = StoredSkill {
        key: place.skill.0.clone(),
        position: place.position,
        level: place.level,
    };
    let at = item_position(played, used.slot).ok_or(Declined::Vetoed)?;
    let operation = InventoryOperation::learn_from_item(used.id, item.id, at, skill);
    state.pending = Some(operation.clone());
    let unit = Unit {
        slot: used.slot,
        remaining: 0,
    };
    Ok(Lesson { operation, unit, place })
}

fn planned_place(
    student: &StoredCharacter,
    state: &CharacterInventory,
    slot: u8,
    (catalog, book): (&SkillCatalog, &SkillBook),
) -> Result<SkillPlace, Declined> {
    let instance = &state.slots.get(&slot).ok_or(Declined::Vetoed)?.instance;
    let definition = state.catalog.validate_instance(instance).map_err(|_| Declined::Unfit)?;
    let class = ClassKey(student.class.clone());
    let item = EquipmentItem { definition, instance };
    plan_learning(item, catalog, book, &wearer(student, &class)).map_err(declined)
}

/// The original refuses by class, duplicate and a full list, or a failed conversion, with another answer than the rest.
fn declined(refusal: LearningRefusal) -> Declined {
    match refusal {
        LearningRefusal::WrongClass
        | LearningRefusal::AlreadyKnown
        | LearningRefusal::ListFull
        | LearningRefusal::InvalidItem(_) => Declined::Unfit,
        LearningRefusal::NotTeaching
        | LearningRefusal::LevelTooLow
        | LearningRefusal::NotEnoughEnergy
        | LearningRefusal::NotStrongEnough
        | LearningRefusal::NotEnoughCommand => Declined::Vetoed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READY: Readiness = Readiness {
        alive: true,
        busy: false,
        life: 40,
        full: game::recovery::FullResources::Neither,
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
