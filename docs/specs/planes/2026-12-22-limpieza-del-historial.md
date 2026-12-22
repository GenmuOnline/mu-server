# Plan de limpieza del historial de ítems

> Ejecutar las tareas con `superpowers:executing-plans`. Las casillas indican resultados comprobados.

**Objetivo.** `mu-login` borra por antigüedad el historial de ítems y los recibos de operaciones, 30 días por defecto, configurable, con la opción de no borrar nunca. No toca los ítems de los jugadores ni frena el juego o el guardado.

**Diseño aprobado.** [Caídas y respaldos](../caidas-y-respaldos.md), punto 8 (plazo elegido por Emanuel el 2026-12-21). Lo que sigue lo propone Claude y se aprueba con este plan: lo borra `mu-login`, la procedencia de un ítem vivo se conserva y los recibos siguen al historial.

**Tecnología.** Rust del repositorio, Tokio, SQLx y PostgreSQL 18. Sin dependencias nuevas y **sin cambio de esquema**.

## Reglas de borrado

- **Qué se borra.** Una entrada de `item_history_entries` con más de `retention_days` días, salvo la procedencia de un ítem vivo: si el ítem sigue en `items`, se conservan su entrada `created` y su última entrada. [`items.md`](../items.md#procedencia-del-ejemplar) pide poder consultar la procedencia mientras el ejemplar exista, y el piso decide por la última entrada si un ítem ya se movió.
- **Recibos.** Una fila de `applied_operations` con más de `retention_days` días y sin ninguna entrada que la use. Se borra después de las entradas.
- **Sin índice nuevo.** Las dos tablas crecen en el orden de `id` (identidad y UUID v7), así que se recorren por `id` en lotes y se paran en la primera fila reciente. Cada pasada vuelve a leer las entradas viejas que se conservan (a lo sumo dos por ítem vivo). Si esa lectura llega a pesar, un índice por fecha es un cambio de esquema y se pregunta antes.
- **Sin frenar el juego.** Cada lote es una transacción corta (`lock_timeout` de la base), con una pausa configurable entre lotes. Borrar filas viejas no bloquea las escrituras nuevas.
- **Pasada fallida.** Se avisa en el registro y se reintenta en la próxima; nada queda a medias porque cada lote es atómico.

## Configuración (`mu-login`, sección `[item_history]`)

| Clave | Por defecto | Significado |
|---|---|---|
| `retention_days` | 30 | Días que se conserva; `0` no borra nunca; máximo 36500 |
| `purge_interval_seconds` | 86400 | Una pasada al arrancar y luego cada tanto |
| `batch_rows` | 1000 | Filas leídas por lote |
| `batch_pause_milliseconds` | 100 | Espera entre lotes |

## Tareas

### 1. Borrar un lote en `storage`

- [x] Pruebas en `crates/storage` (`sqlx::test`): se borran las entradas de más de N días y quedan las recientes; de un ítem vivo quedan `created` y la última entrada aunque sean viejas; un ítem que ya no existe pierde todo su historial viejo; un recibo viejo sin entradas se borra, uno con entradas conservadas queda; un lote chico avanza con el cursor hasta el final y se detiene en lo reciente.
- [x] `Database::purge_item_history_step(older_than_days, cursor, rows)` devuelve cuántas filas borró y el cursor siguiente, o nada cuando terminó. Consultas con nombre propio en un módulo `item_history`.

### 2. Programar la pasada en `mu-login`

- [x] Pruebas: la configuración rechaza `batch_rows = 0`, un intervalo de 0 y más de 36500 días; el ejemplo `config/mu-login.example.toml` carga; un cambio de `[item_history]` pide reinicio.
- [x] Prueba de comportamiento (`apps/mu-login/tests/behavior`): con el programa en marcha se borra lo viejo, no lo reciente ni la procedencia de un ítem vivo, y con `retention_days = 0` no se borra nada.
- [x] `item_history.rs` con `keep_cleaning`, arrancado junto a la purga de personajes y detenido con el cierre.

### 3. Documentos

- [x] Actualizar `caidas-y-respaldos.md` (punto 8 deja de decir «no está programada») y la configuración de ejemplo. No va en `differences.md`: el 1.02i no tenía historial.
- [x] Formato, Clippy, pruebas de `storage`, `mu-login` (con y sin ofuscación) y `architecture`, `rust-review` y Context7 antes del PR. No se repitieron `mu-world`, `cargo deny` ni `schema-check`: no cambian.

## Fuera de este plan

- Medir el crecimiento con piso, baúl y comercio, y repetir las cargas de la etapa 3: hecho el 2026-12-22, en [la evidencia](../evidencia/etapa-3.md#repetición-de-las-mediciones-sobre-a7eb64b). Con 5 millones de filas la primera pasada tardó 14 min sin pausa y no frenó las escrituras: no hace falta un índice.
- El respaldo con `pg_dump` (etapa 6).
