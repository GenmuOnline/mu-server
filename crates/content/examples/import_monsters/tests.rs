use std::fs;
use std::path::PathBuf;

use super::convert;
use super::support::TestDirectory;

const SPIDER: &str =
    "3\t1\t\"Spider\"\t\t2\t40\t0\t6\t8\t1\t0\t10\t1\t2\t0\t1\t5\t400\t1800\t10\t2\t120\t10\t5\t0\t0\t0\t0\t0";
const GOBLIN: &[u8] =
    b"26\t1\t\"Goblin\xB0\"\t\t3\t60\t0\t9\t11\t2\t0\t15\t2\t2\t0\t1\t4\t400\t1800\t10\t2\t120\t10\t5\t0\t0\t0\t0\t0";
const RED_DRAGON: &str = "42\t1\t\"Red Dragon\"\t\t149\t9999999\t0\t99999\t200000\t500000\t5000\t99999\t50000\t3\t150\t3\t5\t400\t50000\t10\t2\t120\t10\t4\t0\t9\t7\t9\t9";

struct Import {
    directory: TestDirectory,
}

impl Import {
    fn new(monsters: &[&[u8]], spawns: &str) -> Self {
        let directory = TestDirectory::new().unwrap();
        let mut catalog = b"// header\r\n\r\n".to_vec();
        for row in monsters {
            catalog.extend_from_slice(row);
            catalog.extend_from_slice(b"\r\n");
        }
        catalog.extend_from_slice(b"end\r\n");
        fs::write(directory.path().join("Monster.txt"), catalog).unwrap();
        fs::write(directory.path().join("MonsterSetBase.txt"), spawns).unwrap();
        fs::create_dir(directory.path().join("out")).unwrap();
        Self { directory }
    }

    fn run(&self) -> Result<(), String> {
        let path = self.directory.path();
        convert(
            &path.join("Monster.txt"),
            &path.join("MonsterSetBase.txt"),
            &path.join("out"),
        )
    }

    fn output(&self, name: &str) -> PathBuf {
        self.directory.path().join("out").join(name)
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.output(name)).unwrap()
    }

    fn outputs(&self) -> usize {
        fs::read_dir(self.directory.path().join("out")).unwrap().count()
    }
}

fn section_one(rows: &[&str]) -> String {
    format!("// spots\r\n1\r\n{}\r\nend\r\n", rows.join("\r\n"))
}

#[test]
fn names_the_goblin_without_its_byte_outside_ascii() {
    let import = Import::new(&[GOBLIN], &section_one(&[" 26 3 30 128 0 251 128 -1 45 //Goblin"]));
    import.run().unwrap();
    assert!(import.read("monsters.toml").contains("key = \"goblin\"\nnumber = 26\n"));
    assert!(import.read("spawns.toml").contains("monster = \"goblin\"\n"));
}

#[test]
fn keeps_every_large_value_of_the_red_dragon() {
    let spawns = section_one(&["42 0 10 198 108 199 109 -1 1 //red dragon boss"]);
    let import = Import::new(&[RED_DRAGON.as_bytes()], &spawns);
    import.run().unwrap();
    assert_eq!(
        import.read("monsters.toml"),
        "[[monster]]\nkey = \"red_dragon\"\nnumber = 42\nattribute = 2\nlevel = 149\nlife = 9999999\n\
         damage = [99999, 200000]\ndefense = 500000\nmagic_defense = 5000\naccuracy = 99999\nevasion = 50000\n\
         move_range = 3\nattack_type = 150\nattack_range = 3\nview_range = 5\nmove_milliseconds = 400\n\
         attack_milliseconds = 50000\nrespawn_seconds = 10\nitem_rate = 120\nmoney_rate = 10\n\
         max_item_level = 4\nskill = 0\nresistances = [9, 7, 9, 9]\n"
    );
}

#[test]
fn writes_only_referenced_species_in_number_order() {
    let unused = SPIDER.replacen('3', "8", 1);
    let spawns = section_one(&["26 3 30 1 2 3 4 -1 5", "3 0 30 1 2 3 4 -1 5"]);
    let import = Import::new(&[GOBLIN, unused.as_bytes(), SPIDER.as_bytes()], &spawns);
    import.run().unwrap();
    let catalog = import.read("monsters.toml");
    let numbers: Vec<_> = catalog.lines().filter(|line| line.starts_with("number")).collect();
    assert_eq!(numbers, ["number = 3", "number = 26"]);
}

