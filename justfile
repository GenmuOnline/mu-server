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
    MU_LOGIN_WAIT_FOR_WORLD=config/mu-world.toml "$binaries/mu-login" --config config/mu-login.toml < /dev/null &
    login=$!
    "$binaries/mu-world" --config config/mu-world.toml < /dev/null &
    world=$!
    stop() { kill "$login" "$world" 2>/dev/null; }
    trap 'stop; wait' EXIT
    # Ctrl+C already reached both servers: let them finish, without a second signal
    trap 'wait; exit 0' INT
    status=0
    wait -n "$login" "$world" || status=$?
    exit "$status"
