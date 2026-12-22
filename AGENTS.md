# mu-server

A MU Online server in Rust. It is a **recreation** based on what was recovered from 1.02i, not a copy: we keep what the player sees and plays, not how it was built.

**Status: the design is approved and the server is built in stages.** New here? Start with the [documents index](docs/specs/README.md): it names the current stage and links its plan, where each task is marked done or pending.

## Workflow
1. **Spec first.** Behavior is written in `docs/specs/` and approved before any code.
2. **Plan.** Each stage has a plan in `docs/specs/planes/`, split into small tasks.
3. **Test.** Write the test and watch it fail for the right reason.
4. **Code.** The least that makes it pass. Then refactor with the tests green.
5. **Check.** Run the commands below. A task is done when all pass without warnings.

Small commits. Everything reaches `main` through a pull request, documents included.
Merge only when every check that started is green. Only the repository owner may skip this.

### Model selection

| Task | Model | Reasoning effort |
|---|---|---|
| Code implementation | The Codex model closest to Claude Sonnet, or Claude Sonnet 5.5 | `medium` for Claude Sonnet 5.5 |
| Code review | GPT-6.2 Sol | `high` for focused changes, `xhigh` for complex changes |
| Batch reviews and stage closeout | GPT-6.2 Sol | `xhigh` |
| Adversarial review | Claude Opus 5.5 | `high` for focused changes, `xhigh` for complex changes |
| Research and deep analysis | Astra 6.3 | `xhigh` by default, `max` for unusually deep analysis or work that requires fine detail |

Code can be written with Codex or with Claude. Adversarial reviews use Claude Opus 5.5.

### Review checkpoints

- Use GPT-6.2 Sol at `xhigh` for batch reviews. Review roughly every five tasks and always at the end of the stage. A five-task stage gets one batch review at the end. A ten-task stage gets one halfway through and one at the end. If a scheduled checkpoint coincides with the end of the stage, review the batch once. Run `desloppify` once per batch review, including the final one.
- Use GPT-6.2 Sol at `xhigh` for the stage closeout. Review the code, alignment with the approved plan, use of the relevant skills, compliance with `AGENTS.md`, and use of Context7. The final batch review and the stage closeout can happen in the same meeting. Apply the closeout criteria even when they share a meeting.

### Branches and pull requests
- **One problem, one branch, one pull request.** A branch never mixes two problems.
- **Stacked branches** only for a project split into milestones or tasks: each branch starts from the previous one, and its pull request targets that branch. Merge in order; after each merge, retarget the next pull request to `main`. A single problem is never stacked.
- **Names follow Conventional Commits (Angular):** `<type>/<short-kebab-description>` for the branch (`feat/world-code-type`, `fix/login-checksum`, `docs/agents-rules`), and `<type>(<scope>): <description>` for the title and each commit (`feat(protocol): add the world code type`). Types: `feat`, `fix`, `docs`, `refactor`, `test`, `perf`, `build`, `ci`, `chore`. Imperative, lower case, no final period.
- **The description is in English and complete:** the problem (what is wrong or missing, and for whom), the cause when known, what changed and why this way, what was verified and how, what was inferred and not verified, and any deliberate difference from 1.02i. A reviewer must understand it without opening the thread that produced it.

## Commands

```sh
docker compose up -d --wait postgres
export DATABASE_URL='postgres://postgres:<password>@127.0.0.1:5432/mu'   # URL-encode the password from .env
cargo test -p storage                           # example for a single crate
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build -p mu-login --no-default-features   # must also build without obfuscation
cargo test -p mu-login --no-default-features --lib   # and pass its own tests
cargo test -p mu-world --no-default-features --locked   # exercise the world without obfuscation
bash crates/storage/tests/builds.sh             # default build and incremental rebuilds in a temporary copy
sqlx migrate run --source crates/storage/migrations   # before checking queries against the development database
cargo sqlx prepare --check --workspace -- --all-targets   # verify the committed metadata
cargo deny check                                # licenses; requires cargo-deny
docs/specs/sql/check_schema.sh                  # schema; requires Docker and Node
```

`just` lists the recipes. `just check` runs formatting checks, Clippy and tests with and without obfuscation. Run `just storage-builds`, `just migrate`, `just queries-check`, `just licenses` and `just schema-check` separately. Keep the `justfile` and the commands above in sync.

CI runs the checks related to the files that changed; documents alone only run `changes`. The rules of `main` are in `.github/rulesets/main.json`. Run them all before pushing code. Never silence a lint to get it green: fix the code, or ask.

## Architecture
Dependencies point inward: apps wire things together, the inner crates know nothing about who uses them.

| Layer | Where | Knows about | May use |
|---|---|---|---|
| Programs | `apps/mu-login` | configuration and wiring | `protocol`, `runtime`, `obfuscation`, `storage`, `config` |
| Programs | `apps/mu-world` | configuration and wiring | `runtime`, `storage`, `config`, `content`, `game`, `protocol`, `obfuscation`, `muna` |
| Infrastructure | `crates/config` | the sections every program reads: `[log]`, `[console]`, `[database]` | `runtime`, `storage` |
| Infrastructure | `crates/content` | generation data, terrain files and server settings | `game` |
| Infrastructure | `crates/runtime` | network, console, log, shutdown | `protocol` |
| Infrastructure | `crates/storage` | PostgreSQL: every query and the migrations | nothing of ours |
| Adapter | `crates/obfuscation` | what the current client adds to the protocol, optional | `protocol` |
| Pure logic | `crates/protocol` | bytes and messages only | nothing of ours |
| Pure logic | `crates/game` | terrain, movement and visibility | nothing of ours |
| Tool | `tools/protocol-gen` | reads `protocols/`; writes the Rust of `protocol`, its tests and `docs/protocols/` | nothing of ours |