#[test]
fn imports_only_ordinary_spawns_of_lorencia_and_noria_in_source_order() {
    let spawns = [
        "0\n 3 0 0 127 88 3 //npc\nend",
        "1\n 3 3 30 10 20 30 40 -1 45\n 99 2 5 222 881 223 82 -2 15\n //3 1 5 30 660 31 61 -2 15\n \
         3 0 5 180 127 181 128 2 15\nend",
        "3\n 3 0 3 1 1 2 2 -1 5\nend",
    ]
    .join("\n");
    let import = Import::new(&[SPIDER.as_bytes()], &spawns);
    import.run().unwrap();
    assert_eq!(
        import.read("spawns.toml"),
        "[[spawn]]\nmonster = \"spider\"\nmap = 3\ndistance = 30\nstart = [10, 20]\nend = [30, 40]\n\
         facing = 255\ncount = 45\n\n[[spawn]]\nmonster = \"spider\"\nmap = 0\ndistance = 5\n\
         start = [180, 127]\nend = [181, 128]\nfacing = 2\ncount = 15\n"
    );
}

#[test]
fn keeps_reversed_extremes_and_the_fixed_birth_facing() {
    let import = Import::new(&[SPIDER.as_bytes()], &section_one(&["3 0 5 92 127 93 94 -2 15"]));
    import.run().unwrap();
    let spawns = import.read("spawns.toml");
    assert!(
        spawns.contains("start = [92, 127]\nend = [93, 94]\nfacing = 254\n"),
        "{spawns}"
    );
}

fn rejection(monsters: &[&[u8]], spawns: &str) -> String {
    let import = Import::new(monsters, spawns);
    let error = import.run().unwrap_err();
    assert_eq!(import.outputs(), 0, "a rejected import left files behind");
    error
}

#[test]
fn rejects_a_species_row_with_a_missing_column() {
    let short = &SPIDER.as_bytes()[..SPIDER.len() - 2];
    let error = rejection(&[short], &section_one(&["3 0 5 1 2 3 4 -1 5"]));
    assert!(error.contains("Monster.txt:3:"), "{error}");
}

#[test]
fn rejects_the_same_species_twice() {
    let rows = [SPIDER.as_bytes(), SPIDER.as_bytes()];
    let error = rejection(&rows, &section_one(&["3 0 5 1 2 3 4 -1 5"]));
    assert!(error.contains("Monster.txt:4:"), "{error}");
}

#[test]
fn rejects_two_species_that_would_share_a_key() {
    let twin = SPIDER.replacen('3', "8", 1);
    let spawns = section_one(&["3 0 5 1 2 3 4 -1 5", "8 0 5 1 2 3 4 -1 5"]);
    let error = rejection(&[SPIDER.as_bytes(), twin.as_bytes()], &spawns);
    assert!(error.contains("Monster.txt:4:") && error.contains("spider"), "{error}");
}

#[test]
fn rejects_defective_spawn_rows_with_their_line() {
    for row in [
        "3 0 5 1 2 3 4 -1",
        "3 0 5 1 256 3 4 -1 5",
        "3 0 5 1 2 3 4 -3 5",
        "3 0 5 1 2 3 4 -1 many",
        "3 x 5 1 2 3 4 -1 5",
        "8 0 5 1 2 3 4 -1 5",
    ] {
        let error = rejection(&[SPIDER.as_bytes()], &section_one(&[row]));
        assert!(error.contains("MonsterSetBase.txt:3:"), "{row}: {error}");
    }
}

#[test]
fn rejects_truncated_or_missing_sections() {
    for spawns in ["1\n3 0 5 1 2 3 4 -1 5\n", "0\nend\n", "1\nend\n1\nend\n"] {
        let error = rejection(&[SPIDER.as_bytes()], spawns);
        assert!(error.contains("MonsterSetBase.txt:"), "{spawns:?}: {error}");
    }
}

#[test]
fn rejects_a_truncated_species_catalog() {
    let import = Import::new(&[], &section_one(&["3 0 5 1 2 3 4 -1 5"]));
    fs::write(import.directory.path().join("Monster.txt"), SPIDER).unwrap();
    let error = import.run().unwrap_err();
    assert!(error.contains("Monster.txt:") && error.contains("end"), "{error}");
}

#[test]
fn never_overwrites_or_publishes_half_of_the_result() {
    for existing in ["monsters.toml", "spawns.toml"] {
        let import = Import::new(&[SPIDER.as_bytes()], &section_one(&["3 0 5 1 2 3 4 -1 5"]));
        fs::write(import.output(existing), "kept").unwrap();
        let error = import.run().unwrap_err();
        assert!(error.contains(existing) && error.contains("already exists"), "{error}");
        assert_eq!(import.read(existing), "kept");
        assert_eq!(import.outputs(), 1);
    }
}
