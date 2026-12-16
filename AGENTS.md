# mu-server

A MU Online server in Rust. It is a **recreation** based on what was recovered from 1.02i, not a copy: we keep what the player sees and plays, not how it was built.

## Status
**The design is not approved.** Only the project scaffolding exists. Do not write server code until the user approves the design.

Before you start, read [`docs/specs/README.md`](docs/specs/README.md). The design says who decided each thing; anything marked ◇ is open.

## Language
- **Spanish: only specs and plans** (the prose in `docs/specs/`), and the conversation with the user.
- **English: everything else.** Code, comments, SQL, scripts, configuration, file names of code, this file, the README, skills and commit messages. This includes the SQL, the scripts and the code blocks inside `docs/specs/`.

## Working with the user
- In Spanish, clear and short. The result first.
- **No bias.** For anything open: facts, options, and what each one gains and costs. Do not write your preference as if it were decided, and do not report half of a measurement.
- If only the user knows something, ask. Do not assume it silently.
- Always separate what was verified from what was inferred.

## Commands

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build -p mu-login --no-default-features   # must also build without FoxAnti
cargo deny check                                # licenses; requires cargo-deny
docs/specs/sql/check_schema.sh                  # schema; requires Docker and Node
```

The five `cargo` commands must pass without warnings before a task is closed.

## Layout

| Folder | What it is | May use |
|---|---|---|
| `apps/mu-login` | the server list | `protocol`, `runtime`, `foxanti` |
| `crates/protocol` | Webzen's original protocol | nothing of ours |
| `crates/foxanti` | the FoxAnti layer, optional | `protocol` |
| `crates/runtime` | connections, console, shutdown | `protocol` |
| `tests/architecture` | enforces this table | |

**Do not create anything before it is needed:** no crates, no system folders, no dependencies. A new crate is added to the table in `tests/architecture` on purpose.

## Code rules
- `unsafe` is forbidden. `unwrap` and `expect` only in tests.
- Test first, and watch it fail.
- `protocol` and `foxanti` know nothing about the network, files or the clock. Neither will `game`, when it exists, nor about the database.
- Packets are read and written by position. A struct is never copied to the wire.
- No code asks which season it is; it asks what is enabled.
- Every limit and every timeout comes from the configuration.
- Database: names follow [`docs/specs/nombres.md`](docs/specs/nombres.md); no game rules in procedures.
- Every deliberate difference from 1.02i goes to [`docs/differences.md`](docs/differences.md), with its test.

## Cautions
- Do not commit passwords, real addresses, captures with player data or game binaries. In examples, use `192.0.2.10`.
- From TrinityCore, AzerothCore and MaNGOS (GPL) we take ideas, never code. OpenMU is MIT: it may be quoted.
- Do not write to the old server's database or configuration without permission.
- Against the original ConnectServer, send only valid requests: each connection it closes kills one of its threads.

## Skills
They live in `.agents/skills/`; `.claude/skills/` are links. Origins and licenses in [`ORIGINS.md`](.agents/skills/ORIGINS.md).

| When | Skill |
|---|---|
| Writing or reviewing Rust | `rust-best-practices` |
| Async code with tokio | `rust-async-patterns` |
| Tests | `rust-testing` |
| Tables, queries or migrations | `postgresql-table-design`, `supabase-postgres-best-practices` |

If a skill contradicts this file or the design, these win. Design and planning use the Superpowers plugin, which is not copied here: designs go in `docs/specs/` and plans in `docs/specs/planes/`.

For library documentation, check the current version with Context7 instead of trusting memory.
