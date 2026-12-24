//! The skill list a character enters the world with.

use std::sync::Arc;

use game::ClassKey;
use game::skills::{Restored, SkillBook, SkillCatalog, SkillKey, SkillPlace};
use runtime::Flow;
use storage::{StoredCharacter, StoredSkill};
use tracing::warn;

use super::PlayingService;

/// What the generation says about skills.
#[derive(Clone)]
pub(super) struct SkillRules {
    pub(super) catalog: Arc<SkillCatalog>,
    pub(super) places: u8,
}

impl SkillRules {
    /// The saved skills in their places, for this character.
    fn book(&self, character: &StoredCharacter, saved: &[StoredSkill]) -> SkillBook {
        let class = ClassKey(character.class.clone());
        let mut book = SkillBook::new(self.places, self.catalog.usable_by(&class))
            .with_equipment_only(self.catalog.equipment_only());
        for skill in saved {
            let restored = book.restore(SkillPlace {
                position: skill.position,
                skill: SkillKey(skill.key.clone()),
                level: skill.level,
            });
            if restored != Restored::Listed {
                let known = self.catalog.get(&skill.key).is_some();
                warn!(character = ?character.id, ?class, ?skill, ?restored, known, "a saved skill is not listed");
            }
        }
        book
    }
}

impl PlayingService {
    /// The learned skills, recovering any starting skill the character lacks and has room for.
    pub(super) async fn load_skills(&self, character: &StoredCharacter) -> Result<SkillBook, Flow> {
        let saved = self.query(self.database.load_skills(character.id)).await?;
        let mut book = self.intro.skills.book(character, &saved);
        for key in self.intro.starting_skills(&character.class) {
            // A saved row is never written again, even when the list cannot show it.
            if saved.iter().any(|skill| skill.key == key.0) {
                continue;
            }
            let Some(place) = book.learn(key, 0) else {
                continue;
            };
            if !self.save_recovered(character, place).await? {
                let saved = self.query(self.database.load_skills(character.id)).await?;
                return Ok(self.intro.skills.book(character, &saved));
            }
        }
        Ok(book)
    }

    /// False when another writer took the skill or the place first.
    async fn save_recovered(&self, character: &StoredCharacter, place: SkillPlace) -> Result<bool, Flow> {
        let skill = StoredSkill {
            key: place.skill.0,
            position: place.position,
            level: place.level,
        };
        let saved = self.query(self.database.learn_skill(character.id, &skill)).await?;
        if !saved {
            warn!(character = ?character.id, ?skill, "another writer saved first; reading the list again");
        }
        Ok(saved)
    }
}
