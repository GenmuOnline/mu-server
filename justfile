# The commands of AGENTS.md, ready to run.
set default-list
set dotenv-load
set lazy

# Only recipes that use PostgreSQL should need credentials.
[private]
configured_url := env("DATABASE_URL", "")
[private]
password := env("POSTGRES_PASSWORD", "")
[private]
local_url := "postgres://postgres:" + encode_uri_component(password) + "@127.0.0.1:5432/mu"
[private]
database_url := if configured_url != "" { configured_url } else if password != "" { local_url } else { error("Export DATABASE_URL or set POSTGRES_PASSWORD in .env") }

# Start local PostgreSQL unless DATABASE_URL is already set
database:
    @if [ -z "${DATABASE_URL:-}" ]; then docker compose up -d --wait postgres; fi

# Compile both servers
build:
    cargo build -p mu-login -p mu-world --target-dir "${CARGO_TARGET_DIR:-target}"

# Check formatting and lints, then test with and without obfuscation
check: database format-check lint test test-without-obfuscation

# Apply the code style
format:
    cargo fmt

# Fail when the code is not formatted
format-check:
    cargo fmt --check

# Reject every warning in the code and in the tests
lint:
    cargo clippy --all-targets -- -D warnings

# Run the whole test suite against PostgreSQL
[env("DATABASE_URL", database_url)]
test:
    cargo test

# Build and test mu-login and mu-world without the obfuscation feature
[env("DATABASE_URL", database_url)]
test-without-obfuscation:
    cargo build -p mu-login --no-default-features
    cargo test -p mu-login --no-default-features --lib
    cargo test -p mu-world --no-default-features --locked

# Open the local Season 1 editor against a migrated database
[env("DATABASE_URL", database_url)]
spot-editor:
    cargo build -p mu-world --example spot_editor --locked
    python3 -B tools/spot-editor/serve.py

# Check the editor and the first database revision against the repack
[env("DATABASE_URL", database_url)]
spot-check:
    node --test tools/spot-editor/*.test.mjs
    python3 -B -m unittest discover -s tools/spot-editor
    cargo build -p mu-world --example spot_editor --locked
    python3 -B tools/spot-editor/check_seed.py

# Check that storage builds offline and picks up changed inputs
storage-builds:
    bash crates/storage/tests/builds.sh

# Apply the pending migrations to the development database
[env("DATABASE_URL", database_url)]
migrate:
    sqlx migrate run --source crates/storage/migrations

# Check that the committed .sqlx metadata matches the queries (needs SQLx CLI 0.9.1)
[env("DATABASE_URL", database_url)]
queries-check:
    cargo sqlx prepare --check --workspace -- --all-targets

# Check the licenses of the dependencies (needs cargo-deny)
licenses:
    cargo deny check

# Check the schema document against the migrations (needs Docker and Node)
schema-check:
    docs/specs/sql/check_schema.sh

# Run mu-login with its configuration and the address of the database
[env("DATABASE_URL", database_url)]
login:
    cargo run -p mu-login -- --config config/mu-login.toml

# Run mu-world with its configuration and the address of the database
[env("DATABASE_URL", database_url)]
world:
    cargo run -p mu-world -- --config config/mu-world.toml

# Run both servers without their consoles until Ctrl+C (needs Bash 5.1 or newer)
[env("DATABASE_URL", database_url)]
up: database build
    #!/usr/bin/env bash
    set -uo pipefail
    binaries="${CARGO_TARGET_DIR:-target}/debug"
    startup=$(mktemp -d) || exit 1
    export MU_JOINT_RUN_FILE="$startup/owner"
    trap 'rm -f -- "$MU_JOINT_RUN_FILE"; rmdir -- "$startup"' EXIT
    # Only the supervisor gets terminal signals. Both servers receive one termination request.
    set -m
    stopping=0
    trap 'stopping=1' INT TERM
    MU_LOGIN_WAIT_FOR_WORLD=config/mu-world.toml "$binaries/mu-login" --config config/mu-login.toml < /dev/null &
    login=$!
    "$binaries/mu-world" --config config/mu-world.toml < /dev/null &
    world=$!
    status=0
    if (( !stopping )); then
        wait -n -p finished "$login" "$world" || status=$?
    fi
    trap '' INT TERM
    if [[ -z "${finished:-}" && $stopping == 1 ]]; then status=0; fi
    for child in "$login" "$world"; do
        if [[ $child != "${finished:-}" ]]; then kill -TERM "$child" 2>/dev/null || true; fi
    done
    for child in "$login" "$world"; do
        if [[ $child != "${finished:-}" ]]; then
            wait "$child" || { failure=$?; if (( status == 0 )); then status=$failure; fi; }
        fi
    done
    exit "$status"
