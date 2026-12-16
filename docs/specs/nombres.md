# Nombres de la base de datos

Salen de los skills `postgresql-table-design` y `supabase-postgres-best-practices`, y del vocabulario de OpenMU. Se revisan solos con [`sql/revisar_esquema.sh`](sql/revisar_esquema.sh).

| Regla | Sí | No |
|---|---|---|
| Inglés, minúsculas, palabras separadas por `_` | `created_at` | `CreateDate`, `"AccountID"` |
| Tablas en plural, columnas en singular | `characters.level` | `Character.cLevel` |
| Palabras completas | `reset_count`, `agility` | `zs_count`, `Dex`, `pk_cnt` |
| Clave propia `id`; la ajena, con el nombre de lo que señala | `characters.account_id` | `characters.account` |
| Número que viene de los datos del juego: `_number` | `map_number`, `skill_number` | `map_id` (no es clave de otra tabla) |
| Fecha: `_at` o `_until` | `last_login_at`, `banned_until` | `login_date` |
| Sí o no: `is_`, `has_`, `can_` | `is_locked` | `bloc_code` |
| Cantidad: `_count` | `murder_count` | `PkCount` |
| Los valores se leen | `reputation = 'outlaw'` | `PkLevel` con un número |
| El nombre dice para qué sirve | `unspent_stat_points` | `LevelUpPoint` |

## Qué mira cada herramienta
- **schemalint** (MIT): mayúsculas, plural, claves primarias, índices de las claves ajenas, tipos. Se le agregaron dos reglas propias en `sql/reglas-de-nombres.js`: abreviaturas prohibidas (incluye las de MU) y terminación según el tipo.
- **squawk** (Apache-2.0): cambios peligrosos sobre una base con datos. Se apagaron los avisos de "usar siempre `bigint`", porque una casilla o una coordenada nunca llegan a ese límite.
- Ninguna sabe si un nombre es *bueno*: eso se revisa leyendo.
