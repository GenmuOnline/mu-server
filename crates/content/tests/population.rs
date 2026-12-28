mod support;

use std::path::Path;
use std::{fs, io};

use content::{ContentError, Generation, load_for_database, load_for_world};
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

const MONSTER: &str = r#"{"key":"bull_fighter","number":0,"attribute":2,"level":6,"life":120,
"damage":[19,26],"defense":6,"magic_defense":0,"accuracy":30,"evasion":6,"move_range":3,"attack_type":0,
"attack_range":1,"view_range":5,"move_milliseconds":400,"attack_milliseconds":1600,"respawn_seconds":10,
"item_rate":130,"money_rate":10,"max_item_level":5,"skill":0,"resistances":[0,0,0,0]}"#;

const ROW: &str = r#"{"id":"east_field","monster":"bull_fighter","map":0,"distance":5,"start":[4,0],
"end":[4,0],"facing":254,"count":15}"#;

const MONSTER_FILE: &str = "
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

const SUMMON: &str = "places = 20
[skills.summon_goblin]
client = { number = 30 }
classes = ['magic_gladiator']
cost = { mana = 40 }
target = { kind = 'self' }
summons = 'goblin'
";

fn list(objects: &[&str]) -> String {
    format!("[{}]", objects.join(","))
}

fn rejection(monsters: &str, rows: &str) -> io::Result<String> {
    let fixture = Fixture::new()?;
    let error = fixture
        .load()
        .and_then(|mut generation| generation.apply_population(monsters, rows))
        .err();
    Ok(error.map(|error| error.to_string()).unwrap_or_default())
}

#[test]
fn loading_for_the_database_never_reads_the_monster_files() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/monsters.toml", "not toml [")?;
    fs::create_dir(fixture.path().join("content/spawns.toml"))?;
    assert!(
        load_for_world(fixture.path(), "fixture", None, None)
            .map(|server| server.generation)
            .is_err()
    );
    let generation = fixture.load().expect("monster files are not read");
    assert!(generation.monsters.is_empty());
    assert!(generation.spawns.is_empty());
    Ok(())
}

#[test]
fn a_published_population_replaces_the_current_one() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let mut generation = fixture.load().expect("valid generation");
    let second = ROW
        .replace("east_field", "west_field")
        .replace("\"count\":15", "\"count\":2,\"life\":7,\"respawn_seconds\":null");
    generation
        .apply_population(&list(&[MONSTER]), &list(&[ROW, &second]))
        .expect("valid population");
    let kind = &generation.monsters[0];
    let spawns: Vec<_> = generation
        .spawns
        .iter()
        .map(|spawn| (spawn.id.as_deref(), spawn.count.get(), spawn.life(kind).get()))
        .collect();
    assert_eq!(spawns, [(Some("east_field"), 15, 120), (Some("west_field"), 2, 7)]);
    generation.apply_population("[]", "[]").expect("an empty publication");
    assert!(generation.monsters.is_empty());
    assert!(generation.spawns.is_empty());
    Ok(())
}

#[test]
fn a_rejected_population_leaves_the_previous_one() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let mut generation = fixture.load().expect("valid generation");
    generation
        .apply_population(&list(&[MONSTER]), &list(&[ROW]))
        .expect("valid population");
    let other = MONSTER.replace("bull_fighter", "hound");
    assert!(generation.apply_population(&list(&[&other]), &list(&[ROW])).is_err());
    assert_eq!(generation.monsters[0].key, "bull_fighter");
    assert_eq!(generation.spawns.len(), 1);
    Ok(())
}

#[test]
fn a_population_without_a_summoned_monster_is_refused() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/skills.toml", SUMMON)?;
    let mut generation = fixture.load().expect("monsters have not arrived yet");

    let error = generation.apply_population(&list(&[MONSTER]), &list(&[ROW]));

    let reason = error.err().map(|error| error.to_string()).unwrap_or_default();
    assert!(
        reason.contains("summon_goblin") && reason.contains("\"goblin\""),
        "{reason}"
    );
    assert!(generation.monsters.is_empty());
    let goblin = MONSTER
        .replace("bull_fighter", "goblin")
        .replace("\"number\":0", "\"number\":26");
    generation
        .apply_population(&list(&[MONSTER, &goblin]), &list(&[ROW]))
        .expect("the summoned monster is published");
    Ok(())
}

#[test]
fn a_summoned_monster_is_found_by_key_and_not_by_number() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/skills.toml", SUMMON)?;
    let mut generation = fixture.load().expect("monsters have not arrived yet");
    let namesake = MONSTER
        .replace("bull_fighter", "another")
        .replace("\"number\":0", "\"number\":26");
    let goblin = MONSTER
        .replace("bull_fighter", "goblin")
        .replace("\"number\":0", "\"number\":77");

    let refused = generation.apply_population(&list(&[MONSTER, &namesake]), &list(&[ROW]));

    let reason = refused.err().map(|error| error.to_string()).unwrap_or_default();
    assert!(reason.contains("\"goblin\""), "{reason}");
    generation
        .apply_population(&list(&[MONSTER, &goblin]), &list(&[ROW]))
        .expect("the key is enough");
    Ok(())
}

