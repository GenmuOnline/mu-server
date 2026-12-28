mod support;

use std::num::NonZeroU32;
use std::path::Path;
use std::time::Duration;
use std::{fs, io};

use content::{ContentError, Generation, load_for_world};
use game::{Cell, Dice};
use support::TestDirectory;

const CLASSES: &str = "
[[class]]
key = 'magic_gladiator'
strength = 26
agility = 26
vitality = 26
energy = 26
command = 0
health = 110.0
mana = 60.0
start_map = 0
start_cell = { x = 4, y = 0 }
needs_a_character_of_level = 220
health_per_level = 1.0
mana_per_level = 1.0
health_per_vitality = 3.0
mana_per_energy = 2.0
bp_weights = [20, 25, 30, 15, 0]
";

const MONSTER: &str = "
[[monster]]
key = 'bull_fighter'
number = 0
attribute = 2
level = 6
life = 120
damage = [19, 26]
defense = 6
magic_defense = 0
accuracy = 30
evasion = 6
move_range = 3
attack_type = 0
attack_range = 1
view_range = 5
move_milliseconds = 400
attack_milliseconds = 1600
respawn_seconds = 10
item_rate = 130
money_rate = 10
max_item_level = 5
skill = 0
resistances = [0, 0, 0, 0]
";

const SPAWN: &str = "
[[spawn]]
monster = 'bull_fighter'
map = 0
distance = 5
start = [4, 0]
end = [4, 0]
facing = 254
count = 15
";

#[test]
fn a_generation_without_a_population_loads_with_none() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let generation = load(fixture.path()).expect("valid generation");
    assert!(generation.monsters.is_empty());
    assert!(generation.spawns.is_empty());
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_broken_catalog_link_cannot_silently_disable_the_population() -> io::Result<()> {
    for file in ["monsters.toml", "spawns.toml"] {
        let fixture = Fixture::new()?;
        std::os::unix::fs::symlink("absent", fixture.path().join("content").join(file))?;
        let message = rejection(&fixture);
        assert!(message.contains(file), "{file}: {message}");
    }
    Ok(())
}

#[test]
fn one_population_file_requires_the_other() -> io::Result<()> {
    for (present, text, missing) in [
        ("content/monsters.toml", MONSTER, "spawns.toml"),
        ("content/spawns.toml", SPAWN, "monsters.toml"),
    ] {
        let fixture = Fixture::new()?;
        fixture.write(present, text)?;
        let error = rejection(&fixture);
        assert!(error.contains(missing), "{error}");
    }
    Ok(())
}

#[test]
fn rejects_a_repeated_monster_key_or_number() -> io::Result<()> {
    for (second, reason) in [
        (MONSTER.replace("number = 0", "number = 1"), "duplicate monster key"),
        (MONSTER.replace("bull_fighter", "hound"), "duplicate monster number 0"),
    ] {
        let fixture = Fixture::populated(&format!("{MONSTER}{second}"), SPAWN)?;
        let error = rejection(&fixture);
        assert!(error.contains("monsters.toml:"), "{error}");
        assert!(error.contains(reason), "{error}");
    }
    Ok(())
}

#[test]
fn rejects_invalid_monster_values_naming_the_monster() -> io::Result<()> {
    for (from, to, reason) in [
        ("life = 120", "life = 0", "life must be positive"),
        ("[19, 26]", "[27, 26]", "damage minimum exceeds maximum"),
        (
            "move_milliseconds = 400",
            "move_milliseconds = 0",
            "move_milliseconds must be positive",
        ),
        (
            "attack_milliseconds = 1600",
            "attack_milliseconds = 0",
            "attack_milliseconds must be positive",
        ),
        (
            "respawn_seconds = 10",
            "respawn_seconds = 0",
            "respawn_seconds must be positive",
        ),
    ] {
        let fixture = Fixture::populated(&MONSTER.replace(from, to), SPAWN)?;
        let error = rejection(&fixture);
        assert!(error.contains("monsters.toml:"), "{error}");
        assert!(error.contains("\"bull_fighter\""), "{error}");
        assert!(error.contains(reason), "{error}");
    }
    let fixture = Fixture::populated(&MONSTER.replace("'bull_fighter'", "'Bull Fighter'"), SPAWN)?;
    let error = rejection(&fixture);
    assert!(error.contains("invalid monster key \"Bull Fighter\""), "{error}");
    Ok(())
}

