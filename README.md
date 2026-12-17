# mu-server

A MU Online server in Rust, for the 1.02i client.

**Status:** design approved, stage 1 (the world list) in progress. `mu-login` already serves the list; what is left is trying it with the original client. `mu-world` only registers itself so far: it has no game yet.

- [Documents](docs/specs/README.md) (in Spanish): design, decisions, plan and evidence.
- [AGENTS.md](AGENTS.md): rules and commands, for people and agents.

## Try it

You need [rustup](https://rustup.rs); `rust-toolchain.toml` picks the Rust version.

`cargo build` compiles SQL queries using the committed `.sqlx/` metadata, even when `DATABASE_URL` is set. PostgreSQL is needed when the database tests run and when the servers use the database. To run the full test suite locally, set `POSTGRES_PASSWORD` in `.env` and use the same password in `DATABASE_URL`.

```sh
docker compose up -d --wait postgres
export DATABASE_URL='postgres://postgres:<password>@127.0.0.1:5432/mu'  # replace <password>
cargo test
```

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

`game` runs movement and visibility in memory. The caller supplies elapsed time through `World::advance`. Each map has its own terrain, players and view grid. The tests run without a database or client.

`content::load` reads [season-1](generations/season-1/) from a directory. The generation defines its protocol, maps, character rules and starting values. To share terrain files across servers, pass the same generation directory and a separate TOML path to `content::load_for_server`. See [the server example](config/content.example.toml). Each call applies the supplied settings to a fresh generation. An explicit settings path must exist. Pass both fields to the world so it uses the selected visibility rule.

```rust
let generation = content::load_for_server(folder, settings)?;
let world = game::World::with_visibility(generation.maps, generation.visibility_update);
```

| Setting | Scope | Meaning |
|---|---|---|
| `step_milliseconds` | Generation, server | Time per cell on all maps. Zero applies the whole walk immediately |
| `max_step_milliseconds` | Generation | Upper bound for the generation's step time and server overrides. Season 1 uses 5000 ms |
| `longest_path_steps` | Generation | Maximum steps in one walk request. Season 1 uses 14 |
| `visibility_update` | Generation, server | `simultaneous` (default) checks visibility after all steps due at the same time. `sequential` checks after each step |
| `needs_a_character_of_level` | Class | Minimum level on the account. Set to 0 in the generation or server settings to allow creation without an existing character |
| `health`, `mana` | Class | Starting values. The Dark Lord defaults to 110 health and 60 mana |
| `start_map`, `start_cell` | Class | Set both together. The cell must be walkable on that map |

Two players walking in parallel just outside each other's view keep their distance. With `simultaneous` they stay out of view. With `sequential` they can briefly see each other if the trailing player moves first. Both modes process different step times separately.

The current `mu-world` program only registers the world. The libraries can be tested independently until the game loop is connected.

To convert a terrain file you supply, run the importer with an input path and a new output path. The importer writes a temporary file and creates a hard link to the completed terrain. Choose a directory on a filesystem that supports hard links. An interrupted import can leave a `.part` file. You can retry the import without overwriting an existing terrain. The output contains 256 rows of 256 hexadecimal digits. Keep the original file outside the repository.

```sh
cargo run --locked -p content --example import_terrain -- /path/to/Terrain1.att /path/to/lorencia.cells
```

## Run `mu-login`

```sh
cp config/mu-login.example.toml config/mu-login.toml   # set `listen`
cargo run -p mu-login -- --config config/mu-login.toml
```

It answers the original ConnectServer: the greeting, the world list and the address of the chosen world. Type commands in the console:

| Command | What it does |
|---|---|
| `worlds` | the worlds the database lists and their state |
| `status` | connections, how many were closed for each reason, and log lines lost |
| `reload` | checks the file again and says which changes need a restart; if it is wrong, the error names the line |
| `account create <account>` | creates an account; the password and the personal code are asked on the next lines, hidden, and never reach the history, the log or the screen |
| `account password <account>` | asks for a new password |
| `account ban <account> [days]` | bans for that many days, or until it is lifted |
| `account unban <account>` | lifts the ban |
| `account show <account>` | when it was created and whether it is banned |
| `help` | the list of commands |
| `quit` | stops the server (Ctrl+C and SIGTERM do the same) |

The account commands need PostgreSQL. `[database]` names the variable that holds its address (`DATABASE_URL` by default; the address itself never goes in the file). `mu-login` starts without waiting for the database, creates its tables the first time it answers, and says "the database does not answer" while it does not.

```sh
docker compose up -d postgres
export DATABASE_URL=postgres://postgres:<password>@127.0.0.1:5432/mu
```

An account name has 1 to 10 letters or digits. A password has 1 to 10 ASCII characters, without spaces or accents (the client sends bytes in its Windows code page, not UTF-8, and the original compares them as they are, so case matters). The personal code is exactly 7 digits: that is all the client lets the player type to delete a character or open the vault.

The world list comes from the `worlds` table, not from the file: each `mu-world` announces itself there and renews its row every few seconds. A world shows as open, full (no places left) or closed (it does not accept players, or did not renew for `seen_within_seconds`); the load is the share of places taken, never 100. `mu-login` reads the table every `refresh_seconds`; if the database does not answer it keeps the last list, which grows older until every world shows closed. With no worlds, the client receives an empty list. A row it cannot read (a `last_seen_at` of infinity, which only SQL written by hand leaves) is left out of the list and named in the log. A world appears when its `mu-world` runs and renews its row; without a renewal for `seen_within_seconds` it shows as closed.

A new `listen`, `obfuscation`, `launcher_version`, `[limits]`, `[log]`, `[console]`, `[database]` or `[worlds]` needs a restart; `reload` says so. Without standard input (as a service) it keeps running.

The log goes to standard error, and with `directory` in `[log]` also to one JSON file a day, ready for Grafana or CloudWatch agents. `level = "debug"` adds each connection, with the client's network but not its address. Details in [registro.md](docs/specs/registro.md).

To try it without a client, ask for the list with `printf '\xc1\x04\xf4\x02' | nc 127.0.0.1 44405 | xxd`.

`cargo build -p mu-login --no-default-features` builds it without the obfuscation layer; then `obfuscation` must be `false` in the configuration.

## Run `mu-world`

```sh
cp config/mu-world.example.toml config/mu-world.toml   # set `[world]` and `listen`
DATABASE_URL=postgres://postgres:<password>@127.0.0.1:5432/mu cargo run -p mu-world -- --config config/mu-world.toml
```

It does not play yet: it announces itself in the `worlds` table, renews its row every `renew_seconds`, and shows closed with no players until the game exists. It needs the database from the start and says which variable is missing when it is not there. If the database refuses the world, for example because another world number already has its name, it stops and says why; if it refuses a renewal, `status` says so and it keeps trying. The console has `status`, `shutdown [seconds]`, `help` and `quit`; `quit`, `shutdown`, Ctrl+C and the terminate signal retire the world at once, so `mu-login` shows it closed without waiting.

One `mu-world` runs per world number. A new one does not take a number that another renewed within `takeover_seconds`: it waits until that time runs out, or starts at once if the old one retired. If another `mu-world` takes the number later, this one stops. Keep `takeover_seconds` equal to `seen_within_seconds` of `mu-login`.

`shutdown [seconds]` waits `longest_countdown_seconds` of `[shutdown]` at most; a longer wait is refused and the world keeps running.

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

## Run it with Docker

```sh
cp config/mu-login.example.toml config/mu-login.toml   # the container reads the `config` folder
echo 'POSTGRES_PASSWORD=choose-one' > .env              # compose also starts PostgreSQL
docker compose up -d --build
docker compose logs mu-login
```

`docker compose attach mu-login` opens the console; Ctrl+P and then Ctrl+Q leave it with the server running. 
In the container, `quit` and Ctrl+C restart the server; `docker compose stop mu-login` stops it. The port in `listen` has to match the one in `compose.yaml`.
The log is in `docker compose logs mu-login`. The container is read-only, so a `directory` in `[log]` needs a volume mounted there.
