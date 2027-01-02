use std::path::Path;

use game::{Cell, MapNumber, MapRules};
use serde_json::{Value, json};
use storage::Database;

use super::super::fixture::{self, Character};
use super::Scenario;

pub(super) const LORENCIA: MapNumber = MapNumber(0);
const NORIA: MapNumber = MapNumber(3);
pub(super) const SPECIES: u16 = 901;
const MONSTER: &str = "load_sparring";
const SUMMONS: [&str; 7] = [
    "goblin",
    "stone_golem",
    "assassin",
    "elite_yeti",
    "dark_knight",
    "bali",
    "soldier",
];

pub(super) struct Fighter {
    pub(super) character: Character,
    pub(super) target: Target,
}

#[derive(Clone, Copy)]
pub(super) enum Target {
    Monster(Cell),
    Partner(Cell),
    Observe,
}

#[derive(Default)]
struct Field {
    fighters: Vec<Fighter>,
    spawns: Vec<Value>,
}

pub(super) async fn seed(database: &Database, scenario: Scenario) -> Vec<Fighter> {
    let generation = content::load_for_database(Path::new(fixture::GENERATION), "repack-1.02i", None, None)
        .expect("read laboratory terrain")
        .generation;
    let mut field = Field::default();
    let lorencia = &generation.maps[&LORENCIA];
    let noria = &generation.maps[&NORIA];
    match scenario {
        Scenario::Monsters {
            lorencia: west,
            noria: east,
        } => {
            field.monsters(LORENCIA, lorencia, west);
            field.monsters(NORIA, noria, east);
        }
        Scenario::Players(players) => {
            field.pairs(lorencia, players);
            // Season 1 requires a population publication even when the fighting map has none.
            field.spawn(NORIA, sites(noria)[0].1, 1);
        }
        Scenario::Observer(present) => field.observer(lorencia, present),
    }
    publish(
        database,
        &field.spawns,
        u8::from(matches!(scenario, Scenario::Observer(_))) * 3,
    )
    .await;
    for fighter in &field.fighters {
        let mut character = fighter.character.defaults();
        character.strength = 100;
        character.vitality = 1000;
        character.current_health = 3000.0;
        fixture::create_character(database, &character).await;
    }
    field.fighters
}

impl Field {
    fn player(&mut self, map: MapNumber, cell: Cell, target: Target) {
        let character = Character {
            name: format!("Fight{:04}", self.fighters.len()),
            map,
            cell,
        };
        self.fighters.push(Fighter { character, target });
    }

    fn spawn(&mut self, map: MapNumber, cell: Cell, count: usize) {
        self.spawns.push(json!({
            "id": format!("load_{}", self.spawns.len()), "monster": MONSTER, "map": map.0,
            "distance": 4, "start": [cell.x, cell.y], "end": [cell.x, cell.y], "facing": 254, "count": count,
        }));
    }

    fn monsters(&mut self, map: MapNumber, rules: &MapRules, players: usize) {
        if players == 0 {
            return;
        }
        let sites = sites(rules);
        assert!(sites.len() >= players, "map {} has too few valid stations", map.0);
        for index in 0..players {
            let (fighter, monster) = sites[index * sites.len() / players];
            self.player(map, fighter, Target::Monster(monster));
            self.spawn(map, monster, 1);
        }
    }

    fn pairs(&mut self, rules: &MapRules, players: usize) {
        assert!(players.is_multiple_of(2));
        let sites = sites(rules);
        let pairs = players / 2;
        assert!(sites.len() >= pairs);
        for index in 0..pairs {
            let (west, east) = sites[index * sites.len() / pairs];
            self.player(LORENCIA, west, Target::Partner(east));
            self.player(LORENCIA, east, Target::Partner(west));
        }
    }

    fn observer(&mut self, rules: &MapRules, present: bool) {
        const POPULATION: usize = 4000;
        const CELLS: usize = 250;
        let center = Cell { x: 178, y: 116 };
        assert!(rules.terrain.can_spawn(center));
        let mut cells = sites(rules).into_iter().map(|(_, site)| site).collect::<Vec<_>>();
        cells.sort_by_key(|cell| (cell.x.abs_diff(center.x).max(cell.y.abs_diff(center.y)), cell.y, cell.x));
        assert!(cells.len() >= CELLS);
        for cell in cells.into_iter().take(CELLS) {
            self.spawn(LORENCIA, cell, POPULATION / CELLS);
        }
        if present {
            self.player(LORENCIA, center, Target::Observe);
        }
    }
}

fn sites(rules: &MapRules) -> Vec<(Cell, Cell)> {
    let mut sites = Vec::new();
    for y in 4..252 {
        for x in (4..250).step_by(2) {
            let here = Cell { x, y };
            let east = Cell { x: x + 1, y };
            if rules.terrain.can_spawn(here) && rules.terrain.can_spawn(east) {
                sites.push((here, east));
            }
        }
    }
    sites
}

fn species(key: &str, number: u16, move_range: u8) -> Value {
    json!({
        "key": key, "number": number, "attribute": 2, "level": 10, "life": 16,
        "damage": [1, 2], "defense": 0, "magic_defense": 0, "accuracy": 200, "evasion": 0,
        "move_range": move_range, "attack_type": 0, "attack_range": 1,
        "view_range": if move_range == 0 { 2 } else { 0 },
        "move_milliseconds": 500, "attack_milliseconds": 1000, "respawn_seconds": 1,
        "item_rate": 1, "money_rate": 1, "max_item_level": 0, "skill": 0, "resistances": [0, 0, 0, 0],
    })
}

async fn publish(database: &Database, spawns: &[Value], move_range: u8) {
    let mut monsters = vec![species(MONSTER, SPECIES, move_range)];
    // The generation validates summon names even though the workload never uses those skills.
    for (index, key) in SUMMONS.into_iter().enumerate() {
        monsters.push(species(key, SPECIES + 1 + u16::try_from(index).unwrap(), 0));
    }
    let revision = database.population("season-1", None).await.unwrap().unwrap().revision;
    let published = database
        .publish_population(
            "season-1",
            revision,
            &json!(monsters).to_string(),
            &json!(spawns).to_string(),
        )
        .await
        .expect("publish synthetic population");
    assert_eq!(published, Some(revision + 1));
}