#[test]
fn rejects_a_respawn_delay_the_clock_cannot_reach() -> io::Result<()> {
    let monster = MONSTER.replace("respawn_seconds = 10", &format!("respawn_seconds = {}", i64::MAX));
    let fixture = Fixture::populated(&monster, SPAWN)?;
    let error = rejection(&fixture);
    assert!(error.contains("monsters.toml:"), "{error}");
    assert!(
        error.contains("respawn_seconds exceeds the clock's supported duration"),
        "{error}"
    );
    Ok(())
}

#[test]
fn rejects_invalid_spawns_naming_the_monster() -> io::Result<()> {
    for (from, to, key, reason) in [
        ("'bull_fighter'", "'hound'", "hound", "unknown monster"),
        ("map = 0", "map = 7", "bull_fighter", "unknown map 7"),
        ("count = 15", "count = 0", "bull_fighter", "count must be positive"),
    ] {
        let fixture = Fixture::populated(MONSTER, &SPAWN.replace(from, to))?;
        let error = rejection(&fixture);
        assert!(error.contains("spawns.toml:"), "{error}");
        assert!(error.contains(&format!("\"{key}\"")), "{error}");
        assert!(error.contains(reason), "{error}");
    }
    Ok(())
}

#[test]
fn zero_item_and_money_divisors_load_as_one() -> io::Result<()> {
    let monster = MONSTER
        .replace("item_rate = 130", "item_rate = 0")
        .replace("money_rate = 10", "money_rate = 0");
    let fixture = Fixture::populated(&monster, SPAWN)?;
    let kind = &load(fixture.path()).expect("valid population").monsters[0];
    assert_eq!((kind.item_rate.get(), kind.money_rate.get()), (1, 1));
    Ok(())
}

#[test]
fn only_an_ff_facing_rolls_once_per_birth() -> io::Result<()> {
    for (byte, born, rolls) in [(255, 7, 15), (254, 254, 0), (253, 253, 0), (6, 6, 0)] {
        let spawn = SPAWN.replace("facing = 254", &format!("facing = {byte}"));
        let fixture = Fixture::populated(MONSTER, &spawn)?;
        let generation = load(fixture.path()).expect("valid population");
        let mut dice = Highest(0);
        let facings: Vec<u8> = generation.spawns[0].birth_facings(&mut dice).collect();
        assert_eq!((facings, dice.0), (vec![born; 15], rolls), "facing {byte}");
    }
    Ok(())
}

// The fixture's first row starts with wall (4), safe zone (1), water (8), occupied (2), free and water.
#[test]
fn a_monster_cannot_be_born_on_a_wall_water_or_safe_cell() -> io::Result<()> {
    for x in [0, 1, 2] {
        let fixture = Fixture::populated(MONSTER, &SPAWN.replace("[4, 0]", &format!("[{x}, 0]")))?;
        let error = rejection(&fixture);
        assert!(error.contains("spawns.toml:"), "{error}");
        assert!(error.contains("\"bull_fighter\""), "{error}");
        assert!(error.contains("no cell to be born on"), "cell {x}: {error}");
    }
    Ok(())
}

#[test]
fn lorencia_rejects_a_single_wall_or_safe_cell_as_the_entire_birth_area() -> io::Result<()> {
    let terrain = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1/content/maps/lorencia.cells");
    for cell in ["[8, 11]", "[77, 146]"] {
        let spawn = SPAWN.replace("[4, 0]", cell);
        let fixture = Fixture::populated(MONSTER, &spawn)?;
        fixture.write(
            "content/classes.toml",
            &CLASSES.replace("x = 4, y = 0", "x = 133, y = 127"),
        )?;
        fs::copy(&terrain, fixture.path().join("content/maps/one.cells"))?;
        let error = rejection(&fixture);
        assert!(
            error.contains("spawns.toml:") && error.contains("bull_fighter"),
            "{cell}: {error}"
        );
        assert!(error.contains("no cell to be born on"), "{cell}: {error}");
    }
    Ok(())
}

#[test]
fn a_cell_written_as_occupied_admits_no_birth() -> io::Result<()> {
    let fixture = Fixture::populated(MONSTER, &SPAWN.replace("[4, 0]", "[3, 0]"))?;
    let error = rejection(&fixture);
    assert!(error.contains("spawns.toml:"), "{error}");
    assert!(error.contains("\"bull_fighter\""), "{error}");
    assert!(error.contains("no cell to be born on"), "{error}");
    Ok(())
}

#[test]
fn rows_and_their_monsters_may_share_one_birth_cell() -> io::Result<()> {
    let fixture = Fixture::populated(MONSTER, &format!("{SPAWN}{SPAWN}"))?;
    let generation = load(fixture.path()).expect("a birth reserves no cell");
    let rows: Vec<_> = generation
        .spawns
        .iter()
        .map(|spawn| (spawn.birth_cells().collect::<Vec<_>>(), spawn.count.get()))
        .collect();
    assert_eq!(rows, vec![(vec![Cell { x: 4, y: 0 }], 15); 2]);
    Ok(())
}

