# mu-server

A MU Online server in Rust, for the 1.02i client.

**Stage 4 is in progress.** `mu-login` serves the world list. `mu-world` handles characters, movement, equipment, ground items, shops, vaults and trade. In Lorencia and Noria, monsters roam, pursue players, attack and respawn. Players can use basic attacks, consume potions and ammunition, die, return to safety and repair worn equipment.

Monster kills award XP and can drop Zen. Players can level up, distribute stat points and use the attack and support skills they know. The [catalog plan](docs/specs/planes/2026-12-24-catalogo-de-datos.md) covers the remaining scrolls and orbs in E9 and equipment drops in E10. The [stage 4 plan](docs/specs/planes/2026-12-22-etapa-4-combate.md) and [handoff](docs/specs/planes/2026-12-22-stage-4-handoff.md) track the remaining work. Stage 3 closeout and verification with two original Windows clients are still pending.

- [Documents](docs/specs/README.md) (in Spanish): design, decisions, plan and evidence.
- [AGENTS.md](AGENTS.md): rules and commands, for people and agents.

## Try it

You need [rustup](https://rustup.rs); `rust-toolchain.toml` picks the Rust version.

`cargo build` compiles SQL queries using the committed `.sqlx/` metadata, even when `DATABASE_URL` is set. PostgreSQL 18 or newer is required when the database tests run and when the servers use the database. To run the full test suite locally, set `POSTGRES_PASSWORD` in `.env` and URL-encode that password in `DATABASE_URL`.

```sh
docker compose up -d --wait postgres
export DATABASE_URL='postgres://postgres:<password>@127.0.0.1:5432/mu'  # replace <password>
cargo test
```

With [`just`](https://github.com/casey/just) 1.52 or newer, run `just` to list the recipes. `just build`, `just format-check` and `just lint` work without database credentials. `just check` checks formatting and lints, then runs tests with and without obfuscation. See [AGENTS.md](AGENTS.md#commands) for the other checks to run before pushing.

For local PostgreSQL, set `POSTGRES_PASSWORD` in `.env` and leave `DATABASE_URL` unset. Both `just check` and `just up` start PostgreSQL through Docker Compose and build the connection URL for you. If you already have a running development database, export `DATABASE_URL` to use it and skip Compose.

Before running the servers, prepare the configuration files for [mu-login](#run-mu-login) and [mu-world](#run-mu-world). With Bash 5.1 or newer on your `PATH`, `just up` runs both servers without consoles until Ctrl+C. PostgreSQL stays running. The recipe sets `MU_LOGIN_WAIT_FOR_WORLD` only for the login process, pointing at the local world file. The recipe also gives both processes a private temporary path in `MU_JOINT_RUN_FILE`. After binding its port, the world writes the run ID assigned by PostgreSQL. The login server keeps any other run of that local world closed, including after a crash. The greeting is immediate. List requests wait for that world number to open or for one shared startup deadline (`worlds.startup_wait_seconds`, default 5, zero disables waiting). After the deadline the login server serves the available list even if the local world is still closed. Use `just login` or `just world` to run one server with its console.

## Refresh SQLx query metadata

After changing a SQLx query or the schema, point `DATABASE_URL` to your development database. From the repository root, use SQLx CLI 0.9.1 to apply migrations and regenerate `.sqlx/`. Commit any metadata changes with the query or migration.

```sh
sqlx migrate run --source crates/storage/migrations
cargo sqlx prepare --workspace -- --all-targets
```

To verify the committed metadata against the migrated database, run `cargo sqlx prepare --check --workspace -- --all-targets`. SQLx CLI runs this check online. Use it after switching databases or changing the live schema, since Cargo can reuse a previous build in those cases.

For an individual build, `SQLX_OFFLINE=false cargo build` checks queries online when compiling them. Cargo rebuilds `storage` when this setting, the migrations or the cached queries change.

## Test movement and generation data

```sh
cargo test --locked -p game -p content --all-targets
```

`game` runs movement, visibility and combat in memory. The caller passes elapsed time and a source of random rolls to `World::advance`. Each map has its own terrain, players and view grid. The tests run without a database or client.

For file-based tests and imports, use `content::load_for_world` to load [season-1](generations/season-1/) with a named game profile. Worlds can share terrain and choose separate [settings files](config/content.example.toml). The result is a `ServerContent`. Its `generation` field holds a fresh generation with the resolved rates and loot rules in `generation.game_rules()`. Its `muna` field holds the optional MUna settings. The two optional paths select world settings and a VIP profile, respectively. Any supplied path must exist. At startup, `mu-world` uses `content::load_for_database` and loads the [published monster catalog](#edit-monsters-and-spawn-areas) from PostgreSQL.

```rust
let server = content::load_for_world(folder, "repack-1.02i", Some(settings), None)?;
let generation = server.generation;
let world = game::World::with_visibility(generation.maps, generation.visibility_update);
```

| Setting | Scope | Meaning |
|---|---|---|
| `walk_receive_milliseconds` | Generation, server | Minimum time between admitted walk requests. Season 1 uses 100 ms. Earlier requests are ignored and do not restart the interval |
| `step_milliseconds` | Generation, server | Time per cell on all maps. Zero applies the whole walk immediately |
| `max_step_milliseconds` | Generation | Upper bound for the generation's step time and server overrides. Season 1 uses 5000 ms |
| `longest_path_steps` | Generation | Maximum steps in one walk request. Season 1 uses 14 |
| `visibility_update` | Generation, server | `simultaneous` (default) checks visibility after all steps due at the same time. `sequential` checks after each step |
| `needs_a_character_of_level` | Class | Minimum level on the account. Set to 0 in the generation or server settings to allow creation without an existing character |
| `health`, `mana` | Class | Starting values. The Dark Lord defaults to 110 health and 60 mana |
| `health_per_level`, `mana_per_level` | Generation, per class | Required finite, nonnegative increases in maximum health and mana per level |
| `health_per_vitality`, `mana_per_energy` | Generation, per class | Required finite, nonnegative increases per extra point of vitality and energy |
| `bp_weights` | Generation, per class | Five required nonnegative integer percentages applied to strength, agility, vitality, energy and command, in that order |
| `[class.combat]` | Generation, per class | Combat coefficients: damage and agility divisors, dual-weapon share and armor set slots. A class without it cannot calculate combat attributes. The minimum damage divisor cannot be below the maximum one, `dual_wield_percent` is from 1 to 100, and `set_first_slot` is 2 or 3. Maximum health, mana and AG stop at 65,535, the largest value their packets carry |
| `resistance` | Generation, per item | Ice, poison, lightning and fire resistance per upgrade level of rings and pendants. Defaults to zero |
| `start_map`, `start_cell` | Class | Set both together. The cell must be walkable on that map |
| `[combat]` | Generation, profile, server | Three percentages from 0 to 100, required after merging |
| `[attack_speed]` | Generation, profile, server | Required at world startup. In `observe`, excess swings land and are counted. In `limit`, swings without credit are dropped. `credits` stores 1 or 2 swings. The interval is `base_interval_milliseconds` minus `milliseconds_per_speed` per point of speed, down to `minimum_interval_milliseconds`. |
| `[attack_reach]` | Generation, profile, server | How far a basic attack reaches, a straight line in tenths of a cell: `hand_tenths`, `spear_tenths` and `bow_tenths` (bows and crossbows). Each value can be overridden alone and a partial table is rejected. `mu-world` does not start without this table and `[attack_speed]` |
| `[recovery]` | Generation, profile, server | Recovery timers, mana and AG gains, rest and potion effects. Each potion key must exist in the item catalog. When recovery is configured, one layer must supply `refuse_full`. The bundled profile sets it to `false`. Set it to `true` in [the world's content settings](config/content.example.toml) to keep life or mana potions when their resource is full |
| `[death]` | Generation, profile, server | Respawn delay and areas, XP loss, Zen tiers and item loss by reputation. The bundled profile protects vaults by default |
| `[progression]` | Generation, profile, server | Leveling limits (`maximum_level`, `maximum_stat_value`) and, per class under `[progression.stat_points.<class>]`, the points earned by the level reached (`by_level`). Each limit and each class can be overridden alone. A generation may omit it all; declaring any of it requires both limits. A rate of zero turns experience off, and a VIP bonus is added to the rate. Monster kills pay experience and raise levels through the generation's experience rule |
| `[wear]` and `[repair]` | Generation | Equipment wear, repair prices and NPC classes that can repair equipment. See [wear.toml](generations/season-1/content/wear.toml) |

Two players walking in parallel just outside each other's view keep their distance. With `simultaneous` they stay out of view. With `sequential` they can briefly see each other if the trailing player moves first. Both modes process different step times separately.

To test the game loop with TCP clients, run `cargo test --locked -p mu-world --test world_thread`. These tests send arrivals and walks directly to the simulation and check what each client receives. The appearance packet still needs verification with two original clients. See [differences](docs/differences.md).

To convert a terrain file you supply, run the importer with an input path and a new output path. The importer writes a temporary file and creates a hard link to the completed terrain. Choose a directory on a filesystem that supports hard links. An interrupted import can leave a `.part` file. You can retry the import without overwriting an existing terrain. The output contains 256 rows of 256 hexadecimal digits. Keep the original file outside the repository.

```sh
cargo run --locked -p content --example import_terrain -- /path/to/Terrain1.att /path/to/lorencia.cells
```

## Edit monsters and spawn areas

The [visual editor](tools/spot-editor/README.md) works with the Season 1 catalog in PostgreSQL. Migration 0010 creates revision 1 from the repack conversion. Use `just spot-editor` after migrating the database. For a local copy without a database, run `python3 -B tools/spot-editor/build.py` and open `target/mu-spot-editor.html`.

Each world reads the latest published revision of its generation at startup. Existing worlds keep their loaded revision. A missing Season 1 publication or an invalid revision stops startup. Other generations without a publication start without monsters. Monsters appear at startup, and idle ones wander while a connected player has them on screen. The world reports any omitted birth with its zone, species, map, row and ordinal. Respawning comes later in stage 4.

**Upgrading a customized installation?** The migration seeds the bundled data. The world ignores local `monsters.toml` and `spawns.toml`. Save your customizations first, import your areas and check species settings in the editor before publishing. Other generation files still supply terrain, NPCs and game settings.

Before upgrading, check the species keys used by `summons` in [skills.toml](generations/season-1/content/skills.toml). Season 1 needs `goblin` and `stone_golem` from the original population. Migration 0012 adds `dark_knight`, `elite_yeti`, `assassin`, `bali` and `soldier` only where both the key and the species number are free. It preserves custom species and spawn areas.

If the published population calls species 21 `my_assassin`, set `summons = "my_assassin"` under `[skills.summon_assassin]` before starting the world. Alternatively, publish the expected key in the editor and update any areas that use the previous key. An unresolved reference stops startup and identifies the revision, skill and missing key. The editor also checks these references before publishing.

To reproduce the original conversion, supply both inputs outside the repository and an empty output directory on a filesystem that supports hard links.

```sh
cargo run --locked -p content --example import_monsters -- /path/to/Monster.txt /path/to/MonsterSetBase.txt /path/to/output
```

The importer preserves the order of ordinary section 1 spawns for Lorencia and Noria. The [converted files](generations/season-1/content/) remain fixtures for the offline editor and the seed comparison. Running the importer leaves the database unchanged.

## Run `mu-login`

```sh
cp config/mu-login.example.toml config/mu-login.toml   # set `listen`
cargo run -p mu-login -- --config config/mu-login.toml
```

It answers the original ConnectServer: the greeting, the world list and the address of the chosen world. Type commands in the console:

| Command | What it does |
|---|---|
| `worlds` | the worlds the database lists and their state |
| `panel` | live list requests and selections in an interactive terminal (default `panel` feature) |
| `status` | connections, how many were closed for each reason, and log lines lost |
| `reload` | checks the file again and says which changes need a restart; if it is wrong, the error names the line |
| `account create <account>` | creates an account; the password and the personal code are asked on the next lines, hidden, and never reach the history, the log or the screen |
| `account password <account>` | asks for a new password |
| `account ban <account> [days]` | bans for that many days, or until it is lifted |
| `account unban <account>` | lifts the ban |
| `account show <account>` | when it was created and whether it is banned |
| `character restore <name>` | restores a deleted character to the first free slot on its account |
| `help` | the list of commands |
| `quit` | stops the server (Ctrl+C and SIGTERM do the same) |

Run `just login` and type `panel` to follow list requests and selections while the panel is open, even at the normal log level. Set `worlds.panel_request_rows` to keep 1 to 255 events (default 8). A request waiting for the local world appears as `pending` before its reply. A row such as `F4 02  #7/2 0=128` means the second list on connection 7 showed world 0 closed. `F4 03` shows a selected world and whether an address was available. `Skipped` counts events missed between updates. An ellipsis marks a shortened row and `(+N)` counts rows that do not fit. Traffic rows contain no packet bytes or client or world addresses. Recent logs can include the server's own listening address. Press Esc, q or Ctrl+C to return to the prompt. Another Ctrl+C stops the login server. With obfuscation disabled, build with `--no-default-features --features panel` to include the panel.

Opening or closing admissions, crossing the capacity limit, renewing an expired heartbeat, announcing a world or retiring it wakes `mu-login` through `LISTEN` and `NOTIFY`. The listener uses one extra database connection outside the query pool. The notification carries no player data. It runs after commit so a missing notice cannot roll back a renewal. The login server reads the rows on subscription and reconnection, and still polls every `worlds.refresh_seconds` for missed events and ordinary changes in population. Clients receive the cached list on request.

Set `level = "debug"` under `[log]` to follow repeated world list requests. Each `world list requested` event includes a process-local connection ID, the request number, the age of the database read in milliseconds when known, and each visible world as `code=load`. The selection log uses the same ID. A repeat request does not identify a particular button.

Account and character commands need PostgreSQL. `[database]` names the variable that holds its address (`DATABASE_URL` by default; the address itself never goes in the file). `mu-login` starts without waiting for the database, creates its tables the first time it answers, and says "the database does not answer" while it does not.

```sh
docker compose up -d postgres
export DATABASE_URL='postgres://postgres:<password>@127.0.0.1:5432/mu'  # replace <password>
```

An account name has 1 to 10 letters or digits. A password has 1 to 10 ASCII characters, without spaces or accents (the client sends bytes in its Windows code page, not UTF-8, and the original compares them as they are, so case matters). The 7-digit personal code is used to delete a character or set or remove a vault PIN. Players can view a locked vault and deposit items or Zen without a code. To withdraw from a PIN-protected vault, unlock it with its PIN.

Each `mu-world` announces itself in the `worlds` table and renews its row every few seconds. `mu-login` reads the table every `refresh_seconds`. A heartbeat expires even between reads. Time spent waiting for a query counts toward its age. If the database does not answer, the last list ages until every world shows as closed. With no worlds, the client receives an empty list. A row it cannot read (a `last_seen_at` of infinity, which only SQL written by hand leaves) is left out of the list and named in the log.

An open world shows the percentage of places taken. A full world normally shows 100 and gives out no address. To let players reclaim a reserved place from the world list, set `allow_full_world_selection = true` under `[worlds]` in `mu-login.toml` and restart `mu-login`. With this option, `mu-login` lists each full world that still accepts players at load 99. Anyone can obtain its address and attempt to log in, subject to the world's connection limits. Even when nobody is reconnecting, these attempts can incur an Argon2 password check before `mu-world` refuses a new player for lack of space. The `worlds` command still reports `full`. Worlds that stop accepting players or fail to renew within `seen_within_seconds` stay closed and give out no address.

In `[characters]`, set `per_account` to the character limit in the `mu-world` generation (5 by default). `mu-login` purges deleted characters and releases their names at startup and every `purge_interval_seconds` (24 hours by default). It purges entries older than `retention_days` (30 days by default).

A new `listen`, `obfuscation`, `launcher_version`, `[limits]`, `[log]`, `[console]`, `[database]`, `[worlds]` or `[characters]` needs a restart; `reload` says so. Without standard input (as a service) it keeps running.

The log goes to standard error, and with `directory` in `[log]` also to one JSON file a day, ready for Grafana or CloudWatch agents. `level = "debug"` adds each connection, with the client's network but not its address. Details in [registro.md](docs/specs/registro.md).

To try it without a client, ask for the list with `printf '\xc1\x04\xf4\x02' | nc 127.0.0.1 44405 | xxd`.

`cargo build -p mu-login --no-default-features` builds it without the obfuscation layer; then `obfuscation` must be `false` in the configuration.

## Run `mu-world`

```sh
cp config/mu-world.example.toml config/mu-world.toml
# Set world.host to the address players can reach and client.listen to the local bind address.
# Export DATABASE_URL as above.
cargo run -p mu-world -- --config config/mu-world.toml
```

Every world configuration must explicitly set `pvp` in `[world]`. Add `pvp = false` to existing files to keep player combat disabled. Set it to `true` to allow it. The bundled profile requires level 6 on both sides. The effective rules must supply both `[versus]` keys through the generation, profile or world settings. Set `automatic_area_targets = "monsters_and_players"` in that table to let server-selected areas include eligible players. The bundled value is `"monsters_only"`.

The bundled PvP profile grants self-defense for eligible direct damage. In `[versus.self_defense]`, the bundled values are `duration_milliseconds = 30000`, `sweep_milliseconds = 1000`, and `capacity = 5`. The sweep removes a mark only after its deadline. Changes to these settings take effect when the world starts.

**Every world must select a gameplay profile under `[world]`.** For the bundled `season-1` generation, add `game_profile = "repack-1.02i"` to existing configurations. Other generations supply their own names in `profiles/`. Use [content settings](config/content.example.toml) to override individual rules for one world.

The [bundled profile](generations/season-1/profiles/repack-1.02i.toml) uses `observe` for attack timing and allows two swing credits. The earliest return after a monster kills a player is five seconds. A pending Zen charge delays the return. The default loss applies to carried Zen. Set `main_vault_zen` per rank to charge the main vault, or configure [a MUna rule](docs/specs/perdida-de-zen.md) under `[death_zen_module]` to choose amounts for the backpack and any available vaults. If evaluation fails, the world logs the error and uses the configured TOML amounts.

**Upgrading a shared generation.** An older binary rejects the new tables and keys on restart even if its own world configuration is unchanged. Back up the generation, world configurations and settings. Stop all worlds that share the directory, upgrade all their binaries, install the matching generation and configuration files, then restart them. For a gradual rollout, keep separate generation directories and settings for each version and switch one world at a time. To roll back, restore the previous binary together with its generation, world configuration and settings before restarting.

If an online build fails with `relation "account_sessions" does not exist`, SQLx cannot see the table created by migration `0003`. Unset `SQLX_OFFLINE` to restore the default build using the committed `.sqlx/` metadata. To keep checking queries online, confirm that `DATABASE_URL` points to your development database and run these commands from the repository root with the SQLx CLI.

```sh
sqlx migrate info --source crates/storage/migrations
sqlx migrate run --source crates/storage/migrations
```

The running server requires PostgreSQL. A new, empty database is installed without asking. If an existing database has pending migrations, the world lists them and asks `Apply 2 pending migrations to "mu"? (y/n)`; only `y` applies them, and anything else stops the program with the database untouched. Without a terminal (a service, CI) it does not start and says which migrations are pending. Set `schema_updates = "apply"` in `[database]` to update without asking. At startup the world then announces itself as closed, clears sessions from its previous run and verifies it still owns the world number. Then it opens the game port and updates the listing. It reports changes to the player count and renews its row every `registry.renew_seconds`. A TCP greeting alone counts as zero players.

Run one process per world number. If another process renewed the same number within `registry.takeover_seconds`, the new one waits. A process that loses ownership stops. Keep `takeover_seconds` equal to `mu-login`'s `seen_within_seconds`. A refused announcement stops startup. A failed renewal appears in `status` while the world retries.

### When PostgreSQL stops answering

Each world pauses new logins after `registry.close_after_seconds` without a confirmed renewal. The example uses 30 seconds. Set it above `registry.renew_seconds`. If an older file omits it, the default is 30 seconds. For older files with renewals 30 seconds apart or slower, the fallback is that world's `registry.takeover_seconds` to avoid closing between renewals.

The timer runs even while PostgreSQL is still processing a renewal. Authentication can already fail before the deadline if it needs the database. During the pause, a client can connect and receives the database notice and login result 7 on a login attempt. Players in the world can keep walking. Once PostgreSQL confirms that this process still owns the closed world, the server checks each session and saves pending positions. It resumes logins only after these checks succeed and renewals remain current. A shutdown keeps admissions closed.

The login server's list still uses `seen_within_seconds`. Another world's right to take a session still depends on `presence.world_stale_seconds` (120 seconds in the example).

### Recovery after a crash

A separate thread checks completed turns. If the simulation stops making progress for `supervision.watchdog_seconds` (60 by default), the server reports the last message type. A stalled or panicked simulation and a panic in a tracked database task stop the process with a failure code. The server gives pending work up to `supervision.crash_drain_seconds` (15 by default) to finish. It never saves a snapshot of a failed simulation. A panic in a connection only affects that client.

An abrupt process kill skips cleanup. On restart the new owner waits for the previous announcement to expire, clears stale sessions and opens the world. Docker Compose restarts the world automatically. Use `docker compose stop mu-world` to keep it stopped.

### Configure a world

- Set `world.generation` to a generation directory. Under `[world]`, select the required gameplay profile with `game_profile`. Its name selects `profiles/<name>.toml` in that generation. Omit the `.toml` extension. Start with an ASCII letter or digit. Subsequent characters may also be `.`, `_` or `-`. The bundled season 1 example uses `game_profile = "repack-1.02i"`. To override settings on one server, copy [content.example.toml](config/content.example.toml) and set `world.content_settings` to the copy. Both paths resolve relative to the world configuration file. A missing override file stops startup.
- To prepare starting kits with [MUna modules](docs/specs/muna.md#cómo-se-configura), append [muna.example.toml](config/muna.example.toml) to the world's content settings. List the names of the generation's `scripts/<name>.luau` files in `muna.modules`. Start with `modules = []` to keep the TOML kits and enable modules later with `reload`. Adding or removing the entire `[muna]` section requires a restart.
- A world can change the attribute points of each level with an optional MUna rule under `[stat_points_module]` in its world file ([keys, limits and example](docs/specs/muna.md#puntos-por-nivel), in Spanish). Without it, `[progression]` applies. The world builds a table for every class and level at startup and on `reload`. A failure prevents startup or rejects the entire reload. If the world started with the module, you can edit its script or remove it with `reload`. Removing it restores the startup table. Adding the section for the first time requires a restart. No script is bundled.
- To get editor completion for kit modules, run `cargo run -q -p mu-world -- --config <world config> --muna-types > muna.d.luau` and load `muna.d.luau` as a definitions file of your Luau language server. It lists the class and item names of the configured generation, without opening the database or running any module. Regenerate it after changing the catalog.
- Every world needs the generation's `scripts/monster_experience.luau`, even without `[muna]`. Keep the `/move`, vault fee and kit modules in the same `scripts/` directory. On Linux, `mu-world` needs `/proc/self/fd` to resolve each open module, including the XP rule.
- Use `custom-1.02.09` for the reference repack. `mu-world` also accepts `webzen-1.02i` as a startup alias. Upgrade every `mu-world` instance that reads a shared manifest before switching it to the canonical ID. Restore `webzen-1.02i` in that manifest before rolling back to a binary that requires it.
- Define the VIP catalog in the generation manifest, in the VIP profile selected by `world.vip_profile`, or in the world content settings. An optional `world.required_vip` restricts access to the named package. See the [VIP configuration and operation guide](docs/specs/entrada-y-vip.md#configurar-y-operar-el-catálogo).
- The `custom-1.02.09` profile supports five characters per account and ten bytes per name. Anchor the entire name, for example `^[A-Za-z0-9]{3,10}$`. Startup checks every alternative and repetition against the byte limit and rejects unbounded matches or characters the server cannot encode. The same name can take more bytes in UTF-8 than in Windows-1252.
- Set `client.text_encoding` to `windows-1252`, `ascii` or `utf-8`. Startup checks the version, serial and longest shutdown notice. If you build with `cargo build -p mu-world --no-default-features`, set `client.obfuscation = false`.
- In the example, a turn runs every 50 ms. Each player can use 20 movement requests per turn. Further requests wait in order. Exceeding `limits.pending_messages_per_player` (50) closes that player's connection. The generation controls the time per step independently.
- Keep `supervision.watchdog_seconds` longer than the interval set by `limits.turn_milliseconds`. Otherwise startup logs a warning and the watchdog can stop a healthy world before the next turn.

#### Configure parties

The [Season 1 profile](generations/season-1/profiles/repack-1.02i.toml) enables parties with these settings.

```toml
[party]
max_members = 5
max_level_difference = 130
invitation_seconds = 5
life_interval_milliseconds = 1000
experience_range = 10
```

The world looks up each value in its content settings, then the gameplay profile, then the generation manifest. Supply all five keys across those files to enable parties. Omit all five to disable them. If you use a custom profile with the first three keys, add `life_interval_milliseconds` and `experience_range` before upgrading. A missing key stops startup and the error names it. Restart the world after changing these settings.

Choose 2 to 5 members including the leader. A newcomer must be within the level limit of every member, both when invited and when accepting. Set the timeout to a positive number of seconds. Disconnecting cancels an invitation. A member stays in the party during the reconnection grace period. Returning to character selection ends membership immediately. A party ends when the leader leaves or only one member would remain.

When someone leaves or is expelled, everyone below them moves up one row. The list, life updates and commands to leave or expel a member all use the new row numbers, starting at zero. Members who reconnect see their current row even if it changed while they were away. New members join at the end.

Set `life_interval_milliseconds` to a positive interval. Each connected member gets one update for the whole party per interval. The client shows life in tenths of the current maximum. A member waiting to reconnect still occupies a place in the list.

When a monster dies, the world checks the party of the player who finished it, or the owner of the summon that did. Members share experience if they are connected, on the monster's map and strictly closer than `experience_range` cells (1 to 255). With the range shown above, a fallen member nine cells away counts. A member ten cells away does not. Moving, leaving the party or briefly disconnecting after the kill cannot change the shares.

The [Season 1 rule](generations/season-1/scripts/monster_experience.luau) divides experience by level and rewards a party with a Dark Wizard, Dark Knight and Fairy Elf. Zen uses the total before sharing and its own rate. When a drop gives the party priority, the owner and their current party members can pick it up during the priority period. The world checks membership when the pickup is reserved.

#### Upgrade a customized generation for combat

Check each class for `[class.combat]` and supply `[attack_speed]` and `[attack_reach]` in the generation or gameplay profile. Use the [Season 1 profile](generations/season-1/profiles/repack-1.02i.toml) as a reference for recovery and death rules. Adapt potion keys and respawn maps to your catalog.

The Season 1 profile sets three limits for skills that accept target lists. Each world can override individual limits. Supply all three positive values across the configuration layers or omit all three to disable lists. A repeated monster uses one entry for each hit attempt. Live sessions process area announcements and apply these limits to client-supplied target lists.

```toml
[skills.area]
window_milliseconds = 8000
lists_per_cast = 5
targets_per_list = 5
```

The world also requires all monster rules, even in a generation with no monsters. The bundled [game profile](generations/season-1/profiles/repack-1.02i.toml) uses these values.

```toml
[monsters]
decision_milliseconds = 500
path_step_milliseconds = 300
path_nodes = 14
path_retreats = 9
rest_milliseconds = 500
stuck_milliseconds = 1000
destination_attempts = 10
diagonal_percent = 130
state_pulse_milliseconds = 1000
respawn_grace_milliseconds = 1000
contribution_lapse_milliseconds = 20000
contribution_slots = 40
contribution_reach_cells = 20
chase_milliseconds = 400
blocked_milliseconds = 400
flee_milliseconds = 800
reaction_milliseconds = 100
reflect_delay_milliseconds = 10
summon_leash_cells = 14
summon_roam_cells = 15
summon_step_milliseconds = 200
summon_follow_milliseconds = 1000
```

A game profile and the world's content settings may override any of these keys. The bundled generation and profile already include them. The values are read at startup, so restart the world after changing them.

### Operate a world

| Command | Result |
|---|---|
| `status` | Show the registration, player count and any countdown. |
| `panel` | Open the live world dashboard in an interactive terminal. |
| `players` | List the active characters in alphabetical order. |
| `reload` | Read the configuration and MUna modules again. Apply reward rates and rules together at the start of a turn. |
| `vip status Nora` | Show active and scheduled packages for the account in this world and the bonuses resolved from its catalog. |
| `vip grant Nora gold 30` | Grant or renew `gold` for 30 days in this world. |
| `shutdown 30` | Close the listening socket immediately, mark the world closed and notify connected clients of the time left. |
| `shutdown` or `quit` | Shut down immediately. Ctrl+C at the prompt and SIGTERM do the same. |
| `help` | List commands and arguments. |

Use `reload` in the world console after editing the XP, common drop or Zen multipliers, the monster XP formula, kit modules, `/move` filter, vault fee rule or level point rule. A kill keeps the rates and points table it had when confirmed, even if XP arrives later. A rejected reload leaves all active settings in place.

Check the `restart to apply` line. Profiles, generation paths, movement modes and fee modes must stay the same for a live update. Changing one of them, adding or removing `[muna]` or adding the first points module holds the entire update until restart. Other changes such as editing shop data or permissions can wait for a restart while the new rates take effect. [Full restart rules](docs/specs/planes/2026-12-22-etapa-4-combate.md#15b-publicar-las-tasas-y-las-reglas-en-caliente) are in Spanish.

Before starting a shutdown from the interactive prompt, `mu-world` checks PostgreSQL access. If the check fails or registration reports a database error, the console warns that unsaved progress may be lost. Type `confirm` as the next line to proceed. Anything else cancels the request. The countdown starts only after confirmation. A later database outage cannot pause an accepted countdown. Piped commands and external signals never wait for confirmation.

A new countdown replaces the previous one. Values above `shutdown.longest_countdown_seconds` leave it unchanged. Set `shutdown.notice` with exactly one `{seconds}` placeholder. The example sends a notice at the start and once a second for the final ten seconds. Set `shutdown.notice_last_seconds = 0` to send only the first one.

After the countdown the world closes connections, stops the simulation, clears its sessions and retires its listing. The example allows 60 seconds for cleanup. A stalled writer gets at most `limits.write_seconds`, leaving time for the database. A failed cleanup is reported on exit.

## Interactive console

Both programs list their commands and arguments with `help`. In a terminal, press **Tab** on an empty line to browse, or type part of a command, action or description. In `mu-login`, try `account ` to see all five actions or `ban` to find `account ban <account> [days]`. In `mu-world`, type `s` to choose between `status` and `shutdown`.

| Key | Action |
|---|---|
| ↑ / ↓ | Select a match. With the menu closed, browse history. |
| Tab | Complete the selected command. Supply your own arguments. |
| → | Finish a matching prefix at the end of the line. The footer shows the match when space allows. |
| Esc | Close the menu and keep the line. |
| Enter | Complete a command prefix, an action or its prefix, a one-letter correction to the command family, or a choice selected with ↑ / ↓. Otherwise submit the line as typed. A missing required argument keeps the line open. |

Matches found only in a description or by letters in order require Tab or an explicit selection. For example, typing `stop` and pressing Enter reports an unknown command. In `mu-login`, `lift` highlights `account unban` first.

Examples are for reference only. Check optional arguments before pressing Enter. A bare `shutdown` stops the world immediately and `account ban Nora` keeps the ban until you lift it. Enter passwords and personal codes only at their private prompts.

In `[console]`, set `theme` to `"jade"` (default), `"violet"`, `"amber"` or `"mono"`. `NO_COLOR` disables colors. Set `history_file` to keep history between runs. Restart after changing these settings. Pipes and `interactive = false` use plain lines and require the full command. See [console details](docs/specs/registro.md#la-consola).

In `mu-world`, type `panel` to see the world and its database registration, player count and limit, open connections, connection closures by reason, and the last simulation turn's duration. Recent console logs appear below the status. The panel uses the console theme and is available when the interactive editor is active.

Press **q**, **Esc** or **Ctrl+C** to return to the command prompt. Press **Ctrl+C** again at the prompt to shut down the world. SIGTERM shuts it down even while the panel is open. When the panel closes, the terminal shows up to `console.waiting_lines` recent messages received while it was open.

## Run it with Docker

```sh
cp config/mu-login.example.toml config/mu-login.toml
cp config/mu-world.example.toml config/mu-world.toml   # set world.host before starting
echo 'POSTGRES_PASSWORD=choose-one' > .env              # compose also starts PostgreSQL
docker compose up -d --build
docker compose logs mu-login mu-world
```

Use `docker compose attach mu-world` or `docker compose attach mu-login` to open the console. After an upgrade that adds migrations, each service waits for a `y` there (see `docker compose logs`); set `schema_updates = "apply"` in its `[database]` to skip the question. Press Ctrl+P then Ctrl+Q to detach. Both services restart on exit. Use `docker compose stop mu-world` to keep the world stopped. Compose allows 90 seconds for it to shut down.

The ports in `client.listen` must match the published container ports. The world reads `config/` and `generations/` through read-only mounts. Both containers run as UID 65532. On a host with restrictive file permissions, grant that user read access to the files and search access to their directories. To keep log files, mount a writable volume at the configured log directory.

### Game login

The client sends its encrypted login to `mu-world`. Use the same PostgreSQL database as `mu-login` and create the account with the operator console. The client version and serial must match `[client]` in the world configuration.

The `[login]` section in [mu-world.example.toml](config/mu-world.example.toml) sets the absolute login deadline, attempts per connection, failure limits per account and address, and the number of concurrent Argon2 checks. The failure counters belong to one running world. Keepalives renew the idle timer after authentication. They never extend the login deadline. A database outage produces the configured notice and allows a retry.

The `[presence]` settings control the two probes sent to the current connection when another login succeeds with the same credentials. If the connection replies, it keeps the account. Each world must observe another world's missing renewals for the full `world_stale_seconds` before it can replace that world's session. A database outage restarts this observation period. The `status` command includes disconnect and replacement counts.

### Leaving a world

A player can return to character selection on the same connection, return to the world list or exit the game. The first request starts the timer. Walking and duplicate requests leave the deadline unchanged. Set `presence.leave_seconds` to change the five-second default and `presence.leave_notice` to change the text displayed each second.

The world stores the selected character's 15 client option bytes when the client sends them. It sends saved options after the inventory on entry and keeps them with the character during the reconnection grace period. Inventory persistence is still pending.

### Saving a character's position

Set `save_interval_seconds` under `[presence]` in each world's TOML file. Existing configurations default to 60 seconds. Each character gets a random first deadline between half and one and a half intervals after entry. With the default, that means 30–90 seconds, then every 60 seconds. For example, a first deadline at 42 seconds gives the next two at 102 and 162 seconds. Reconnecting during the grace period keeps that schedule.

A periodic save writes a changed map, cell or facing direction. Walking can continue during the write. On exit the world stops the character on the last reached cell and waits for PostgreSQL to commit the position and the session change together before acknowledging the request. Switching characters, letting a reservation expire and shutting down also save the final position.

If the world cannot confirm an exit, it closes the connection without sending the `F1 02` reply. A database error also triggers the configured notice. The world retries pending writes and checks the session and character revision before continuing. The retry delay starts at `registry.renew_seconds` and doubles after each failure. The `presence.save_interval_seconds` setting caps every delay, including the first. It defaults to 60 seconds.

If another writer changes the stored revision, the next save or recovery check disconnects the affected player and logs the character name before discarding the local copy. Logging in again loads the stored position. A session taken over by another world keeps its new token.

Multiple missed deadlines trigger a single fresh snapshot. Pending movement stays in memory until saved and can be lost if the process dies or another world takes the session. A forced stop restores the last confirmed position. The first interval can be up to 90 seconds with the example configuration, plus the time PostgreSQL takes to confirm the write. If the shutdown deadline expires, the process reports the reason for stopping and the characters still in the world, then exits with an error.
