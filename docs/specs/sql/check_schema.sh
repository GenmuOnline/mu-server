#!/bin/bash
# Loads a schema into a throwaway PostgreSQL, runs schema_checks.sql and reviews names (schemalint) and changes (squawk). Touches no existing database.
# Usage: check_schema.sh [file.sql]     Requires docker and node.
set -euo pipefail
cd "$(dirname "$0")"
SCHEMA=${1:-schema_draft.sql}
NAME=mu-schema-$$
export PGPASSWORD_CHECK=$(head -c 12 /dev/urandom | od -An -tx1 | tr -d ' \n')
docker run -d --rm --name "$NAME" -p 127.0.0.1::5432 -e POSTGRES_PASSWORD="$PGPASSWORD_CHECK" postgres:18 > /dev/null
trap 'docker stop "$NAME" > /dev/null' EXIT
export PORT_CHECK=$(docker port "$NAME" 5432/tcp | head -1 | sed 's/.*://')
for _ in $(seq 30); do docker exec "$NAME" pg_isready -q -h 127.0.0.1 -U postgres && break; sleep 1; done
docker exec -i "$NAME" psql -q -v ON_ERROR_STOP=1 -U postgres < "$SCHEMA"
echo "== load: OK"
echo "== names (schemalint)"; FAILED=0
npx --yes schemalint@2.3.3 || FAILED=1
echo "== changes (squawk)"
npx --yes squawk-cli@2.75.0 --exclude=require-concurrent-index-creation,prefer-robust-stmts,require-lock-timeout,require-statement-timeout,prefer-bigint-over-int,prefer-bigint-over-smallint --pg-version=18 "$SCHEMA" || FAILED=1
echo "== behavior"
docker exec -i "$NAME" psql -q -At -U postgres < schema_checks.sql || FAILED=1
exit $FAILED
