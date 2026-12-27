# Base de datos nueva: PostgreSQL

Pedido del 2026-12-15: base nueva, con nombres claros en lugar de los de MU Online, y procedimientos almacenados solo si hacen falta. Las [migraciones](../../crates/storage/migrations/) definen las cuentas, los mundos, los personajes, las sesiones y los permisos de personal. El [borrador](sql/schema_draft.sql) completa el esquema para probarlo en PostgreSQL 18.

Se requiere PostgreSQL 18 o posterior. Antes de migrar se comprueba la versión. En `renew_world`, `RETURNING old` y `new` permiten comparar el estado anterior con el nuevo en la misma escritura. Si cambia la admisión, se cruza el cupo o se recupera un latido vencido, se avisa a `mu-login` después de confirmar la escritura. El vencimiento usa `takeover_seconds`, que debe coincidir con `seen_within_seconds`. Si falla el aviso, la lectura periódica recupera la fila confirmada.

## Cómo es la de hoy (leída de una copia)
- 71 tablas, 45 vacías, varias son copias de respaldo hechas a mano (en octubre eran 62: `database/docs/00_EVIDENCE_PACK.md`). **Ninguna clave foránea.**
- 72 procedimientos; 31 (`dt_*`) son restos de una herramienta de Visual Studio.
- El inventario es un bloque de 760 bytes y el baúl uno de 1200: no se puede consultar ni proteger un ítem.
- Contraseñas en texto plano (`memb__pwd`, 10 letras).
- Datos escondidos: `Quest` guarda misiones, una copia del mando del Dark Lord (bytes 47 y 48) y el VIP (byte 49).
- Los personajes de una cuenta son cinco columnas (`GameID1`..`GameID5`).

## Principios
1. **La base cuida la coherencia; el servidor, las reglas.** Claves foráneas, valores únicos y rangos en la base. Sin reglas de juego en procedimientos.
2. **Un ítem es una fila y está en un solo lugar:** un personaje, un baúl o el piso. Cambiar de lugar es cambiarle el dueño, nunca borrarlo y crearlo.
3. **Lo que se hace junto, se guarda junto:** un comercio, una mezcla, o avanzar una misión y cobrar su premio, es una transacción.
4. Contraseñas con Argon2id. Los cambios de esquema, en migraciones versionadas junto al código.
5. **Una tabla nace con el sistema que la usa,** en su etapa.
6. **Los largos en bytes los cuida el servidor.** El paquete lleva 10 bytes de nombre, en la codificación del cliente; la base guarda UTF-8 y solo puede poner un tope de letras. La cuenta es ASCII, así que ahí coinciden.

## Qué se tomó del plan de octubre
De [`database/docs/01_RECOMENDACION.md`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/master/database/docs/01_RECOMENDACION.md) y su prototipo:

| Idea | Cómo quedó |
|---|---|
| Guardar enseguida todo lo que mueve ítems o zen; lo demás, cada tanto | Igual |
| Operaciones con identificador: nunca repetir a ciegas una que no se sabe si entró | `applied_operations` |
| El maestro tiene que ser miembro de su gremio | Clave que se comprueba al confirmar. La columna `rank` sobra: en 1.02i hay maestro y miembros |
| Nombres sin espacios en los bordes | Igual |
| Último baúl elegido, en la cuenta | `accounts.selected_vault_position` |
| Alianza de cinco sin contador, con posiciones de 0 a 4 | Igual, cuando se haga el sistema |
| El guardado de una sesión vieja no entra | Con el token de la sesión |
| Contenedores en una tabla aparte | No: con dos lugares posibles alcanza con dos columnas |
| Capa `legacy` con los bytes viejos, y un servicio que habla con el GameServer de 2003 | No: el servidor nuevo no comparte la base con el viejo |

## Nombres
Las reglas están en [`nombres.md`](nombres.md).

| Hoy | Nuevo |
|---|---|
| `MEMB_INFO.memb___id`, `memb__pwd` | `accounts.login_name`, `password_hash` |
| `AccountCharacter.GameID1..5` | `characters.account_id`, `slot` |
| `Character.cLevel`, `LevelUpPoint`, `Dexterity`, `Leaderpoint` | `characters.level`, `unspent_stat_points`, `agility`, `command` |
| `Character.Inventory`, `warehouse.Items` | `items` |
| `Character.MagicList`, `Quest` | `character_skills`, `character_quests` |
| `Guild.G_Name`, `G_Master`, `G_Mark` | `guilds.name`, `master_character_id`, `emblem` |
| `OptionData` | `characters.client_settings` |

