//! The skill list a character enters the world with.

use std::sync::Arc;

use game::ClassKey;
use game::skills::{SkillBook, SkillCatalog, SkillPlace};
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
    /// The saved skills in their places, for a character of this class.
    fn book(&self, class: &ClassKey, saved: &[StoredSkill]) -> SkillBook {
        let mut book = SkillBook::new(self.places, self.catalog.usable_by(class));
        for skill in saved {
            let restored = book.restore(SkillPlace {
                position: skill.position,
                number: skill.number,
                level: skill.level,
            });
            if restored != game::skills::Restored::Listed {
                warn!(?skill, "a saved skill has no place in the list");
            }
        }
        book
    }
}

impl PlayingService {
    /// The learned skills, recovering any starting skill the character lacks and has room for.
    pub(super) async fn load_skills(&self, character: &StoredCharacter) -> Result<SkillBook, Flow> {
        let saved = self.query(self.database.load_skills(character.id)).await?;
        let class = ClassKey(character.class.clone());
        let mut book = self.intro.skills.book(&class, &saved);
        for &number in self.intro.starting_skills(&character.class) {
            let Some(place) = book.learn(number, 0) else {
                continue;
            };
            let skill = StoredSkill {
                number: place.number,
                position: place.position,
                level: place.level,
            };
            self.query(self.database.learn_skill(character.id, skill)).await?;
        }
        Ok(book)
    }
}
