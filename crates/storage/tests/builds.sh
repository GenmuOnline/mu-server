#!/usr/bin/env bash
set -euo pipefail

# Keep the probe and the Cargo cache out of the developer's checkout.
TMPDIR=$(CDPATH='' cd -- "${TMPDIR:-/tmp}" && pwd -P)
export TMPDIR
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
cp -R Cargo.toml Cargo.lock rust-toolchain.toml apps crates tests tools "$scratch/"
mkdir "$scratch/.cargo" "$scratch/.sqlx"
cp .sqlx/*.json "$scratch/.sqlx/"
if [[ -f .cargo/config.toml ]]; then
    cp .cargo/config.toml "$scratch/.cargo/"
fi
cd "$scratch"
export CARGO_TARGET_DIR="$PWD/target"
export DATABASE_URL=postgres://nobody@127.0.0.1:1/none
unset SQLX_OFFLINE SQLX_OFFLINE_DIR

check_migrations() {
    cargo test --locked -p storage --lib database::tests::released_migrations_are_never_edited -- --exact
}

expect_failure() {
    if check_migrations > build.log 2>&1; then
        echo "Cargo reused a stale build. Expected $1" >&2
        exit 1
    fi
    if ! grep -Fq "$1" build.log; then
        cat build.log >&2
        exit 1
    fi
}

check_migrations
probe=crates/storage/migrations/99999999_rebuild_probe.sql
(set -C; printf 'SELECT 1;\n' > "$probe")
expect_failure 'each migration needs a pinned checksum'
rm "$probe"
check_migrations

mkdir hidden
mv .sqlx/*.json hidden/
expect_failure 'no cached data for this query'
mv hidden/*.json .sqlx/
check_migrations

SQLX_OFFLINE=false expect_failure 'error communicating with database'