- `protocol`, `obfuscation` and `game` never touch the network, files, the clock, randomness or the database: they receive them as data.
- A module has one reason to change. If its name needs "and", "manager", "utils" or "helper", split it.
- Keep things private by default; a public item is a promise.
- **Do not create anything before it is needed:** no crates, folders, traits, options or dependencies "for later".

`tests/architecture` enforces this table. Change it on purpose, never to make a build pass.

## Code
- **Readable before clever.** The next reader should not have to stop and think.
- **Small and flat.** Clippy rejects functions over 60 lines, 5 parameters, 4 levels of nesting or a complexity of 10.
- **No god types or functions.** A type that knows everything is several types.
- **Names say what the game does:** `Guild::expel(member)`, not `process_data(flag)`. No abbreviations.
- **Make wrong states impossible:** an enum instead of two booleans, a `CharacterId` instead of a bare `i64`.
- **No untyped values.** `std::any::Any` is rejected; `serde_json::Value` and stringly-typed data only at the edge, and converted at once.
- `unsafe` is forbidden. `unwrap` and `expect` only in tests. Errors say what failed and with what.
- No `as` casts. No `dbg!`, `todo!` or `unimplemented!` left in the code. An `#[allow]` gives its reason.
- Packets are read and written by position; a struct is never copied to the wire.
- **Describe a packet in `protocols/` before coding it.** Its Rust is written by `cargo run -p protocol-gen`, never by hand, except what its file marks `manual = true`; `-- --check` must pass.
- Every limit and every timeout comes from the configuration.
- No code asks which season it is; it asks what is enabled.

## Comments
- Few, short, one line. CI rejects comment blocks of two lines or more.
- Explain **why**, never what. If the code needs an explanation, rename or split it first.
- No history, no commented-out code, no task numbers. Long explanations go to `docs/specs/`.

## Tests
- A test describes behavior a player or an operator would notice, and fails if that behavior breaks.
- **No tautologies:** do not repeat the implementation, test the compiler or the library, or assert on a mock you just configured.
- Expected values come from the spec or from captured evidence, not from running the code.
- Test through the public interface. One behavior per test; the name says which.
- When fixing a bug, the test that shows it comes first.

## Database

Cargo compiles queries using the committed `.sqlx/` metadata, even with `DATABASE_URL` set. A change to the migration directory, query metadata or `SQLX_OFFLINE` rebuilds `storage`. Use `cargo sqlx prepare --check` with the flags above to verify a live schema even when Cargo has a cached build. For database tests and the SQLx CLI, [export `DATABASE_URL`](README.md#try-it) first. After query or schema changes, run `cargo sqlx prepare --workspace -- --all-targets` and commit the updated `.sqlx/` with the code.

- Never edit a migration that reached `main` or its checksum. Add a new migration and pin its SHA-384 (`sha384sum <file>`) in `RELEASED` in [the storage test](crates/storage/src/database/tests.rs) in the same PR.
- Queries live in one place and are named after what they mean: `transfer_item`, `renew_vip`, not `update_items`. The same goes for models if an ORM is ever used.
- Names follow [`docs/specs/nombres.md`](docs/specs/nombres.md). Constraints live in the schema, game rules in Rust or Lua.
- "Not found" and "failed" are different results.

## Boundaries
**Always**
- Record each deliberate difference from 1.02i in [`docs/differences.md`](docs/differences.md), with its test.
- Separate what was verified from what was inferred, and report failures as they are.
- Check a library's current documentation with Context7 instead of trusting memory.

**Ask first**
- Adding a dependency, a crate or a program, or changing the schema or the architecture table.
- Anything only the user knows: gameplay choices, expected players, real data.
- Touching the old server, its database or its configuration.

**Never**
- Push to `main`, or merge a pull request the user did not ask to merge.
- Commit passwords, real addresses, player data or game binaries. Examples use `192.0.2.10`.
- Copy code from TrinityCore, AzerothCore or MaNGOS (GPL): ideas only. OpenMU is MIT and may be quoted.
- Delete or weaken a test to make it pass.

## Language
**Spanish** for specs, plans, the texts of `protocols/` and `docs/protocols/`, and talking with the user (the names in them are English). **English** for everything else: code, comments, SQL, scripts, configuration, file names, this file, skills and commits.

## Working with the user
- Short and clear, the result first.
- **No bias.** Show facts, options, and what each one gains and costs. Label your opinion as yours.
- If you do not know, ask.

## Skills
In `.agents/skills/`, linked from `.claude/skills/`; licenses in [`ORIGINS.md`](.agents/skills/ORIGINS.md). This file and the design win over any skill.

| When | Skill |
|---|---|
| Writing Rust | `rust-best-practices` |
| Reviewing Rust | `rust-review` |
| Async code with tokio | `rust-async-patterns` |
| Tests | `rust-testing` |
| Tables, queries or migrations | `postgresql-table-design`, `supabase-postgres-best-practices` |
| Writing or running recipes | `just` |

Design and planning use the Superpowers plugin, which is not copied here.