#[test]
fn a_renamed_summoned_species_is_recovered_by_naming_its_key() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let skill = SUMMON.replace("goblin", "assassin");
    fixture.write("content/skills.toml", &skill)?;
    let renamed = MONSTER
        .replace("bull_fighter", "my_assassin")
        .replace("\"number\":0", "\"number\":21");
    let monsters = list(&[MONSTER, &renamed]);

    let mut generation = fixture.load().expect("monsters have not arrived yet");

    let refused = generation.apply_population(&monsters, &list(&[ROW]));

    let reason = refused.err().map(|error| error.to_string()).unwrap_or_default();
    assert!(
        reason.contains("\"summon_assassin\"") && reason.contains("summons = \"assassin\""),
        "{reason}"
    );
    assert!(reason.contains("the key under which it is published"), "{reason}");
    fixture.write(
        "content/skills.toml",
        &skill.replace("summons = 'assassin'", "summons = 'my_assassin'"),
    )?;
    let mut generation = fixture.load().expect("valid generation");
    generation
        .apply_population(&monsters, &list(&[ROW]))
        .expect("the skill names the key of the population");
    Ok(())
}

#[test]
fn monster_files_without_a_summoned_monster_are_refused() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/skills.toml", SUMMON)?;
    fixture.write("content/monsters.toml", MONSTER_FILE)?;
    fixture.write("content/spawns.toml", "")?;

    let error = load_for_world(fixture.path(), "fixture", None, None);

    let reason = error.err().map(|error| error.to_string()).unwrap_or_default();
    assert!(reason.contains("summon_goblin"), "{reason}");
    Ok(())
}

#[test]
fn rejects_population_text_that_is_not_two_lists_of_exact_objects() -> io::Result<()> {
    let monsters = list(&[MONSTER]);
    let rows = list(&[ROW]);
    let positional = r#"[["east_field","bull_fighter",0,5,[4,0],[4,0],254,15,null,null]]"#;
    for (monsters, rows, reason) in [
        (
            monsters.clone(),
            rows.replace("\"id\":\"east_field\",", ""),
            "missing field `id`",
        ),
        (
            monsters.clone(),
            rows.replace("\"east_field\"", "null"),
            "invalid type: null",
        ),
        (
            monsters.clone(),
            rows.replace("\"map\":0", "\"map\":0,\"extra\":1"),
            "unknown field `extra`",
        ),
        (
            monsters.clone(),
            rows.replace("\"map\":0", "\"map\":0,\"map\":0"),
            "duplicate field `map`",
        ),
        (
            monsters.replace("\"skill\":0", "\"skill\":0,\"extra\":1"),
            rows.clone(),
            "unknown field `extra`",
        ),
        (
            monsters.replace("\"skill\":0,", ""),
            rows.clone(),
            "missing field `skill`",
        ),
        (monsters.clone(), positional.to_owned(), "invalid type: sequence"),
        (MONSTER.to_owned(), rows.clone(), "invalid type: map"),
    ] {
        let error = rejection(&monsters, &rows)?;
        assert!(error.contains(reason), "{reason}: {error:?}");
    }
    Ok(())
}

#[test]
fn a_published_population_follows_the_catalog_rules() -> io::Result<()> {
    let monsters = list(&[MONSTER]);
    let rows = list(&[ROW]);
    for (monsters, rows, reason) in [
        (
            monsters.replace("\"life\":120", "\"life\":0"),
            rows.clone(),
            "life must be positive",
        ),
        (
            monsters.clone(),
            rows.replace("bull_fighter", "hound"),
            "unknown monster",
        ),
        (
            monsters.clone(),
            rows.replace("\"map\":0", "\"map\":7"),
            "unknown map 7",
        ),
        (monsters.clone(), rows.replace("east_field", "East"), "invalid id"),
        (monsters.clone(), list(&[ROW, ROW]), "duplicate id"),
        (
            monsters.clone(),
            rows.replace("[4,0]", "[0,0]"),
            "no cell to be born on",
        ),
    ] {
        let error = rejection(&monsters, &rows)?;
        assert!(error.contains(reason), "{reason}: {error:?}");
    }
    Ok(())
}

#[test]
fn a_population_cannot_exceed_the_actor_capacity() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write(
        "content/npcs.toml",
        "[[npc]]\nkey = 'keeper'\nkind = 'vault'\nmap = 0\ncell = { x = 4, y = 0 }\nfacing = 1\nclass = 240\n",
    )?;
    let mut generation = fixture.load().expect("valid generation");
    let monsters = list(&[MONSTER]);
    let full = list(&[&ROW.replace("\"count\":15", "\"count\":4798")]);
    generation.apply_population(&monsters, &full).expect("exactly full");
    let over = list(&[&ROW.replace("\"count\":15", "\"count\":4799")]);
    let error = generation.apply_population(&monsters, &over).expect_err("one too many");
    assert!(error.to_string().contains("4799"), "{error}");
    Ok(())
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

    fn write(&self, file: &str, text: &str) -> io::Result<()> {
        fs::write(self.path().join(file), text)
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn load(&self) -> Result<Generation, ContentError> {
        load_for_database(self.path(), "fixture", None, None).map(|server| server.generation)
    }
}
