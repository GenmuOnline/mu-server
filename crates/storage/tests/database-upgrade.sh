#!/usr/bin/env bash
set -euo pipefail

query() {
    psql --dbname="$DATABASE_URL" --no-psqlrc --no-align --tuples-only --quiet --set=ON_ERROR_STOP=1 "$@"
}

expect_query() {
    local description=$1 expected=$2 statement=$3 actual
    actual=$(query --command="$statement")
    diff -u --label "expected $description" --label "actual $description" \
        <(printf '%s\n' "$expected") <(printf '%s\n' "$actual")
}

if [[ "$DATABASE_URL" != */mu || "$DATABASE_URL" == *'?'* ]]; then
    echo 'Expected the CI database URL ending in /mu without query parameters' >&2
    exit 1
fi

history_query="SELECT version, encode(checksum, 'hex'), success FROM _sqlx_migrations ORDER BY version"
clean_history=$(query --command="$history_query")

# CREATE fails if the disposable database already exists, before any data can be changed.
query --command='CREATE DATABASE mu_upgrade'
export DATABASE_URL="${DATABASE_URL}_upgrade"
sqlx migrate run --source crates/storage/migrations --target-version 2

query <<'SQL'
INSERT INTO accounts (login_name, password_hash, email, selected_vault_position)
VALUES ('ciupgrade', '$argon2id$ci-fixture', 'upgrade@example.test', 3);

INSERT INTO worlds (id, name, address, port, player_count, max_players, is_listed)
VALUES (7, 'Upgrade Fixture', '192.0.2.20', 55907, 5, 72, false);
SQL

# Force SQLx to expand the storage queries even when CI restored a cached build.
cargo clean -p storage
env -u SQLX_OFFLINE cargo build -p mu-world --locked

# Compare with the last revision before 0003 (cb2b708) so edits to both installations cannot hide a checksum mismatch.
previous_history='1|2c3cfb59c96bfcd2b79a1a489f61fbf912521cc5afa14689a276e1468223275f6d65338eb3e36ae50bd9cc36c6c62173|t
2|23609635072c0d3f938c90e1ac0cb4576bd7a7b521f74f19f6c68f8c73d42f481abe156edc75995026009f327768d79a|t'
expect_query 'migration history after compilation' "$previous_history" "$history_query"
expect_query 'tables after compilation' 't|t' \
    "SELECT to_regclass('public.characters') IS NULL, to_regclass('public.account_sessions') IS NULL"

installed_on_query='SELECT version, installed_on FROM _sqlx_migrations ORDER BY version'
for startup in 1 2; do
    echo "Starting mu-world against the upgrade database ($startup/2)"
    timeout --kill-after=5s 30s "${CARGO_TARGET_DIR:-target}/debug/mu-world" \
        --config config/mu-world.example.toml <<< 'quit'

    expect_query 'upgraded tables' 't|t' \
        "SELECT to_regclass('public.characters') IS NOT NULL, to_regclass('public.account_sessions') IS NOT NULL"
    expect_query 'preserved account' '1|ciupgrade|$argon2id$ci-fixture|upgrade@example.test|3' \
        "SELECT id, login_name, password_hash, email, selected_vault_position FROM accounts WHERE login_name = 'ciupgrade'"
    expect_query 'preserved world' '7|Upgrade Fixture|192.0.2.20|55907|5|72|f' \
        'SELECT id, name, address, port, player_count, max_players, is_listed FROM worlds WHERE id = 7'
    expect_query 'migration history from the clean installation' "$clean_history" "$history_query"

    if [[ $startup == 1 ]]; then
        first_installations=$(query --command="$installed_on_query")
    else
        expect_query 'migration timestamps from the first startup' "$first_installations" "$installed_on_query"
    fi
done
