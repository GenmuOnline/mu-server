//! What the operator and the players see of a `reload`.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::{BuyItem, BuyItemResult, EnterWorld, ZenBalance};
use sqlx::PgPool;

use crate::attack::still_monsters;
use crate::characters::{Generation, create_character, creation_result, signed_in};
use crate::experience::{enter_among, hunt, rule_that_in_play, seed_hunt, until_experience};
use crate::login::{greet, log_text, start};
use crate::npc::{shop_window, talk};
use crate::program::{Running, read_stderr, spawn, type_into, wait_for_exit};
use crate::support::{Client, PASSWORD, WAIT, account, config_text, url_of};
use crate::world::{OPEN_CELL, Player, seed};

const WELCOME: &str = include_str!("../../../../generations/season-1/scripts/welcome.luau");
const MUNA: &str = include_str!("../../../../config/muna.example.toml");
const UNCHANGED: &str = "the file is good; the reward rates did not change";
// `Generation::apply` points the module at the world's own copy.
const TRAVEL: &str = concat!(
    "\n[commands.move]\nmodule='",
    env!("CARGO_MANIFEST_DIR"),
    "/../../generations/season-1/scripts/move.luau'\nmemory_bytes=1048576\nexecution_milliseconds=1000\n",
    "[commands.move.travel]\nenabled=true\n[commands.move.travel.arrivals]\nlorencia={x=133,y=127}\n"
);
const MOVE: &str = include_str!("../../../../generations/season-1/scripts/move.luau");
const REPACK: &str = "previous_xp=1000.0 previous_common_chance=0.42857142857142855 previous_zen=2500.0";

const XP_RULE: &str = "scripts/monster_experience.luau";
const XP_ONE: &str = "[rewards.experience]\nmonster_multiplier = 1.0\n";
const DELAYED_RESOURCES: &str = include_str!("../shared/delayed-resources.toml");
const LORENCIA_KRIS: &str = "key = \"lorencia\"\nentries = [\n  { slot = 0, item = \"kris\", raw_price = 245 },\n";
const LORENCIA_AXE: &str = "  { slot = 1, item = \"small_axe\", raw_price = 84 },\n";
const KRIS_HEAD: &str = "[[item]]\nkey = \"kris\"\nclient = { group = 0, number = 0 }\nsize = [1, 2]\n";
const SMALL_AXE_HEAD: &str = "[[item]]\nkey = \"small_axe\"\nclient = { group = 1, number = 0 }\nsize = [1, 3]\n";
const SHOP_CELL: [u8; 2] = [116, 141];
const ORIGINAL_STOCK: [u8; 22] = [
    0xc2, 0, 22, 0x31, 0, 2, 0, 0, 0, 20, 0, 0, 0, 0, 1, 0, 0, 18, 0, 0, 0x10, 0,
];
const RESTARTED_STOCK: [u8; 14] = [0xc2, 0, 14, 0x31, 0, 1, 0, 0, 0, 21, 0, 0, 0, 0];

/// Every line `mu-world` answers from now on.
pub(super) fn answers_of(running: &mut Running) -> Receiver<String> {
    let stdout = running.child.stdout.take().expect("piped stdout");
    let (sender, answers) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = sender.send(line);
        }
    });
    answers
}

/// A running world whose generation and settings the test can edit.
struct World {
    running: Running,
    answers: Receiver<String>,
    generation: Generation,
    settings: PathBuf,
}

impl World {
    async fn start(pool: &PgPool, label: &str, settings: &str) -> Self {
        Self::amended(pool, label, settings, |config| config).await
    }

    async fn amended(pool: &PgPool, label: &str, settings: &str, amend: impl FnOnce(String) -> String) -> Self {
        let generation = Generation::copy(label);
        generation.add_module("welcome", WELCOME);
        generation.add_module("move", MOVE);
        generation.write("world.toml", settings);
        Self::from_generation(pool, label, generation, amend).await
    }

    async fn from_generation(
        pool: &PgPool,
        label: &str,
        generation: Generation,
        amend: impl FnOnce(String) -> String,
    ) -> Self {
        let path = generation.path("world.toml");
        let line = format!("[world]\ncontent_settings = '{}'\n", path.display());
        let mut running = start(pool, label, "[log]\ndirectory = \"logs\"", |config| {
            generation.apply(amend(config)).replace("[world]\n", &line)
        })
        .await;
        let answers = answers_of(&mut running);
        Self {
            running,
            answers,
            generation,
            settings: path,
        }
    }

    fn type_line(&mut self, line: &str) {
        type_into(&mut self.running, &format!("{line}\n"));
    }

    fn answer(&self) -> String {
        self.answers.recv_timeout(WAIT).expect("an answer from mu-world")
    }

    fn reload(&mut self) -> String {
        self.type_line("reload");
        self.answer()
    }

    fn edit(&self, file: &str, from: &str, to: &str) {
        let path = self.generation.path(file);
        let text = fs::read_to_string(&path).expect("read a file of the world");
        assert!(text.contains(from), "{file} lacks {from:?}");
        fs::write(path, text.replacen(from, to, 1)).expect("edit a file of the world");
    }

    fn set_experience(&self, rate: &str) {
        let settings = fs::read_to_string(&self.settings).expect("the settings");
        let kept = settings.split("\n[rewards.experience]").next().unwrap_or_default();
        fs::write(
            &self.settings,
            format!("{kept}\n[rewards.experience]\nmonster_multiplier = {rate}\n"),
        )
        .expect("the settings");
    }

    fn edit_config(&self, from: &str, to: &str) {
        let path = self.running.scratch.join("mu-world.toml");
        let text = fs::read_to_string(&path).expect("read the configuration");
        assert!(text.contains(from), "the configuration lacks {from:?}");
        fs::write(path, text.replacen(from, to, 1)).expect("edit the configuration");
    }

