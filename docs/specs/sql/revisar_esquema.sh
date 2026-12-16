#!/bin/bash
# Carga un esquema en un PostgreSQL temporal, corre pruebas_esquema.sql y revisa los nombres (schemalint) y los cambios (squawk). No toca ninguna base existente.
# Uso: revisar_esquema.sh [archivo.sql]     Necesita docker y node.
set -euo pipefail
cd "$(dirname "$0")"
ESQUEMA=${1:-borrador_esquema.sql}
NOMBRE=mu-esquema-$$
export CLAVE=$(head -c 12 /dev/urandom | od -An -tx1 | tr -d ' \n')
docker run -d --rm --name "$NOMBRE" -p 127.0.0.1::5432 -e POSTGRES_PASSWORD="$CLAVE" postgres:18 > /dev/null
trap 'docker stop "$NOMBRE" > /dev/null' EXIT
export PUERTO=$(docker port "$NOMBRE" 5432/tcp | head -1 | sed 's/.*://')
for _ in $(seq 30); do docker exec "$NOMBRE" pg_isready -q -h 127.0.0.1 -U postgres && break; sleep 1; done
docker exec -i "$NOMBRE" psql -q -v ON_ERROR_STOP=1 -U postgres < "$ESQUEMA"
echo "== carga: OK"
echo "== nombres (schemalint)"; FALLO=0
npx --yes schemalint@2.3.3 || FALLO=1
echo "== cambios (squawk)"
npx --yes squawk-cli@2.75.0 --exclude=require-concurrent-index-creation,prefer-robust-stmts,require-lock-timeout,require-statement-timeout,prefer-bigint-over-int,prefer-bigint-over-smallint --pg-version=18 "$ESQUEMA" || FALLO=1
echo "== comportamiento"
docker exec -i "$NOMBRE" psql -q -At -U postgres < pruebas_esquema.sql || FALLO=1
exit $FALLO
