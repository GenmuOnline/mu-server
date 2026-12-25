//! One trial decision per enabled mode, so a filter that cannot decide keeps the world closed.

use std::path::Path;

use content::{ClassData, Generation};
use game::{Cell, MapNumber, MapRules};
use muna::{Character, MoveDecision, Stats};
use protocol::TextEncoding;
use protocol::profiles::custom_1_02_09::game::Notice;

use super::MoveService;
use super::execute::{FilterCall, MoveGrant};

const TRAVELLER: &str = "Sample";
const TARGET: &str = "Target";

impl MoveService {
    /// Nothing moves: only the decision is asked for, and any denial the client can be told is valid.
    pub(super) fn try_filter(
        &self,
        generation: &Generation,
        module: &Path,
        encoding: TextEncoding,
    ) -> Result<(), String> {
        let wire = (module, encoding);
        let class = generation
            .classes
            .first()
            .ok_or("there is no class to try the filter with")?;
        let (map, cell) = self.sample_destination(generation)?;
        if self.rules.travel_enabled {
            self.try_call("travel", self.sample_call(class, &map, cell, None), wire)?;
        }
        if self.rules.staff.is_some() {
            self.try_call("staff", self.sample_call(class, &map, cell, Some(TARGET)), wire)?;
        }
        Ok(())
    }

    fn sample_destination(&self, generation: &Generation) -> Result<(String, Cell), String> {
        if let Some((name, cell)) = self.rules.routes.first_arrival() {
            return Ok((name.to_owned(), cell));
        }
        generation
            .map_keys
            .iter()
            .find_map(|(name, map)| walkable_cell(&generation.maps, *map).map(|cell| (name.clone(), cell)))
            .ok_or_else(|| "there is no walkable cell to try the filter with".to_owned())
    }

    fn sample_call(&self, class: &ClassData, map: &str, cell: Cell, target: Option<&str>) -> FilterCall {
        let is_staff = target.is_some();
        let command = match target {
            Some(target) => format!("/move {target} {map} {} {}", cell.x, cell.y),
            None => format!("/move {map}"),
        };
        FilterCall {
            command,
            world: self.world_id,
            character: self.new_character(class),
            grant: MoveGrant {
                active: is_staff,
                permitted: is_staff,
            },
            map: map.to_owned(),
            cell,
            target: target.map(str::to_owned),
        }
    }

    fn new_character(&self, class: &ClassData) -> Character {
        Character {
            name: TRAVELLER.to_owned(),
            class: class.key.0.clone(),
            level: 1,
            zen: 0,
            resets: 0,
            vip: 0,
            unspent_points: 0,
            stats: Stats {
                strength: u32::from(class.strength),
                agility: u32::from(class.agility),
                vitality: u32::from(class.vitality),
                energy: u32::from(class.energy),
                command: self
                    .command_classes
                    .contains(&class.key.0)
                    .then(|| u32::from(class.command)),
            },
        }
    }

    fn try_call(&self, mode: &str, call: FilterCall, (module, encoding): (&Path, TextEncoding)) -> Result<(), String> {
        let class = call.character.class.clone();
        let failed = |problem: String| format!("sample {mode} move for class {class}: {problem}");
        let limits = self.rules.budget.start().map_err(failed)?;
        match call.run(&self.rules, limits) {
            Some(Ok(decision)) => sendable(decision, encoding)
                .map_err(|problem| failed(format!("{}: {problem}", content::diagnostic_path(module)))),
            Some(Err(error)) => {
                let problem = error.to_string();
                let limit = self.rules.budget.exhausted(&problem);
                Err(failed(format!("{problem}{limit}")))
            }
            None => Err(failed("the /move route is missing".to_owned())),
        }
    }
}

/// Writes the text as play would, where an unsendable one would be replaced by a generic notice.
fn sendable(decision: MoveDecision, encoding: TextEncoding) -> Result<(), String> {
    let text = match decision {
        MoveDecision::Allow { .. } => return Ok(()),
        MoveDecision::Deny(text) | MoveDecision::Reply(text) => text,
    };
    let written = Notice { text }.write(encoding);
    written.map(drop).map_err(|problem| problem.to_string())
}

fn walkable_cell(maps: &std::collections::BTreeMap<MapNumber, MapRules>, map: MapNumber) -> Option<Cell> {
    let terrain = &maps.get(&map)?.terrain;
    (0..=u8::MAX)
        .flat_map(|y| (0..=u8::MAX).map(move |x| Cell { x, y }))
        .find(|&cell| terrain.can_walk(cell))
}