**Corregido el 2026-12-15:** el mando sale de `Leaderpoint`; los bytes de `Quest` son una copia. `zs_count` no es la cantidad de resets: todos los personajes nacen con 5 y ningún programa revisado lo usa.

## Qué está probado
`sql/check_schema.sh` carga el esquema en un PostgreSQL 18 descartable, revisa los nombres y corre [`sql/schema_checks.sql`](sql/schema_checks.sql). Un personaje borrado libera su plaza y conserva su nombre hasta la purga.

`characters.staff_role` admite `moderator`, `game_master`, `administrator` o `NULL` para un personaje común. El nivel vale en todos los mundos. La prueba de almacenamiento [`an_unknown_character_staff_role_is_rejected`](../../crates/storage/src/database/tests.rs#L93) comprueba que la base rechaza un nivel desconocido. `account_roles` conserva las asignaciones anteriores, con alcance global o por mundo. Solo las de administrador se consultan para la admisión VIP.

Aparte, con dos conexiones a la vez: si una sesión está guardando y otra la reemplaza, la segunda espera a que termine y lee lo último. Un guardado que llega después del reemplazo no cambia nada.

## Actualizar una base existente
Pedido por Emanuel el 2026-12-17: igual que OpenMU, el servidor no cambia una base que ya tiene datos sin que alguien lo confirme.

- **Base vacía** (ninguna migración aplicada): se instala sin preguntar, y el registro lo dice.
- **Base con migraciones pendientes:** depende de `[database] schema_updates`, que leen los dos programas. `"ask"` es el valor por defecto; `"apply"` actualiza sin preguntar y deja en el registro cada versión con su descripción.
- **Con `ask` y una terminal:** lista cada versión pendiente con su descripción y pregunta `Apply 2 pending migrations to "mu"? (y/n)`. Solo `y` o `Y` aplica; cualquier otra respuesta detiene el programa con un error que dice que no cambió nada.
- **Con `ask` y sin terminal** (Docker sin `attach`, systemd, CI): no arranca. Dice qué migraciones faltan y las dos salidas: arrancarlo desde una terminal o poner `schema_updates = "apply"`. Esto es una lectura de lo pedido que Emanuel no comentó: un servidor sin quien conteste no debe actualizar la base solo.
- **`mu-login`** pregunta igual al arrancar si ya llega a la base. Si la base contesta recién después y le faltan migraciones con `ask`, no puede preguntar en medio de su consola: las cuentas quedan sin usar, el registro dice qué falta y vuelve a mirar en el próximo uso.
- **Una base más nueva que el programa** (una versión aplicada que el programa no conoce) se rechaza, y el mensaje dice que hay que actualizar el programa.
- Revisar el estado no escribe nada: una base sin la tabla de migraciones cuenta como vacía y no se le crea la tabla.

La prueba está en `apps/mu-world/tests/behavior/program/schema_updates.rs` y `apps/mu-login/tests/behavior/schema_updates.rs`: base vacía sin pregunta; `y` aplica y conserva los datos; `n` y la falta de terminal dejan `_sqlx_migrations` como estaba; `apply` actualiza sin preguntar (`program/upgrade.rs`).

## Habilidades
`character_skills` guarda solo lo aprendido; lo que da el equipo no se guarda. Cada fila nombra la habilidad por su clave del catálogo (`skill_key`, con la forma `[a-z][a-z0-9_]*`), que no cambia aunque cambie el nombre visible, la fuente o el número de otro perfil. El número del cliente queda en el catálogo y se resuelve al escribir cada paquete. La migración `0011` exige esa forma, acota `position` de 0 a 255, lo que entra en un byte de `F3 11`, y `level` de 0 a 31, lo que entra en sus cinco bits. El tope de 20 lugares es de la generación. Al arrancar, el mundo comprueba que cada fila nombre una clave del catálogo y que su lugar entre en ese tope.

## Tablas que llegan con su sistema
Alianzas, matrimonio, castillo (una fila por puerta y estatua), inscripciones al asedio y puntajes de eventos.

Los resets son `characters.reset_count`. Los permisos VIP se guardan en `account_vip_grants` con su alcance y vigencia. [Resets](resets.md) · [VIP](entrada-y-vip.md)