    fn quit(self) -> Vec<String> {
        self.quit_and_read_log().0
    }

    /// The log file is written in the background, so it is only complete once the world has stopped.
    fn quit_and_read_log(mut self) -> (Vec<String>, String) {
        let log = self.stop();
        (self.answers.iter().collect(), log)
    }

    fn stop(&mut self) -> String {
        self.type_line("quit");
        assert!(wait_for_exit(&mut self.running).success());
        log_text(&self.running)
    }
}

/// `turn` and `now_ms` depend on when the order arrived; every other field is fixed.
fn assert_applied(answer: &str, headline: &str, values: &str) -> (u64, u128) {
    let expected = format!("{headline} {values} world=0 turn=");
    let rest = answer
        .strip_prefix(&expected)
        .unwrap_or_else(|| panic!("{answer}\nexpected {expected}"));
    let (turn, now) = rest.split_once(" now_ms=").expect("the time of the turn");
    let turn = turn.parse::<u64>().expect("the publication turn");
    assert!(turn > 0, "{answer}");
    let now = now.parse::<u128>().expect("milliseconds since world startup");
    (turn, now)
}

#[sqlx::test]
async fn reload_with_arguments_shows_its_usage_and_reads_nothing(pool: PgPool) {
    let mut world = World::start(&pool, "reload-usage", "").await;
    fs::write(&world.settings, "not toml").expect("break the settings");
    world.type_line("reload ahora");

    assert_eq!(world.answer(), "usage: reload");
    let (_, log) = world.quit_and_read_log();
    assert!(!log.contains("reload refused"), "{log}");
}