// Cell 5 is water and cell 6 is free.
#[test]
fn the_end_of_an_area_can_be_its_only_birth_cell() -> io::Result<()> {
    let fixture = Fixture::populated(MONSTER, &area("[5, 0]", "[6, 0]"))?;
    load(fixture.path()).expect("the end belongs to the area");
    Ok(())
}

#[test]
fn an_area_covers_both_ends_row_by_row_in_either_order() -> io::Result<()> {
    let wide: &[(u8, u8)] = &[(4, 0), (5, 0), (6, 0), (4, 1), (5, 1), (6, 1)];
    let corner: &[(u8, u8)] = &[(254, 254), (255, 254), (254, 255), (255, 255)];
    for (start, end, cells) in [
        ("[4, 0]", "[6, 1]", wide),
        ("[6, 1]", "[4, 0]", wide),
        ("[4, 0]", "[4, 0]", &[(4, 0)]),
        ("[254, 254]", "[255, 255]", corner),
        ("[255, 255]", "[254, 254]", corner),
        ("[255, 255]", "[255, 255]", &[(255, 255)]),
    ] {
        let fixture = Fixture::populated(MONSTER, &area(start, end))?;
        let generation = load(fixture.path()).expect("valid area");
        let born: Vec<_> = generation.spawns[0]
            .birth_cells()
            .map(|cell| (cell.x, cell.y))
            .collect();
        assert_eq!(born, cells, "{start} {end}");
    }
    Ok(())
}

fn area(start: &str, end: &str) -> String {
    SPAWN
        .replace("start = [4, 0]", &format!("start = {start}"))
        .replace("end = [4, 0]", &format!("end = {end}"))
}

#[test]
fn a_spawn_without_overrides_inherits_its_species() -> io::Result<()> {
    let fixture = Fixture::populated(MONSTER, SPAWN)?;
    let generation = load(fixture.path()).expect("catalogs without the new fields stay valid");
    let (kind, spawn) = (&generation.monsters[0], &generation.spawns[0]);
    assert_eq!(spawn.id, None);
    assert_eq!(spawn.life(kind).get(), 120);
    assert_eq!(spawn.respawn(kind), Duration::from_secs(10));
    Ok(())
}

#[test]
fn an_override_replaces_the_species_value_only_in_its_spawn() -> io::Result<()> {
    let tuned = format!("{SPAWN}id = 'east_field'\nlife = 4294967295\nrespawn_seconds = 30\n");
    let fixture = Fixture::populated(MONSTER, &format!("{tuned}{SPAWN}"))?;
    let generation = load(fixture.path()).expect("valid overrides");
    let kind = &generation.monsters[0];
    let values: Vec<_> = generation
        .spawns
        .iter()
        .map(|spawn| {
            (
                spawn.id.as_deref(),
                spawn.life(kind).get(),
                spawn.respawn(kind).as_secs(),
            )
        })
        .collect();
    assert_eq!(values, [(Some("east_field"), u32::MAX, 30), (None, 120, 10)]);
    Ok(())
}

#[test]
fn a_spawn_id_is_one_to_64_lowercase_letters_digits_or_underscores() -> io::Result<()> {
    for id in ["a".to_owned(), "_09z".to_owned(), "a".repeat(64)] {
        let fixture = Fixture::populated(MONSTER, &format!("{SPAWN}id = '{id}'\n"))?;
        let generation = load(fixture.path()).expect("valid id");
        assert_eq!(generation.spawns[0].id, Some(id));
    }
    for id in [
        String::new(),
        "a".repeat(65),
        "East".into(),
        "a-b".into(),
        "a b".into(),
        "ñ".into(),
    ] {
        let fixture = Fixture::populated(MONSTER, &format!("{SPAWN}id = '{id}'\n"))?;
        let error = rejection(&fixture);
        assert!(error.contains("spawns.toml:"), "{id:?}: {error}");
        assert!(error.contains("invalid id"), "{id:?}: {error}");
    }
    Ok(())
}

#[test]
fn two_spawns_cannot_share_an_id() -> io::Result<()> {
    let spawn = format!("{SPAWN}id = 'east_field'\n");
    let fixture = Fixture::populated(MONSTER, &format!("{spawn}{spawn}"))?;
    let error = rejection(&fixture);
    assert!(error.contains("spawns.toml:"), "{error}");
    assert!(error.contains("duplicate id \"east_field\""), "{error}");
    Ok(())
}

