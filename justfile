# The commands of AGENTS.md, ready to run.
set default-list
set dotenv-load
set lazy

# An address already exported wins; otherwise .env names the password.
export DATABASE_URL := if env_var_or_default("DATABASE_URL", "") != "" { env_var("DATABASE_URL") } else { "postgres://postgres:" + env_var("POSTGRES_PASSWORD") + "@127.0.0.1:5432/mu" }

# Start PostgreSQL for the tests and the servers
database:
    docker compose up -d --wait postgres

# Compile both servers
build:
    cargo build -p mu-login -p mu-world

# Run every check before pushing: style, lints and tests, with and without obfuscation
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
test: database-address
    cargo test

# Build and test mu-login and mu-world without the obfuscation feature
test-without-obfuscation: database-address
    cargo build -p mu-login --no-default-features
    cargo test -p mu-login --no-default-features --lib
    cargo test -p mu-world --no-default-features --locked

# Check that storage builds offline and picks up changed inputs
storage-builds:
    bash crates/storage/tests/builds.sh

# Apply the pending migrations to the development database
migrate: database-address
    sqlx migrate run --source crates/storage/migrations

# Check that the committed .sqlx metadata matches the queries (needs SQLx CLI 0.9.1)
queries-check: database-address
    cargo sqlx prepare --check --workspace -- --all-targets

# Check the licenses of the dependencies (needs cargo-deny)
licenses:
    cargo deny check

# Check the schema document against the migrations (needs Docker and Node)
schema-check:
    docs/specs/sql/check_schema.sh

# Run mu-login with its configuration and the address of the database
login: database-address
    cargo run -p mu-login -- --config config/mu-login.toml

# Run mu-world with its configuration and the address of the database
world: database-address
    cargo run -p mu-world -- --config config/mu-world.toml

# Start PostgreSQL and both servers together until Ctrl+C, without their consoles
up: database build database-address
    #!/usr/bin/env bash
    set -uo pipefail
    ./target/debug/mu-login --config config/mu-login.toml < /dev/null &
    login=$!
    ./target/debug/mu-world --config config/mu-world.toml < /dev/null &
    world=$!
    stop() { kill "$login" "$world" 2>/dev/null; }
    trap 'stop; wait' EXIT
    # Ctrl+C already reached both servers: let them finish, without a second signal
    trap 'wait; exit 0' INT
    status=0
    wait -n "$login" "$world" || status=$?
    exit "$status"

# Stop at once when the password is not set, instead of failing on the database
[private]
database-address:
    @test -n "$DATABASE_URL"