#[sqlx::test]
async fn new_rates_apply_without_cutting_or_telling_the_players(pool: PgPool) {
    seed(&pool, "Playing", "Knight", OPEN_CELL).await;
    let mut world = World::start(&pool, "reload-rates", "").await;
    let mut player = Player::login(&world.running, "Playing", false).await;
    player.enter("Knight", OPEN_CELL).await;

    world.set_experience("5.0");
    let answer = world.reload();

    let values = format!("{REPACK} applied_xp=5.0 applied_common_chance=0.42857142857142855 applied_zen=2500.0");
    assert_applied(&answer, "reward rates applied", &values);
    player.client.expect_silence(Duration::from_millis(300)).await;
    player.step_east(OPEN_CELL, false).await;
    player
        .sees_move(player.key, [OPEN_CELL[0] + 1, OPEN_CELL[1]], 0x70)
        .await;
    let (_, log) = world.quit_and_read_log();
    assert_eq!(log.matches("reward rates applied").count(), 1, "{log}");
    assert!(log.contains(r#""applied_xp":"5.0""#), "{log}");
}

#[sqlx::test]
async fn enabling_pvp_without_death_rules_refuses_the_new_experience_rate(pool: PgPool) {
    let mut world = World::start(&pool, "reload-pvp-without-death", "").await;
    let profile = "profiles/repack-1.02i.toml";
    let original = fs::read_to_string(world.generation.path(profile)).expect("read the profile");
    let (before, after) = original.split_once("[death]").expect("the bundled death rules");
    let (_, progression) = after.split_once("[progression.").expect("the progression rules");
    world
        .generation
        .write(profile, &format!("{before}[progression.{progression}"));
    world.edit_config("pvp = false", "pvp = true");
    world.set_experience("5.0");

    let refused = world.reload();
    let config = world.running.scratch.join("mu-world.toml");
    assert!(refused.starts_with("reload refused: "), "{refused}");
    assert!(
        refused.contains(&format!("{}:11: world.game_profile", config.display())),
        "{refused}"
    );
    assert!(
        refused.contains(world.generation.path(profile).to_str().unwrap()),
        "{refused}"
    );
    assert!(refused.contains("[death]") && refused.contains("PvP"), "{refused}");

    world.generation.write(profile, &original);
    world.edit_config("pvp = true", "pvp = false");
    let values = format!("{REPACK} applied_xp=5.0 applied_common_chance=0.42857142857142855 applied_zen=2500.0");
    assert_applied(&world.reload(), "reward rates applied", &values);
}

#[sqlx::test]
async fn a_second_reload_without_edits_changes_nothing(pool: PgPool) {
    let mut world = World::start(&pool, "reload-equal", "").await;
    assert_eq!(world.reload(), UNCHANGED);

    world.set_experience("1000.0");
    assert_eq!(world.reload(), UNCHANGED);
    fs::write(&world.settings, "").expect("remove the redundant rate");
    assert_eq!(world.reload(), UNCHANGED);
    let (unread, log) = world.quit_and_read_log();
    assert_eq!(log.matches(UNCHANGED).count(), 3, "{log}");
    assert!(
        !log.contains("restart_to_apply") && !log.contains(" applied ") && !log.contains(" applied\""),
        "{log}"
    );
    assert_eq!(unread, Vec::<String>::new());
}

#[sqlx::test]
async fn reloading_name_parts_reports_that_the_client_settings_need_a_restart(pool: PgPool) {
    account(&pool, "Player").await;
    let mut world = World::start(&pool, "reload-client-name-parts", "").await;
    world.edit_config("[client]", "[client]\nrefused_name_parts = []");

    assert_eq!(world.reload(), UNCHANGED);
    assert_eq!(world.answer(), "restart to apply: client");
    let mut client = signed_in(&world.running).await;
    create_character(&mut client, b"webzen1", 0).await;
    creation_result(&mut client, 0).await;
    drop(client);
    let (_, log) = world.quit_and_read_log();
    assert_eq!(log.matches(r#""restart_to_apply":"client""#).count(), 1, "{log}");
}

#[sqlx::test]
async fn a_setting_that_needs_a_restart_is_listed_next_to_what_was_applied(pool: PgPool) {
    let mut world = World::amended(&pool, "reload-restart", "", |config| {
        config + "\n[limits]\nconnections_per_address = 2\n"
    })
    .await;
    world.set_experience("5.0");
    world.edit_config("connections_per_address = 2", "connections_per_address = 3");

    let values = format!("{REPACK} applied_xp=5.0 applied_common_chance=0.42857142857142855 applied_zen=2500.0");
    assert_applied(&world.reload(), "reward rates applied", &values);
    assert_eq!(world.answer(), "restart to apply: limits");
    let _first = greet(&world.running).await;
    let _second = greet(&world.running).await;
    let mut third = Client::connect(world.running.address, false).await;
    third.expect_closed(WAIT).await;
    assert_eq!(world.reload(), UNCHANGED);
    assert_eq!(world.answer(), "restart to apply: limits");
    let (_, log) = world.quit_and_read_log();
    assert_eq!(log.matches(r#""restart_to_apply":"limits""#).count(), 2, "{log}");
    assert_eq!(log.matches("reward rates applied").count(), 1, "{log}");
}

#[sqlx::test]
async fn new_experience_applies_while_a_new_loot_priority_waits_for_a_restart(pool: PgPool) {
    let settings = "[loot]\npriority_seconds = 30\n\n[rewards.experience]\nmonster_multiplier = 1.5\n";
    let mut world = World::start(&pool, "reload-priority", settings).await;
    world.edit("world.toml", "priority_seconds = 30", "priority_seconds = 20");
    world.set_experience("5.0");

    let answer = world.reload();

    let values = "previous_xp=1.5 previous_common_chance=0.42857142857142855 previous_zen=2500.0 \
                  applied_xp=5.0 applied_common_chance=0.42857142857142855 applied_zen=2500.0";
    assert_applied(&answer, "reward rates applied", values);
    assert_eq!(world.answer(), "restart to apply: generation");
}

#[sqlx::test]
async fn an_invalid_file_or_module_keeps_everything_in_force(pool: PgPool) {
    let settings = MUNA.replace("modules = []", "modules = ['welcome']");
    let mut world = World::start(&pool, "reload-invalid", &settings).await;
    world.set_experience("-1.0");
    let refused = world.reload();
    assert!(
        refused.starts_with("reload refused: ") && refused.contains("world.toml:"),
        "{refused}"
    );

    world.set_experience("2.0");
    world.generation.add_module("welcome", "this is not Luau");
    let refused = world.reload();
    assert!(
        refused.starts_with("reload refused: ") && refused.contains("welcome.luau"),
        "{refused}"
    );

    world.generation.add_module("welcome", WELCOME);
    let answer = world.reload();
    let values = format!("{REPACK} applied_xp=2.0 applied_common_chance=0.42857142857142855 applied_zen=2500.0");
    assert_applied(&answer, "reward rates applied", &values);
    let (_, log) = world.quit_and_read_log();
    assert_eq!(log.matches("reload refused").count(), 2, "{log}");
}

#[sqlx::test]
async fn an_edited_module_applies_the_rules_and_keeps_the_rates(pool: PgPool) {
    let settings = MUNA.replace("modules = []", "modules = ['welcome']");
    let mut world = World::start(&pool, "reload-rules", &settings).await;
    world.generation.add_module("welcome", &format!("{WELCOME}-- edited\n"));

    let values = format!("{REPACK} applied_xp=1000.0 applied_common_chance=0.42857142857142855 applied_zen=2500.0");
    assert_applied(&world.reload(), "MUna rules applied", &values);

    world.generation.add_module("welcome", WELCOME);
    world.set_experience("5.0");
    let values = format!("{REPACK} applied_xp=5.0 applied_common_chance=0.42857142857142855 applied_zen=2500.0");
    assert_applied(&world.reload(), "reward rates and MUna rules applied", &values);
}

#[sqlx::test]
async fn an_edited_experience_rule_applies_and_a_broken_one_is_refused(pool: PgPool) {
    let mut world = World::start(&pool, "reload-experience", "").await;
    let file = "scripts/monster_experience.luau";
    let rule = fs::read_to_string(world.generation.path(file)).expect("the experience rule");
    world.generation.write(file, "this is not Luau");
    let refused = world.reload();
    assert!(
        refused.starts_with("reload refused: monster experience: ") && refused.contains("monster_experience.luau"),
        "{refused}"
    );

    world.generation.write(file, &format!("{rule}-- edited\n"));
    let values = format!("{REPACK} applied_xp=1000.0 applied_common_chance=0.42857142857142855 applied_zen=2500.0");
    assert_applied(&world.reload(), "MUna rules applied", &values);
}

#[sqlx::test]
async fn a_new_module_list_grants_its_kit_to_later_characters(pool: PgPool) {
    account(&pool, "Before").await;
    account(&pool, "After").await;
    let mut world = World::start(&pool, "reload-kits", MUNA).await;
    create_dark_lord(&world.running, "Before").await;

    world.edit("world.toml", "modules = []", "modules = ['welcome']");
    assert!(world.reload().starts_with("MUna rules applied "));
    create_dark_lord(&world.running, "After").await;

    let rings: Vec<(String, i64)> = sqlx::query_as(
        "SELECT c.name, count(*) FROM items i JOIN characters c ON c.id = i.character_id \
         WHERE i.definition LIKE 'ring_of_warrior%' GROUP BY c.name",
    )
    .fetch_all(&pool)
    .await
    .expect("the rings");
    assert_eq!(rings, [("After".to_owned(), 2)]);
}

#[sqlx::test]
async fn another_game_profile_waits_for_a_restart_with_everything_else(pool: PgPool) {
    let mut world = World::start(&pool, "reload-profile", "").await;
    let profiles = world.generation.path("profiles");
    fs::copy(profiles.join("repack-1.02i.toml"), profiles.join("other.toml")).expect("a second profile");
    world.edit(
        "profiles/other.toml",
        "monster_multiplier = 1000.0",
        "monster_multiplier = 3.0",
    );
    world.edit_config("game_profile = \"repack-1.02i\"", "game_profile = \"other\"");

    assert_eq!(world.reload(), UNCHANGED);
    assert_eq!(world.answer(), "restart to apply: world.game_profile");
}

#[sqlx::test]
async fn adding_muna_or_changing_how_vaults_charge_keeps_the_rates_too(pool: PgPool) {
    let mut world = World::start(&pool, "reload-modality", "").await;
    world.set_experience("2.0");
    let base = fs::read_to_string(&world.settings).expect("the settings");
    let muna = MUNA.replace("modules = []", "modules = ['welcome']");
    fs::write(&world.settings, format!("{base}\n{muna}")).expect("add MUna");

    assert_eq!(world.reload(), UNCHANGED);
    assert_eq!(world.answer(), "restart to apply: generation");

    fs::write(&world.settings, base).expect("remove MUna");
    world.edit_config("[client]", "[vaults]\nwithdrawal_fee_zen = 1\n\n[client]");
    assert_eq!(world.reload(), UNCHANGED);
    assert_eq!(world.answer(), "restart to apply: vaults");
}

#[sqlx::test]
async fn an_edited_shop_or_catalog_only_asks_for_a_restart(pool: PgPool) {
    seed(&pool, "Customer", "Buyer", SHOP_CELL).await;
    let generation = Generation::copy("reload-shop");
    include_shops(&generation);
    generation.write("world.toml", DELAYED_RESOURCES);
    let mut world = World::from_generation(&pool, "reload-shop", generation, |config| config).await;
    let mut customer = enter_shop(&world).await;
    assert_eq!(stock(&mut customer).await.as_bytes(), ORIGINAL_STOCK);

    for (file, before, after) in shop_and_catalog_edits() {
        world.edit(file, &before, &after);
        assert_eq!(world.reload(), UNCHANGED);
        assert_eq!(world.answer(), "restart to apply: generation");
        assert_eq!(stock(&mut customer).await.as_bytes(), ORIGINAL_STOCK);

        world.edit(file, &after, &before);
        assert_eq!(world.reload(), UNCHANGED);
    }
    let (extra, log) = world.quit_and_read_log();
    assert!(extra.is_empty(), "{extra:?}");
    assert_eq!(log.matches(r#""restart_to_apply":"generation""#).count(), 2, "{log}");
}

#[sqlx::test]
async fn the_small_axe_keeps_its_live_durability_until_restart(pool: PgPool) {
    seed(&pool, "Customer", "Buyer", SHOP_CELL).await;
    let generation = Generation::copy("reload-axe-durability");
    include_shops(&generation);
    generation.write("world.toml", DELAYED_RESOURCES);
    let mut world = World::from_generation(&pool, "reload-axe-durability", generation, |config| config).await;
    let mut customer = enter_shop(&world).await;
    assert_eq!(stock(&mut customer).await.as_bytes(), ORIGINAL_STOCK);

    let before = format!("{SMALL_AXE_HEAD}durability = 18");
    let after = format!("{SMALL_AXE_HEAD}durability = 19");
    world.edit("content/items.toml", &before, &after);
    assert_eq!(world.reload(), UNCHANGED);
    assert_eq!(world.answer(), "restart to apply: generation");
    assert_eq!(stock(&mut customer).await.as_bytes(), ORIGINAL_STOCK);

    assert!(world.stop().contains(r#""restart_to_apply":"generation""#));
    let restarted =
        World::from_generation(&pool, "reload-starts-with-new-axe", world.generation, |config| config).await;
    let mut returned = enter_shop(&restarted).await;
    let mut expected = ORIGINAL_STOCK;
    expected[17] = 19;
    assert_eq!(
        stock(&mut returned).await.as_bytes(),
        expected,
        "the restarted shop sells an axe with durability 19"
    );
    assert!(restarted.quit().is_empty());
}

#[sqlx::test]
async fn a_live_reload_changes_experience_and_keeps_shop_edits_for_restart(pool: PgPool) {
    let mut world = live_hunt_world(&pool, "reload-formula-and-stock", true).await;
    let (mut knight, monsters) = enter_among(&world.running, 2).await;
    let mut customer = enter_shop(&world).await;
    assert_eq!(stock(&mut customer).await.as_bytes(), ORIGINAL_STOCK);

    for (file, before, after) in shop_and_catalog_edits() {
        world.edit(file, &before, &after);
    }
    world.edit(
        "content/shops.toml",
        LORENCIA_KRIS,
        &LORENCIA_KRIS.replace("raw_price = 245", "raw_price = 365"),
    );
    world.generation.write(XP_RULE, &fixed_experience(30));
    world.set_experience("2.0");
    assert_award(&mut knight, monsters[0], 24).await;

    let answer = world.reload();
    let (turn, now) = assert_applied(
        &answer,
        "reward rates and MUna rules applied",
        &experience_values("2.0"),
    );
    assert_eq!(world.answer(), "restart to apply: generation");
    assert_award(&mut knight, monsters[1], 60).await;
    assert_eq!(stock(&mut customer).await.as_bytes(), ORIGINAL_STOCK);
    assert_kris_purchase(&mut customer, 760, 20).await;

    world.generation.write(XP_RULE, &fixed_experience(40));
    world.set_experience("3.0");

    let log = world.stop();
    assert_publication_log(&log, turn, now);
    assert_eq!(world.answers.iter().collect::<Vec<_>>(), Vec::<String>::new());
    let restarted = World::from_generation(
        &pool,
        "reload-starts-on-disk",
        world.generation,
        with_experience_test_limits,
    )
    .await;
    let (mut knight, monsters) = enter_among(&restarted.running, 2).await;
    assert_award(&mut knight, monsters[0], 120).await;
    let mut returned = return_to_shop_with_kris(&restarted).await;
    assert_eq!(stock(&mut returned).await.as_bytes(), RESTARTED_STOCK);
    assert_kris_purchase(&mut returned, 400, 21).await;
    let saved_zen: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Buyer'")
        .fetch_one(&pool)
        .await
        .expect("the buyer's remaining Zen");
    assert_eq!(saved_zen, 400);
    assert!(restarted.quit().is_empty());
}

#[sqlx::test]
async fn a_formula_only_reload_applies_the_new_award_at_the_same_rate(pool: PgPool) {
    let mut world = live_hunt_world(&pool, "reload-only-formula", false).await;
    let (mut knight, monsters) = enter_among(&world.running, 2).await;
    assert_award(&mut knight, monsters[0], 24).await;
    world.generation.write(XP_RULE, &fixed_experience(30));

    assert_applied(&world.reload(), "MUna rules applied", &experience_values("1.0"));
    assert_award(&mut knight, monsters[1], 30).await;
    assert!(world.quit().is_empty());
}

fn shop_and_catalog_edits() -> [(&'static str, String, String); 2] {
    [
        (
            "content/shops.toml",
            format!("{LORENCIA_KRIS}{LORENCIA_AXE}]"),
            format!("{LORENCIA_KRIS}]"),
        ),
        (
            "content/items.toml",
            format!("{KRIS_HEAD}durability = 20"),
            format!("{KRIS_HEAD}durability = 21"),
        ),
    ]
}

async fn enter_shop(world: &World) -> Player {
    let mut customer = Player::login(&world.running, "Customer", false).await;
    customer.enter("Buyer", SHOP_CELL).await;
    assert_eq!(customer.client.receive().await.code(), 0x13);
    customer
}

async fn return_to_shop_with_kris(world: &World) -> Player {
    let mut customer = Player::login(&world.running, "Customer", false).await;
    customer.select("Buyer").await;
    let entry = EnterWorld::read(&customer.client.receive().await).unwrap().unwrap();
    assert_eq!(([entry.x, entry.y], entry.map, entry.zen), (SHOP_CELL, 0, 760));
    assert_eq!(
        customer.client.receive().await.as_bytes(),
        [0xc4, 0, 14, 0xf3, 0x10, 1, 12, 0, 0, 20, 0, 0, 0, 0]
    );
    customer.client.expect_empty_skill_list().await;
    assert_eq!(customer.client.receive().await.code(), 0x13);
    customer
}

async fn assert_kris_purchase(customer: &mut Player, remaining_zen: u32, durability: u8) {
    let _stock = open_shop(customer).await;
    customer.client.send(BuyItem { slot: 0 }.write().unwrap()).await;
    assert_eq!(
        customer.client.receive().await,
        ZenBalance { zen: remaining_zen }.write().unwrap(),
    );
    let bought = BuyItemResult::read(&customer.client.receive().await).unwrap().unwrap();
    assert_eq!(
        (bought.result != u8::MAX, bought.item),
        (true, vec![0, 0, durability, 0, 0, 0, 0])
    );
    customer.client.send(Packet::short(0x31, &[]).unwrap()).await;
}

async fn stock(customer: &mut Player) -> Packet {
    let stock = open_shop(customer).await;
    customer.client.send(Packet::short(0x31, &[]).unwrap()).await;
    stock
}

async fn open_shop(customer: &mut Player) -> Packet {
    talk(customer, 1).await;
    shop_window(customer).await;
    let stock = customer.client.receive().await;
    assert_eq!(stock.code(), 0x31);
    stock
}

async fn live_hunt_world(pool: &PgPool, label: &str, shopper: bool) -> World {
    seed_hunt(pool).await;
    if shopper {
        seed(pool, "Customer", "Buyer", SHOP_CELL).await;
        sqlx::query("UPDATE characters SET zen = 1000 WHERE name = 'Buyer'")
            .execute(pool)
            .await
            .expect("the buyer starts with enough Zen");
    }
    still_monsters(pool, 2).await;
    let generation = Generation::copy(label);
    if shopper {
        include_shops(&generation);
    }
    generation.write("world.toml", &format!("{DELAYED_RESOURCES}\n{XP_ONE}"));
    generation.write(XP_RULE, &fixed_experience(24));
    World::from_generation(pool, label, generation, with_experience_test_limits).await
}

fn with_experience_test_limits(config: String) -> String {
    config + "\n[limits.monster_experience]\nproposal_milliseconds = 4000\nexecution_milliseconds = 3500\n"
}

fn include_shops(generation: &Generation) {
    generation.write(
        "content/npcs.toml",
        include_str!("../../../../generations/season-1/content/npcs.toml"),
    );
    generation.write(
        "content/shops.toml",
        include_str!("../../../../generations/season-1/content/shops.toml"),
    );
}

fn fixed_experience(amount: u16) -> String {
    rule_that_in_play(&format!(
        "return {{ shares = {{ {{ recipient = kill.contributions[1].recipient, base_experience = {amount} }} }} }}"
    ))
}

async fn assert_award(knight: &mut Player, monster: [u8; 2], expected: u16) {
    hunt(knight, monster).await;
    let (_, notice) = until_experience(knight).await;
    assert_eq!(notice.key.to_be_bytes(), monster);
    assert_eq!(notice.experience, expected);
}

fn experience_values(applied: &str) -> String {
    format!(
        "previous_xp=1.0 previous_common_chance=0.42857142857142855 previous_zen=2500.0 \
         applied_xp={applied} applied_common_chance=0.42857142857142855 applied_zen=2500.0"
    )
}

fn assert_publication_log(log: &str, turn: u64, now: u128) {
    let mut entries = log
        .lines()
        .filter(|line| line.contains("reward rates and MUna rules applied"));
    let entry = entries.next().expect("one logged publication");
    assert!(entries.next().is_none(), "{log}");
    for (field, value) in [
        ("previous_xp", "1.0"),
        ("previous_common_chance", "0.42857142857142855"),
        ("previous_zen", "2500.0"),
        ("applied_xp", "2.0"),
        ("applied_common_chance", "0.42857142857142855"),
        ("applied_zen", "2500.0"),
        ("restart_to_apply", "generation"),
    ] {
        assert!(entry.contains(&format!(r#""{field}":"{value}""#)), "{entry}");
    }
    assert!(
        entry.contains(r#""level":"INFO""#) && entry.contains(r#""world":0"#),
        "{entry}"
    );
    assert!(entry.contains(&format!(r#""turn":{turn},"#)), "{entry}");
    assert!(entry.contains(&format!(r#""now_ms":"{now}""#)), "{entry}");
}

#[sqlx::test]
async fn an_edited_skill_only_asks_for_a_restart_until_it_is_reverted(pool: PgPool) {
    let mut world = World::start(&pool, "reload-skill", "").await;
    let original = "[skills.energy_ball]\nclient = { number = 17 }\nclasses = [\"dark_wizard\", \"magic_gladiator\"]\ncost = { mana = 1 }\n";
    let edited = original.replace("mana = 1", "mana = 2");
    world.edit("content/skills.toml", original, &edited);

    assert_eq!(world.reload(), UNCHANGED);
    assert_eq!(world.answer(), "restart to apply: generation");

    world.edit("content/skills.toml", &edited, original);
    assert_eq!(world.reload(), UNCHANGED);
    let (unread, log) = world.quit_and_read_log();
    assert_eq!(unread, Vec::<String>::new());
    assert_eq!(log.matches(r#""restart_to_apply":"generation""#).count(), 1, "{log}");
}

#[sqlx::test]
async fn a_piped_reload_is_refused_while_another_is_pending(pool: PgPool) {
    let mut world = slow_world(&pool, "reload-piped").await;
    account(&pool, "Nora").await;
    type_into(&mut world.running, "reload\nvip status Nora\nreload\n");

    assert_eq!(world.answer(), "reload refused: a reload is already pending");
    let mut rest = world.answer();
    while !rest.starts_with("reload refused: ") {
        rest = world.answer();
    }
    assert!(rest.contains("welcome"), "{rest}");
    let (_, log) = world.quit_and_read_log();
    assert_eq!(log.matches("a reload is already pending").count(), 1, "{log}");
}

#[sqlx::test]
async fn a_countdown_cancels_the_pending_reload_and_refuses_new_ones(pool: PgPool) {
    let mut world = slow_world(&pool, "reload-countdown").await;
    type_into(&mut world.running, "reload\nshutdown 30\nreload\n");

    assert_eq!(world.answer(), "reload refused: the world is shutting down");
    assert_eq!(world.answer(), "stopping in 30 s");
    assert_eq!(world.answer(), "reload refused: the world is shutting down");
    assert_eq!(world.quit(), Vec::<String>::new());
}

#[sqlx::test]
async fn a_countdown_that_is_too_long_leaves_the_reload_running(pool: PgPool) {
    let mut world = slow_world(&pool, "reload-too-long").await;
    type_into(&mut world.running, "reload\nshutdown 999999\n");

    assert!(world.answer().contains("shutdown.longest_countdown_seconds"));
    let finished = world.answer();
    assert!(
        finished.starts_with("reload refused: ") && finished.contains("welcome"),
        "{finished}"
    );
}

#[sqlx::test]
async fn quitting_stops_without_answering_the_pending_reload(pool: PgPool) {
    let mut world = slow_world(&pool, "reload-quit").await;
    world.type_line("reload");

    assert_eq!(world.quit(), Vec::<String>::new());
}

/// A module that never ends keeps the reading busy for its whole budget.
async fn slow_world(pool: &PgPool, label: &str) -> World {
    let settings = MUNA
        .replace("modules = []", "modules = ['welcome']")
        .replace("timeout_ms = 500", "timeout_ms = 3000");
    let world = World::start(pool, label, &settings).await;
    world.generation.add_module("welcome", "while true do end");
    world
}

#[sqlx::test]
async fn the_module_limit_for_the_next_start_governs_a_restart_only_reload(pool: PgPool) {
    let startup = MUNA.replace("modules = 8", "modules = 1");
    let mut world = World::start(&pool, "reload-module-limit-restart", &startup).await;
    let profiles = world.generation.path("profiles");
    fs::copy(profiles.join("repack-1.02i.toml"), profiles.join("other.toml")).expect("a second profile");
    world.generation.add_module("festival", WELCOME);
    world.edit_config("game_profile = \"repack-1.02i\"", "game_profile = \"other\"");
    world.edit(
        "world.toml",
        "modules = []",
        "modules = [\n  'welcome',\n  'festival',\n]",
    );
    world.edit("world.toml", "modules = 1", "modules = 2");
    world.set_experience("5.0");

    assert_eq!(world.reload(), UNCHANGED);
    assert_eq!(world.answer(), "restart to apply: world.game_profile, generation");

    world.edit("world.toml", "modules = 2", "modules = 1");
    let expected = rejected_module_limit(&world.settings);
    assert_eq!(world.reload(), format!("reload refused: {expected}"));

    fs::write(&world.settings, startup).expect("restore the module settings");
    world.edit_config("game_profile = \"other\"", "game_profile = \"repack-1.02i\"");
    world.set_experience("5.0");
    let values = format!("{REPACK} applied_xp=5.0 applied_common_chance=0.42857142857142855 applied_zen=2500.0");
    assert_applied(&world.reload(), "reward rates applied", &values);
}

#[sqlx::test]
async fn a_lower_module_limit_on_disk_is_enforced_in_live_reload_and_at_startup(pool: PgPool) {
    let name = "reload-module-limit-on-disk";
    let startup = MUNA.replace("modules = 8", "modules = 2");
    let mut world = World::start(&pool, name, &startup).await;
    world.generation.add_module("festival", WELCOME);
    world.edit(
        "world.toml",
        "modules = []",
        "modules = [\n  'welcome',\n  'festival',\n]",
    );
    world.edit("world.toml", "modules = 2", "modules = 1");

    let expected = rejected_module_limit(&world.settings);
    assert_eq!(world.reload(), format!("reload refused: {expected}"));

    let mut invalid = spawn(name, Some(&url_of(&pool)), |address| {
        world.generation.apply(config_text(address)).replace(
            "[world]\n",
            &format!("[world]\ncontent_settings = '{}'\n", world.settings.display()),
        )
    });
    type_into(&mut invalid, "quit\n");
    assert!(!wait_for_exit(&mut invalid).success());
    assert_eq!(read_stderr(&mut invalid).trim_end(), expected);
}

fn rejected_module_limit(path: &std::path::Path) -> String {
    let settings = fs::read_to_string(path).expect("the settings");
    let line = settings.lines().position(|line| line.contains("'festival'")).unwrap() + 1;
    format!(
        "{}:{line}: muna.modules has more than muna.limits.modules (1)",
        path.display()
    )
}

#[sqlx::test]
async fn exceeding_the_running_module_limit_points_at_the_first_excess_declaration(pool: PgPool) {
    let startup = MUNA.replace("modules = 8", "modules = 1");
    let mut world = World::start(&pool, "reload-module-count", &startup).await;
    world.generation.add_module("festival", WELCOME);
    world.generation.add_module("market", WELCOME);
    let candidate = startup
        .replace("modules = []", "modules = [\n  'welcome',\n  'festival',\n]")
        .replace("modules = 1", "modules = 2");
    let line = candidate
        .lines()
        .position(|line| line.contains("'festival'"))
        .expect("excess module")
        + 1;
    fs::write(&world.settings, candidate).expect("add a second module and raise the limit on disk");
    world.set_experience("5.0");

    let expected = format!(
        "reload refused: {}:{line}: muna.modules has more than muna.limits.modules (1)",
        world.settings.display(),
    );
    assert_eq!(world.reload(), expected);

    world.edit("world.toml", "  'festival',\n]", "  'festival',\n  'market',\n]");
    assert_eq!(world.reload(), expected);

    world.edit(
        "world.toml",
        "modules = [\n  'welcome',\n  'festival',\n  'market',\n]",
        "modules = []",
    );
    world.edit("world.toml", "modules = 2", "modules = 1");
    let values = format!("{REPACK} applied_xp=5.0 applied_common_chance=0.42857142857142855 applied_zen=2500.0");
    assert_applied(&world.reload(), "reward rates applied", &values);
}

async fn create_dark_lord(running: &Running, account: &str) {
    let mut client = Client::connect(running.address, false).await;
    client.receive().await;
    client.login(account, PASSWORD, b"10209", true).await;
    client.expect_login_result(1).await;
    let mut body = [0; 12];
    body[0] = 1;
    body[1..1 + account.len()].copy_from_slice(account.as_bytes());
    body[11] = 4 << 4;
    client
        .send(protocol::Packet::short(0xf3, &body).expect("a creation request"))
        .await;
    let reply = client.receive().await;
    assert_eq!(&reply.as_bytes()[2..5], &[0xf3, 1, 1]);
}

#[sqlx::test]
async fn an_arrival_on_an_unknown_map_refuses_the_new_rates_too(pool: PgPool) {
    let mut world = World::amended(&pool, "reload-arrival", "", |config| config + TRAVEL).await;
    world.set_experience("5.0");
    world.edit_config(
        "lorencia={x=133,y=127}\n",
        "lorencia={x=133,y=127}\natlantis={x=1,y=1}\n",
    );

    let refused = world.reload();
    assert!(
        refused.starts_with("reload refused: /move: ") && refused.contains(r#"unknown map "atlantis""#),
        "{refused}"
    );
}

#[sqlx::test]
async fn a_reserved_alias_is_refused_even_if_movement_waits_for_a_restart(pool: PgPool) {
    let mut world = World::start(&pool, "reload-added-alias", "").await;
    world.set_experience("5.0");
    let path = world.running.scratch.join("mu-world.toml");
    let started = fs::read_to_string(&path).expect("read the configuration");

    for enabled in [false, true] {
        let section = format!(
            "[commands.move]\nmodule='absent.luau'\nmemory_bytes=1048576\nexecution_milliseconds=1000\n\
             aliases=['WH']\n[commands.move.travel]\nenabled={enabled}\n\n[client]"
        );
        fs::write(&path, started.replacen("[client]", &section, 1)).expect("add movement");
        let refused = world.reload();
        assert!(
            refused.starts_with("reload refused: /move: ") && refused.contains("reserved wh in world/move[1]"),
            "{refused}"
        );
    }
}

#[sqlx::test]
async fn removing_the_alias_list_checks_the_names_the_module_declares(pool: PgPool) {
    let mut world = World::amended(&pool, "reload-module-alias", "", |config| {
        let travel = TRAVEL.replace("[commands.move.travel]\n", "aliases=['fly']\n[commands.move.travel]\n");
        config + &travel
    })
    .await;
    world.generation.write(
        "scripts/move.luau",
        "MUna.on_command('move', {aliases = {'wh'}}, function(_, command) return command:allow() end)",
    );
    assert!(world.reload().starts_with("MUna rules applied "));

    world.set_experience("5.0");
    world.edit_config("aliases=['fly']\n", "");
    let refused = world.reload();
    assert!(
        refused.starts_with("reload refused: /move: ") && refused.contains("reserved wh"),
        "{refused}"
    );
}

#[sqlx::test]
async fn a_new_alias_list_only_asks_for_a_restart(pool: PgPool) {
    let mut world = World::amended(&pool, "reload-new-alias", "", |config| config + TRAVEL).await;
    world.edit_config("[commands.move.travel]\n", "aliases=['fly']\n[commands.move.travel]\n");

    assert_eq!(world.reload(), UNCHANGED);
    assert_eq!(world.answer(), "restart to apply: commands");
}

fn disabled_movement() -> String {
    TRAVEL.replace("enabled=true", "enabled=false") + "[commands.move.staff]\nenabled=false\n"
}

#[sqlx::test]
async fn adding_disabled_movement_keeps_the_whole_reload_for_restart(pool: PgPool) {
    let world = World::start(&pool, "reload-add-disabled-movement", "").await;
    let path = world.running.scratch.join("mu-world.toml");
    let before = fs::read_to_string(&path).expect("startup configuration");
    let after = before.clone() + &world.generation.apply(disabled_movement());

    expect_movement_restart(world, &path, &before, &after);
}

#[sqlx::test]
async fn removing_disabled_movement_keeps_the_whole_reload_for_restart(pool: PgPool) {
    let world = World::amended(&pool, "reload-remove-disabled-movement", "", |config| {
        config + &disabled_movement()
    })
    .await;
    let path = world.running.scratch.join("mu-world.toml");
    let before = fs::read_to_string(&path).expect("startup configuration");
    let after = before.replacen(&world.generation.apply(disabled_movement()), "", 1);
    assert_ne!(before, after, "remove the actual movement section");

    expect_movement_restart(world, &path, &before, &after);
}

fn expect_movement_restart(mut world: World, path: &std::path::Path, before: &str, after: &str) {
    world.set_experience("5.0");
    fs::write(path, after).expect("change whether movement was declared");
    for _ in 0..2 {
        assert_eq!(world.reload(), UNCHANGED);
        assert_eq!(world.answer(), "restart to apply: commands");
    }

    fs::write(path, before).expect("restore the startup movement declaration");
    let values = format!("{REPACK} applied_xp=5.0 applied_common_chance=0.42857142857142855 applied_zen=2500.0");
    assert_applied(&world.reload(), "reward rates applied", &values);

    let (remaining, log) = world.quit_and_read_log();
    assert!(remaining.is_empty(), "{remaining:?}");
    assert_eq!(log.matches(r#""restart_to_apply":"commands""#).count(), 2, "{log}");
}

const CLOSED: &str = "MUna.on_command('move', function(_, command) return command:deny('Closed.') end)";

async fn wait_for_place(pool: &PgPool, map: i16, zen: i64) {
    tokio::time::timeout(WAIT, async {
        loop {
            let saved: (i16, i64) = sqlx::query_as("SELECT map_number, zen FROM characters WHERE name='Knight'")
                .fetch_one(pool)
                .await
                .expect("the character");
            if saved == (map, zen) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the character was moved and charged");
}

async fn say(player: &mut Player, text: &str) {
    let body = format!("Knight\0\0\0\0{text}\0");
    player.client.send(Packet::short(0x00, body.as_bytes()).unwrap()).await;
}

#[sqlx::test]
async fn a_new_move_filter_rules_the_next_travel_of_the_same_session(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET level=50, zen=10000 WHERE name='Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let generation = Generation::copy("reload-move");
    generation.add_module(
        "move",
        include_str!("../../../../generations/season-1/scripts/move.luau"),
    );
    let script = generation.path("scripts/move.luau");
    let settings = format!(
        "[log]\ndirectory='logs'\n[commands.move]\nmodule='{}'\nmemory_bytes=1048576\nexecution_milliseconds=1000\n\
         [commands.move.travel]\nenabled=true\n[commands.move.travel.arrivals]\nnoria={{x=175,y=112}}\n\
         lorencia={{x=133,y=127}}\n",
        script.display()
    );
    let mut running = start(&pool, "reload-move", &settings, |config| generation.apply(config)).await;
    let answers = answers_of(&mut running);
    let mut player = Player::login(&running, "Player", false).await;
    player.select("Knight").await;
    say(&mut player, "/move noria").await;
    wait_for_place(&pool, 3, 8000).await;
    say(&mut player, "/move lorencia").await;
    wait_for_place(&pool, 0, 6000).await;

    fs::write(&script, CLOSED).expect("close the travel");
    type_into(&mut running, "reload\n");
    let answer = answers.recv_timeout(WAIT).expect("an answer");
    assert!(answer.starts_with("MUna rules applied "), "{answer}");
    say(&mut player, "/move noria").await;

    loop {
        let packet = player.client.receive().await;
        if packet.code() == 0x0d && packet.as_bytes().windows(7).any(|word| word == b"Closed.") {
            break;
        }
    }
    wait_for_place(&pool, 0, 6000).await;
}