#[test]
fn rejects_an_override_that_is_not_a_positive_32_bit_integer() -> io::Result<()> {
    for field in ["life", "respawn_seconds"] {
        for value in ["0", "-1", "4294967296", "1.5"] {
            let fixture = Fixture::populated(MONSTER, &format!("{SPAWN}{field} = {value}\n"))?;
            let error = rejection(&fixture);
            assert!(error.contains("spawns.toml:"), "{field} = {value}: {error}");
        }
        let fixture = Fixture::populated(MONSTER, &format!("{SPAWN}{field} = 0\n"))?;
        let error = rejection(&fixture);
        assert!(error.contains(&format!("{field} must be positive")), "{error}");
    }
    Ok(())
}

struct Highest(usize);

impl Dice for Highest {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        self.0 += 1;
        sides.get() - 1
    }
}

fn load(folder: &Path) -> Result<Generation, ContentError> {
    load_for_world(folder, "fixture", None, None).map(|server| server.generation)
}

fn rejection(fixture: &Fixture) -> String {
    let error = load(fixture.path()).err();
    error.map(|error| error.to_string()).unwrap_or_default()
}

struct Fixture(TestDirectory);

impl Fixture {
    fn new() -> io::Result<Self> {
        let fixture = Self(TestDirectory::new()?);
        fs::create_dir_all(fixture.path().join("content/maps"))?;
        fs::create_dir(fixture.path().join("profiles"))?;
        fixture.write(
            "profiles/fixture.toml",
            "[rewards.experience]\nmonster_multiplier = 1.0\n\
             [rewards.loot.monsters]\ncommon_chance_multiplier = 1.0\nzen_amount_multiplier = 1.0\n\
             [loot]\naccess = 'group'\npriority_seconds = 0\nlifetime_seconds = 60\n[loot.zen]\npriority_seconds = 0\nlifetime_seconds = 30\n\
             [monsters]\nhunt_game_masters = false\nbirth_attempts = 100\npending_messages = 10\ndecision_milliseconds = 500\npath_step_milliseconds = 300\npath_nodes = 14\npath_retreats = 9\nrest_milliseconds = 500\nstuck_milliseconds = 1000\ndestination_attempts = 10\ndiagonal_percent = 130\nstate_pulse_milliseconds = 1000\nrespawn_grace_milliseconds = 1000\ncontribution_lapse_milliseconds = 20000\ncontribution_slots = 40\ncontribution_reach_cells = 20\nchase_milliseconds = 400\nblocked_milliseconds = 400\nflee_milliseconds = 800\nreaction_milliseconds = 100\nreflect_delay_milliseconds = 10\nsummon_leash_cells = 14\nsummon_roam_cells = 15\nsummon_step_milliseconds = 200\nsummon_follow_milliseconds = 1000\n[monsters.engagement]\nnoticed_turns = 30\nhit_turns = 10\nblocked_turns = 10\nflee_turns = 2\ninterrupted_turns = 1\nrest_one_in = 2\nsummon_neighbor_one_in = 3\ninterrupt_min_damage = 5\ninterrupt_one_in = 26\n[combat]\nlucky_hit_percent = 3\nlucky_damage_percent = 20\nexcellent_extra_percent = 20",
        )?;
        fixture.write("generation.toml", "name = 'fixture'\nprotocol = 'example'\n")?;
        fixture.write(
            "content/characters.toml",
            "per_account = 5\nname_pattern = '^[A-Za-z0-9]{3,10}$'\n",
        )?;
        fixture.write(
            "content/maps.toml",
            "step_milliseconds = 100\nmax_step_milliseconds = 5000\nwalk_receive_milliseconds = 100\n\
             view_cells = 15\nstart_tolerance_cells = 3\nlongest_path_steps = 7\n\
             [[map]]\nnumber = 0\nterrain = 'one.cells'\n",
        )?;
        fixture.write("content/classes.toml", CLASSES)?;
        fixture.write(
            "content/items.toml",
            "[durability]\nnormal_bonus = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]\nexcellent_bonus = 0\n",
        )?;
        let row = "0".repeat(256) + "\n";
        fixture.write(
            "content/maps/one.cells",
            &format!("418208{}{}", &row[6..], row.repeat(255)),
        )?;
        Ok(fixture)
    }

    fn populated(monsters: &str, spawns: &str) -> io::Result<Self> {
        let fixture = Self::new()?;
        fixture.write("content/monsters.toml", monsters)?;
        fixture.write("content/spawns.toml", spawns)?;
        Ok(fixture)
    }

    fn write(&self, file: &str, text: &str) -> io::Result<()> {
        fs::write(self.path().join(file), text)
    }

    fn path(&self) -> &Path {
        self.0.path()
    }
}
