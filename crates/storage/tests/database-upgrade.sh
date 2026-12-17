#!/usr/bin/env bash
set -euo pipefail

query() {
    local url=$1
    shift
    psql --dbname="$url" --no-psqlrc --no-align --tuples-only --quiet --set=ON_ERROR_STOP=1 "$@"
}

expect_query() {
    local description=$1 expected=$2 statement=$3 actual
    actual=$(query "$DATABASE_URL" --command="$statement")
    diff -u --label "expected $description" --label "actual $description" \
        <(printf '%s\n' "$expected") <(printf '%s\n' "$actual")
}

history_query="SELECT version, encode(checksum, 'hex'), success FROM _sqlx_migrations ORDER BY version"
clean_history=$(query "$DATABASE_URL" --command="$history_query")
export DATABASE_URL="${UPGRADE_DATABASE_URL:?set the disposable upgrade database URL}"
sqlx database create
sqlx migrate run --source crates/storage/migrations --target-version 2

# Force SQLx to expand the storage queries even when CI restored a cached build.
cargo clean -p storage
cargo build -p mu-world --locked

expect_query 'migration history after compilation' $'1|t\n2|t' \
    'SELECT version, success FROM _sqlx_migrations ORDER BY version'
expect_query 'tables after compilation' 't|t' \
    "SELECT to_regclass('public.characters') IS NULL, to_regclass('public.account_sessions') IS NULL"

query "$DATABASE_URL" <<'SQL'
INSERT INTO accounts (login_name, password_hash, email, selected_vault_position)
VALUES ('ciupgrade', '$argon2id$ci-fixture', 'upgrade@example.test', 3);

INSERT INTO worlds (id, name, address, port, player_count, max_players, is_listed)
VALUES (7, 'Upgrade Fixture', '192.0.2.20', 55907, 5, 72, false);
SQL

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
        first_installations=$(query "$DATABASE_URL" --command="$installed_on_query")
    else
        expect_query 'migration timestamps from the first startup' "$first_installations" "$installed_on_query"
    fi
done
