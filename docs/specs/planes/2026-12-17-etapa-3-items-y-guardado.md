# Etapa 3 · Ítems y guardado

> Para ejecutar el plan con agentes, usar `superpowers:subagent-driven-development` o `superpowers:executing-plans` por tarea. Las casillas indican resultados comprobados.

**Objetivo.** El personaje vuelve donde salió. Puede equiparse, comprar, vender, usar el baúl, tirar y levantar objetos y comerciar. Un corte en cualquier paso deja cada ítem y cada unidad de zen en el estado confirmado por la base. La excepción acordada es el piso de un mundo que se reinicia.

**Arquitectura.** La simulación de `mu-world` decide el estado del juego. Tareas asíncronas procesan los guardados en orden por personaje. Solo `storage` ejecuta SQL. `game` aplica las reglas, `content` carga la generación y `protocol` describe lo que ve el cliente. `mu-login` sigue gestionando la lista, las cuentas y la purga de personajes.

**Tecnología.** Rust del repositorio, Tokio, SQLx, PostgreSQL 18, TOML y el generador de protocolos existente. El guardado de posición usa el esquema y las dependencias actuales. Se aprobó la migración 0004 para equipo y mochila. El piso y los baúles se incorporarán con sus tareas.

**Diseño aprobado.** [Servidor](../2026-12-15-servidor-rust-design.md) · [Ítems](../items.md) · [Base de datos](../base-de-datos.md) · [Caídas y pruebas](../caidas-y-respaldos.md) · [Reconexión](../reconexion.md) · [Errores 1 a 3 y 6](../errores-del-1.02i.md) · [Paquetes](../paquetes.md).

**Estado.** Los PR #94 a #98 integraron en `main` el guardado de posición, la salida, la reconexión y la recuperación. Se comprobaron [el traspaso entre mundos y un minuto sin base con 3000 personajes](../evidencia/etapa-3.md#dos-mundos-y-una-misma-cuenta). Se probó la confirmación de apagado y se midieron los dos primeros vencimientos. Se incorporaron el catálogo, las transacciones, el equipo por clase y mundo y los [movimientos de inventario](../evidencia/movimiento-de-items.md). Los PR #130 a #134 integraron en `main` los objetos del piso, la interacción con NPC, las tiendas, el baúl y el comercio. El [PR #129](https://github.com/GenmuOnline/mu-server/pull/129) integró las mediciones y los cortes, recogidos en [la evidencia de la etapa 3](../evidencia/etapa-3.md). Las cargas, el crecimiento del historial y el reinicio de PostgreSQL se midieron en commits anteriores al rebase del 2026-12-21 y falta repetirlos sobre `main`. Quedan abiertos los controles de integración, las pruebas de Windows de la [etapa 2](../evidencia/etapa-2-windows.md) y la [etapa 3](../evidencia/etapa-3-windows.md) y las decisiones operativas del cierre. Las casillas vacías de las tareas 13 a 18 están por cotejar contra `main`.

## Orden y alcance

El usuario eligió empezar por el guardado el 2026-12-17. Primero se protegen mapa, celda y orientación con la sesión y la versión. Después se integran la salida y el guardado periódico. Por defecto se sortea el primer vencimiento de cada personaje entre 30 y 90 s del ingreso. Los siguientes vencen cada 60 s. Se puede probar la persistencia caminando. El guardado y el catálogo se juntan al escribir el primer inventario.

| Bloque | Tareas | Qué puede comprobar el operador al terminar |
|---|---|---|
| Referencia | 1 | Qué está capturado, leído o deducido del 1.02i |
| Guardado | 2–6 | Caminar, salir o perder la conexión y recuperar una posición comprobable |
| Ítems en memoria | 7–9 | Validar el catálogo, los tamaños, las fórmulas y los bytes de un ejemplar |
| Propiedad y equipo | 10–12 | Crear un personaje equipado y reorganizar el inventario sin perder objetos |
| Interacciones | 13–17 | Usar el piso, una tienda, un baúl y el comercio entre dos jugadores |
| Cierre | 18–19 | Medir recuperación y carga, comprobar el cliente real y el historial |

El combate, las ganancias de experiencia por monstruos y los grupos quedan en la etapa 4. Las [mezclas jugables](chaos-mix.md) están en la etapa 5. El [plan de caídas](../caidas-y-respaldos.md) también enumera cortar una mezcla en la 3. Propongo probar aquí la transacción de consumir y entregar objetos con datos de prueba y repetir el corte sobre una mezcla real en la 5. Quedan fuera las tiendas personales y los sistemas de otras seasons.

## Reglas para todas las tareas

- Una tarea por PR. Probar el fallo primero, implementar el cambio mínimo, repetir la prueba y ejecutar los [controles del proyecto](../../../AGENTS.md) antes de subir. Guardar en cada PR los resultados y los límites de la verificación. Un control manual pendiente queda abierto.
- Toda consulta va en `crates/storage`. Para cambiar el esquema, pedir autorización, añadir una migración, fijar su SHA-384 en `crates/storage/src/database/tests.rs` y quitar del borrador el DDL que pasa a migraciones. Con SQL nuevo regenerar y comprobar `.sqlx/` sobre una base de prueba migrada. Conservar las migraciones publicadas.
- Para un mensaje nuevo, fijar fuente, dirección, cabecera, cifrado, largos y ejemplos en `protocols/custom-1.02.09/game/` antes de generar código. Verificar con y sin ofuscación. Registrar diferencias deliberadas en [differences.md](../../differences.md).
- Los tiempos y topes ajustables van en la configuración. Los límites del formato 1.02i pertenecen al perfil. Para reglas del dueño, Lua solo decide en los puntos definidos en [ítems](../items.md). Rust valida y aplica. Pedir autorización antes de sumar una dependencia.
- Probar los cortes solo en bases y procesos descartables. Un fallo de lectura nunca habilita escribir un personaje, inventario o baúl vacío. No registrar paquetes, contraseñas, claves de baúl ni tokens.

## Casos para la revisión

| Si ocurre esto | Resultado exigido | Tarea |
|---|---|---|
| Un guardado se destraba después de cambiar la sesión o el arranque del mundo | La escritura vieja no modifica al dueño actual | 2 |
| Un personaje vuelve justo cuando vence su reserva | Retoma la copia en memoria o espera el último guardado antes de leer de nuevo | 3, 4 |
| Se apaga el mundo mientras un jugador está reconectando | Se incluye al personaje retenido y se guarda la última celda alcanzada | 6 |
| PostgreSQL confirma una transferencia y la respuesta se pierde | Se comprueba el identificador antes de resolverla. El cobro y la entrega ocurren una vez | 10, 15–17 |
| Dos posiciones iniciales distintas cubren una celda común | Se rechaza el movimiento completo y ambos objetos conservan su ubicación | 8, 12, 16 |

## 1. Referencias previas

- [x] [Anotar las primeras referencias](../evidencia/etapa-3.md) del catálogo, equipo inicial, mochila, baúl, comercio e inventario de entrada. Comprobar `F3 10` con las pruebas existentes y la captura de 302 bytes. Los paquetes de cada operación se verifican con su tarea.

## A. Guardar lo que cambia al caminar

### 2. Escribir una posición con la sesión y versión vigentes

**Archivos.** `crates/storage/src/{characters.rs,sessions.rs,lib.rs}`, `crates/storage/src/sessions/{position.rs,tests.rs,tests/position.rs}` y `.sqlx/`. Se usa [0003](../../../crates/storage/migrations/0003_characters_sessions.sql) tal como está. `Database::load_character` devuelve la celda y `save_version`.

**Interfaz.** `StoredCharacter.save_version: SaveVersion` conserva la versión leída. `CharacterPosition` lleva `map_number`, `x`, `y` y `facing_direction` como `u8`. `PositionSave` reúne `character: CharacterId`, `expected: SaveVersion` y `position: CharacterPosition`. La operación es `Database::save_position(&self, run: RunId, token: SessionToken, save: PositionSave, after: AfterSave) -> Result<SaveResult, StorageError>`, asíncrona. `AfterSave` distingue seguir en juego, volver a selección y cerrar la sesión. El resultado distingue `Saved(SaveVersion)`, `Stale` y `NotPlaying`.

**Confirmación perdida.** `Database::recover_position(&self, run: RunId, token: SessionToken, attempted: PositionSave) -> Result<Recovery, StorageError>` espera el bloqueo de la sesión y consulta la versión. Si sigue igual devuelve `Recovery::NotCommitted`. La versión siguiente con los cuatro campos de posición esperados confirma el guardado con `Recovery::Committed(SaveVersion)`. Otra combinación da `Recovery::Stale`. Si la salida ya cerró la sesión o desmarcó al personaje, la consulta devuelve `Recovery::NotPlaying`, igual que ante un cambio de dueño. Ese resultado por sí solo no permite confirmar la salida.

**Bloqueos.** Las dos operaciones usan `READ COMMITTED` para ver los cambios confirmados durante la espera. PostgreSQL limita cada espera por un bloqueo al plazo de `database.acquire_seconds`. Al vencer el plazo, revierte la operación y libera la fila del mundo para que se pueda renovar, incluso si `mu-world` ya dejó de esperar. El reintento vuelve a comprobar la sesión y la versión.

- [x] Crear `position_survives_a_fresh_login` usando `start_world`, `open` y `select_character`. Cargar el personaje de prueba en mapa 0, (182, 128), versión 0. Guardar (183, 128), dirección 3, y cerrar. Abrir otra sesión y exigir esos cuatro campos con versión 1. Comprobar que zen, vida, maná y opciones del cliente permanecen intactos.
- [x] Ejecutar `cargo test --locked -p storage position_` y comprobar la falla por la interfaz ausente. Añadir casos para seguir jugando y volver a selección. El primero conserva la selección y el segundo solo la desmarca.
- [x] Bloquear en orden el arranque vigente del mundo, la sesión seleccionada y el personaje. Asegurar que la sesión pertenece a ese mismo mundo y cuenta. Exigir el token, el personaje activo y la versión esperada. Actualizar exclusivamente mapa, celda, orientación y versión. Aplicar la salida en la misma transacción. Ante cualquier rechazo conservar la sesión y los datos previos.
- [x] Probar en dos conexiones un cambio de selección aún sin confirmar, un reemplazo de token y otro arranque del mismo mundo. Forzar un error al cerrar para comprobar que también se revierte la posición. Repetir la versión 0 después de guardar la 1 y comprobar que ninguna salida atrasada borra la sesión. Usar un bloqueo observable como en `a_pending_deselection_wins_over_a_late_client_settings_save`.
- [x] Migrar la base de prueba, ejecutar `cargo sqlx prepare --workspace -- --all-targets`, repetir el filtro y ejecutar `cargo test --locked -p storage`. Con todo verde, commit `feat(storage): save character position under the current session`.

### 3. Capturar la celda alcanzada y ordenar guardados

**Archivos.** `apps/mu-world/src/{world_thread.rs,presence.rs,presence/owners.rs,presence/jobs.rs}`, nuevo `presence/saves.rs` dentro de `src/`, pruebas en `apps/mu-world/tests/world_thread.rs` y `src/presence/tests.rs`.

- [x] Probar una caminata de tres pasos. Tras el primero la copia periódica contiene la primera celda y deja seguir. La copia final frena la marcha, descarta el camino pendiente y sigue en la primera celda al avanzar el reloj. Usar el mapa, la celda y la orientación de `Simulation::position`.
- [x] Entregar copias por mensaje entre la simulación y las tareas de base. El hilo del juego nunca espera a SQL. Iniciar el seguimiento al confirmar la entrada. Una reconexión conserva el trabajo del personaje con su versión y el nuevo token. Un ingreso rechazado no origina guardados.
- [x] Bloquear un guardado periódico y pedir la salida durante la marcha. Comprobar que se toma la copia final al terminar la cuenta regresiva y que se escribe al liberarse el bloqueo. Si falla una escritura periódica, volver a tomar la posición en el reintento y consultar dueño, selección y versión antes de escribir.
- [x] Bloquear una escritura durante dos vencimientos periódicos. Al liberarla se toma una sola copia de la última posición. Si empezó la salida se da prioridad a la copia final, incluso durante la recuperación de una confirmación perdida.
- [x] Verificar con `cargo test --locked -p mu-world --test world_thread` y `cargo test --locked -p mu-world --lib presence`. En `--test behavior`, comprobar que otro jugador puede caminar durante la demora.

### 4. Salir, volver a selección y agotar la reserva

**Archivos.** `apps/mu-world/src/{presence.rs,playing.rs,world_thread.rs}`, `apps/mu-world/tests/behavior/{saves,leaving,world,presence}.rs`.

- [x] Probar los tres modos de salida de 1.02i y volver a entrar por TCP. Comparar mapa, posición y dirección de `F3 03` con la última celda alcanzada. El pedido de salida mantiene su cuenta regresiva.
- [x] En `leave_world`, detener al personaje al terminar la cuenta y confirmar la escritura antes de responder. Mantener el orden de la respuesta y la desaparición para los vecinos. Si se corta el socket, el guardado sigue a cargo del mundo.
- [x] Al vencer la reserva o elegir otro personaje, guardar antes de liberar. Esperar el cierre de la reserva vencida antes de cargar. Un regreso a tiempo conserva al mismo personaje en memoria. Sin reserva previa, probar que `World::enter` rechaza una celda bloqueada o un mapa ausente. El servidor registra la causa y conserva la posición guardada.
- [x] Con una reserva vigente, rechazar un nombre inexistente, un mapa ausente o una celda bloqueada del personaje siguiente antes de liberar la reserva. Comprobar que se conserva la posición alcanzada del personaje original.
- [x] En `cargo test --locked -p mu-world --test behavior` cubrir regreso antes y después del límite, cambio de personaje, último cupo y un error al liberar la sesión. Confirmar que se preservan las opciones de cliente.
- [x] Repetir el corte antes de terminar de retomar al personaje y comprobar que se conserva la última posición.

### 5. Guardar periódicamente y recuperarse de una caída de PostgreSQL

**Archivos.** `apps/mu-world/src/{config.rs,config/presence.rs,presence.rs,presence/saves.rs,presence/saves/reconcile.rs,presence/schedule.rs,program.rs,program/admission.rs,registry.rs,server.rs,session.rs}`, `config/mu-world.example.toml` y `apps/mu-world/tests/behavior/{admission,presence,registration,world,saves,saves/recovery,saves/takeover}.rs`.

- [x] Comprobar con dos sorteos controlados el calendario de cada personaje. El usuario eligió el [sorteo de WoW](../evidencia/etapa-3.md#cuándo-guardar-la-posición). Probar los dos extremos del primer vencimiento a los 30 y 90 s, y los siguientes a los 90 y 150 s respectivamente, con el período de 60 s del ejemplo. Medir desde el instante previsto, sin sumar la duración de cada consulta al siguiente período.
- [x] Guardar un giro sin desplazamiento y luego un paso. Comprobar que el personaje en reserva sigue guardando y que la versión avanza al caminar tras reconectar con otro token.
- [x] Comprobar con un reloj controlado que la reconexión conserva el próximo vencimiento y que, sin cambios, no aumenta la versión.
- [ ] Al incorporar cambios de experiencia, vida y maná, usar sus valores reales. El paquete de entrada puede redondear o limitar esos valores. Los hitos se envían de inmediato. Ítems y zen siguen la transacción de cada operación.
- [x] Interrumpir conexiones a la base durante la salida y verificar que al recuperarse se guarda la posición y se libera la sesión. Por separado, provocar errores de escritura mientras se camina y comprobar que se guarda la última celda al reintentar.
- [x] [Suspender PostgreSQL en un contenedor descartable](../evidencia/etapa-3.md#pruebas-de-corte-y-retorno). Dejar caminar y cerrar la admisión local al cumplirse `registry.close_after_seconds` desde la última renovación confirmada. El usuario eligió 30 s por mundo en el ejemplo. Repetir con otro plazo mediante una renovación bloqueada.
- [x] Reabrir tras confirmar el arranque, revisar la propiedad de las sesiones y conciliar las posiciones. Si la versión cambió, descartar la copia local, desconectar y respetar la posición de la base tanto al recuperar como en el guardado periódico. Una salida o un cierre de sesión pendiente, un nuevo corte o el apagado impiden reabrir. Verificar también la cuenta que se quedó en selección, la reserva y el ingreso que esperaba una transferencia.
- [x] Bloquear movimientos de inventario durante el corte y comprobar que una escritura interrumpida se resuelve sin duplicar el ítem. Las pruebas de tienda, baúl y comercio corresponden a sus tareas.
- [x] Distinguir corte general de un mundo aislado. Probar que otro mundo con conexión sana puede reemplazar una sesión vencida y el anterior descarta escrituras sin autorización al volver. Medir pendientes por minuto, tiempo de recuperación y pérdida real.

### 6. Apagar sin perder a quien está caminando o en reserva

**Archivos.** `apps/mu-world/src/{server.rs,program.rs,program/confirmation.rs,supervision.rs,registry.rs,presence.rs,presence/jobs.rs,presence/saves.rs}`, `crates/runtime/src/console.rs`, `crates/storage/src/database.rs` y `apps/mu-world/tests/behavior/{console,crashes,saves/recovery,saves/shutdown}.rs`.

- [x] En un apagado pedido, cerrar ingresos, detener acciones, tomar copias finales y vaciar los guardados antes de limpiar sesiones y retirar el mundo. Mantener vivos los trabajos de los desconectados aunque se cancelen sus alarmas. Conservar el límite de apagado y avisar qué personajes quedan pendientes.
- [x] Acotar el apagado tras una señal externa. Comprobar por separado que el vigilante detecta un bloqueo y que los trabajos de base ya iniciados pueden terminar al apagar.
- [x] Probar un pánico o bloqueo con un guardado de posición en curso. Verificar que solo se termina lo ya solicitado, sin volver a leer la simulación dañada.
- [x] Con PostgreSQL caído, advertir y pedir confirmación al operador solo al iniciar el apagado interactivo. Una cuenta regresiva aceptada llega al final aunque se corte la conexión.
- [ ] Cuando haya comercio, cancelar intercambios sin confirmar. Falta: ninguna prueba apaga el mundo con un intercambio sin confirmar. Hoy solo se prueba que una desconexión libera la reserva (`trade_reserves_both_players_until_expiry_or_disconnect`) y la cancelación a mano (`nearby_players_open_and_cancel_a_trade`).
- [x] Probar `SIGTERM` con un jugador activo y otro en reserva, reiniciar y verificar cada celda. Con `SIGKILL` y base sana cortar antes del primer guardado y justo después de uno periódico. Verificar la última copia confirmada en ambos casos. Documentar el cambio de frecuencia frente al original.
- [x] [Medir en el mundo completo la espera desde cada vencimiento hasta la confirmación](../evidencia/etapa-3.md#espera-del-guardado-periódico-en-el-mundo-completo), incluido el primero. Se midieron los dos primeros con 3000 personajes.

## B. Qué es un objeto y dónde cabe

### 7. Cargar el catálogo de la generación

**Archivos.** `crates/game/src/items.rs`, `crates/content/src/{generation,items}.rs`, los respectivos `lib.rs`, `generations/season-1/content/items.toml` y pruebas de `content`.

- [x] Separar definición con clave estable, ejemplar y representación de cliente. Cargar Kris, Wings of Dragon, Box of Luck y Dark Raven con las [fuentes de 1.02i](../evidencia/etapa-3.md). Verificar las variantes en que el nivel cambia la identidad. Admitir opciones solo donde corresponden.
- [x] Rechazar nombres repetidos, referencias inexistentes, dos representaciones ambiguas, tamaños inválidos y atributos que el cliente no puede mostrar. Identificar archivo y línea. Comprobar que un error de recarga deja vigente el catálogo anterior. Quitar o redimensionar una definición en uso exige migración. Dos mundos que comparten inventarios deben entender todas sus definiciones y geometrías. Probar la recarga con dos mundos y un baúl compartido en memoria. Proponer un despliegue compatible en ambos antes de habilitar entregas nuevas. Un mundo incompatible no abre ni sobrescribe el contenedor afectado.
- [x] Probar `cargo test --locked -p content` con la generación y dos configuraciones independientes. No construir paquetes de otra season.

### 8. Validar el espacio de la mochila, el baúl y el comercio

**Archivos.** Nuevo `crates/game/src/inventory.rs`, `crates/game/src/lib.rs` y `crates/game/tests/inventory.rs`. Puede empezar con tamaños extraídos de la tarea 1.

- [x] Probar equipo 0–11 separado de la mochila 12–75, mochila 8 × 8, baúl 8 × 15 y oferta 8 × 4. Usar los bordes 67, 68 y 19 de la evidencia, la última celda de cada grilla, tamaño cero y coordenadas fuera de rango.
- [x] Colocar, retirar y mover por identidad. Validar todas las celdas antes de cambiar el estado. Al desplazar un objeto sobre parte de su propio rectángulo, comprobar solo el solapamiento con otros objetos. Rechazar posiciones corruptas al reconstruir desde filas.
- [x] Verificar con `cargo test --locked -p game --test inventory` que una operación rechazada conserva origen, destino y recuento. Repetir la carga en distinto orden.

### 9. Obtener los atributos y los bytes de cada ejemplar

**Archivos.** `crates/game/src/items/`, `apps/mu-world/src/profile/custom_1_02_09.rs`, `apps/mu-world/src/profile/custom_1_02_09/items.rs`, `crates/protocol/tests/world_messages.rs` y ejemplos en `tests/fixtures/gameserver/`.

- [x] Fijar para la generación los coeficientes y la durabilidad elegidos tras comparar el cliente, GameServer y repack. Probar redondeos, niveles, excelente, suerte y opciones con resultados independientes. Comparar las 32.768 combinaciones de durabilidad del banco de referencia y clasificar las diferencias.
- [x] Traducir la representación de la generación a los siete bytes del cliente. Probar la transformación de las opciones que MyDLL obtiene del ejemplar y la variante de una caja. Contrastar los registros con la captura. Los campos calculados se recomputan a partir de la definición.
- [x] Mantener separado el equipo de creación, selección y aparición. Verificar cada formato con datos de su propio mensaje. Repetir `cargo test --locked -p protocol --features client` y las pruebas de `game` y `mu-world`.

## C. Guardar la propiedad y mostrar el equipo

### 10. Una transacción por movimiento

**Archivos.** `crates/storage/migrations/`, `crates/storage/src/{items,operations}.rs`, `crates/storage/src/database/tests.rs`, `docs/specs/sql/{schema_draft,schema_checks}.sql` y `.sqlx/`. Depende de 2 y 7–9.

- [x] Construir la migración 0004 aprobada para equipo y mochila. Cada ejemplar requiere dueño y ubicación. El historial se llama `item_history_entries` según la convención de nombres en plural. El [borrador](../sql/schema_draft.sql) conserva los sistemas pendientes.
- [x] Crear un identificador UUID v7 en el servidor para cada ejemplar y otro para la operación. Mover la misma fila. Confirmar saldo, ubicación, opciones modificadas, resultado de la operación e historial juntos. Conservar el rastro al destruir el objeto o purgar al titular. En una operación con varios dueños bloquearlos en orden estable.
- [x] Rechazar repetir el identificador con distinto contenido o dueño. Si se pierde la respuesta al confirmar, resolver por el mismo identificador bajo exclusión antes de dar por hecho que falló. Probar dos solicitudes concurrentes, error al escribir historial y respuesta perdida tras confirmar. Una sola aplicación y un único resultado. Si se reconecta un participante, resolver primero la operación y reconciliar los inventarios y saldos de todos los afectados antes de publicar el resultado o enviar de nuevo el inventario.
- [x] Comprobar migración desde la etapa 2 y desde cero, restricciones, claves únicas y comprobación diferida para intercambios. Ejecutar también `bash crates/storage/tests/builds.sh` y `bash docs/specs/sql/check_schema.sh`.

### 11. Crear y recuperar el equipo inicial

**Archivos.** `generations/season-1/content/classes.toml`, `crates/content/src/classes.rs`, `crates/storage/src/characters.rs`, `apps/mu-world/src/{characters.rs,characters/replies.rs,playing/intro.rs,profile/custom_1_02_09.rs}` y pruebas de personajes y entrada.

- [x] Validar por clase el equipo de generación y sus ajustes por servidor. Usar la tabla de la tarea 1 y resolver el equipo del Dark Lord antes de fijar el ejemplo. Crear personaje y objetos en una sola transacción. Un nombre ocupado, un lugar agotado o un ítem fallido deja cero entregas parciales.
- [x] Reconstruir y validar el inventario al cargar. Enviar `F3 01`, `F3 00`, `F3 03` y `F3 10` en sus respectivos momentos. Volver a entrar y reconectar sin volver a entregar el equipo. Si falta la definición o la lectura falla, impedir el ingreso con una copia vacía.
- [x] Comprobar borrado suave, restauración y purga. El dueño conserva su equipo al restaurar y el historial permite explicar el destino de cada objeto al purgar. Comparar la apariencia con un segundo cliente.

### 12. Mover, equipar y desequipar

**Archivos.** `protocols/custom-1.02.09/game/`, `crates/game/src/inventory.rs`, `apps/mu-world/src/{session.rs,world_thread.rs,profile/custom_1_02_09.rs}` y `apps/mu-world/tests/behavior/inventory.rs` con su registro en `main.rs` de pruebas.

- [x] Documentar pedido y respuesta con evidencia. Validar lugar de origen, dimensiones, clase, manos, requisitos y bloqueos de cuenta antes de reservar el movimiento. El servidor identifica el objeto por el estado vigente del personaje.
- [x] Probar el intercambio atómico en las grillas y en la base. En el arrastre del cliente se decidió seguir el repack y rechazar los destinos ocupados. Probar manos incompatibles, mochila llena, doble pedido y desconexión durante el cambio. Publicar la respuesta y actualizar vecinos al confirmar. Al rechazar conservar ambos objetos. Verificar de nuevo al salir y reconectar.

## D. Interacciones con el mundo

Cada tarea incluye los mensajes de `protocols/custom-1.02.09/game/`, el registro en la sesión de `mu-world` y pruebas TCP. Las de comportamiento viven en `apps/mu-world/tests/behavior/`; las de apertura y transferencias del baúl, en `apps/mu-world/src/server/tests/entry/vaults.rs`, y se compilan con ofuscación. Para cada transferencia detener el proceso antes y después de confirmar. Verificar identidad, ubicación, historial y saldo al reiniciar. La simulación bloquea solo los recursos implicados y puede seguir atendiendo otras acciones.

### 13. Tirar y levantar

- [x] En `crates/game/src/ground.rs`, `crates/storage/src/items.rs`, `apps/mu-world/src/world_thread.rs` y `registry.rs` guardar ubicación, mundo y arranque. Probar que solo se ve y se puede levantar lo confirmado. Dos jugadores que alcanzan el mismo objeto dejan un único dueño. Cubierto por `ground_cut_before_drop`, `ground_cut_after_drop`, `two_players_cannot_pick_up_the_same_ground_item` y `a_late_ground_result_does_not_close_a_new_character_selection`.
- [x] Al arrancar, retirar con historial los restos de la ejecución anterior de ese mundo antes de anunciarlo. Probar dos subservidores sobre la misma base y una limpieza atrasada del dueño anterior. Lo confirmado en el piso se pierde en ese reinicio, los objetos ya levantados sobreviven. Cubierto por `restart_clears_only_previous_ground_on_the_restarting_world`.
- [x] Vencer los ítems tirados por jugadores según `[world].ground_item_lifetime_seconds`. Usar 120 segundos en el ejemplo y para configuraciones anteriores, como un [ítem común del repack 1.02i](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/MapItem.cpp#L109-L139). Contar desde que se publica la caída confirmada. Si una recogida ya reservó la caída, esperar su resultado. Confirmar el retiro y su historial antes de avisar que desapareció. Probar que un vencimiento atrasado no alcanza el mismo UUID si se vuelve a tirar. Cubierto por `a_dropped_item_disappears_when_its_lifetime_expires` y `ground_item_lifetime_defaults_for_older_files_and_can_be_configured`.

### 14. Interactuar con los NPC necesarios

- [x] Documentar en la evidencia los NPC, coordenadas y alcance de tienda y baúl de los mapas cargados. Añadir sus datos a `generations/season-1/content/`, cargar en `content`, modelar visibilidad y validar interacción en `game`. Cubierto por `shop_visibility_interaction_and_admitted_movement`.
- [x] Probar apertura desde una posición válida y rechazo en otro mapa o fuera de alcance. Cerrar la interacción al perder sus condiciones o la conexión. No agregar IA de monstruos. Cubierto por `a_shop_opened_during_a_walk_closes_when_range_is_lost`, `a_visible_shop_outside_interaction_range_is_silent` y `reconnecting_clears_the_open_shop_and_reintroduces_the_npc`.

### 15. Comprar y vender en tiendas

- [x] Cargar el stock en `content`, calcular y validar precio en `game` y guardar en `storage`. Comprobar saldo suficiente, precio efectivo, capacidad y cantidad. Al vender retirar exactamente el ejemplar aceptado y acreditar una sola vez. Cubierto por `a_shop_purchase_debits_zen_and_creates_the_displayed_item` y `repeated_orders_create_distinct_items_and_sale_destroys_only_the_selected_item`.
- [ ] Probar saldo insuficiente, desborde, lista modificada, falta de espacio, compra simultánea y desconexión tras pagar. Verificar que cada compra genera identidad propia incluso cuando el programa viejo usaba número de serie cero. Cubierto: saldo insuficiente, desborde, falta de espacio, compra simultánea, desconexión tras pagar e identidad propia, por `a_closed_shop_and_insufficient_zen_leave_inventory_unchanged`, `a_sale_above_the_zen_cap_keeps_the_original_item`, `a_full_backpack_refuses_the_purchase_without_spending`, `competing_orders_cannot_spend_the_same_zen_twice`, `reconnect_after_purchase_commit_restores_the_item_and_zen` y `repeated_orders_create_distinct_items_and_sale_destroys_only_the_selected_item`. Falta: una compra con una ranura que no está en la lista de la tienda (lista modificada).

### 16. Abrir el baúl y transferir ítems y zen

- [x] Corregir el transporte del Zen del baúl (`81`): el cliente lo manda en claro y el perfil lo leía como C3. Los pedidos C1 se prueban con bytes del cliente, ajenos a nuestro escritor. [Lectura del cliente y ensayo del operador](../evidencia/etapa-3.md#zen-del-baúl-81).
- [x] Enviar el aviso configurable `0x645` o `0x646` después del rechazo de un retiro de Zen o de un ítem por comisión impagable o bloqueo. Las pruebas TCP comprueban el orden y que el rechazo no genera un recibo de baúl. Para `custom-1.02.09`, se leyó el comportamiento en el GameServer decompilado y se tomaron los textos del archivo del repack que se infiere que carga. Los avisos no se observaron con el cliente original. [Evidencia de los avisos](../evidencia/etapa-3.md#avisos-del-retiro-0x645-0x646).

Cada baúl nuevo empieza sin PIN. El jugador puede establecer uno para proteger los retiros o quitarlo con la autorización correspondiente. Al abrir un baúl bloqueado, el jugador ve sus ítems y su saldo. Puede depositar ítems o Zen, y necesita desbloquear el baúl con su PIN para retirar cualquiera de los dos. [Apertura del baúl](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/DSProtocol.cpp#L1008-L1031) · [Retiros de ítems](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/protocol.cpp#L2799-L2815) · [Transferencias de Zen](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/protocol.cpp#L5657-L5695)

En `[vaults]`, `withdrawal_fee_zen` fija por mundo la tarifa en Zen para retirar un ítem o Zen. Cero permite retirar gratis, incluso si ambos saldos están en cero al retirar un ítem. Un mundo también puede elegir una [regla MUna](../comision-de-baul.md) para cotizar cada retiro. Si omite ambos ajustes, conserva la fórmula por nivel y PIN. Los depósitos son gratis. El [plan de la comisión](2026-12-21-comision-de-baul.md#2-integrar-la-cotización-en-mu-server) registra la prueba manual pendiente con tarifa fija y con MUna.

- [x] Elegir el baúl por cuenta, crear el baúl faltante al abrirlo y guardar el saldo y el PIN de cada baúl en `storage`.
- [x] Validar la grilla en `game`.
- [x] Distinguir un baúl nuevo de uno cuya lectura falla. Solo el primero se puede crear.
- [x] Confirmar en una transacción cada transferencia de Zen o ítems entre mochila y baúl, junto con el cobro cuando corresponde.
- [x] Detener el proceso antes y después de confirmar cada tipo de transferencia del baúl y verificar identidad, ubicación, historial y saldos al reiniciar. Cubierto en `crashes/vault.rs` por los cuatro tipos de transferencia, antes y después de confirmar, con y sin ofuscación (#152).
- [x] Denegar retiros del baúl bloqueado hasta verificar su PIN.
- [x] Separar los baúles de distintas cuentas y conservar el baúl seleccionado al reconectar.
- [x] Mantener separados los saldos del baúl principal y de los adicionales. Una prueba TCP deposita Zen en el baúl 1 y verifica en PostgreSQL que solo cambió el saldo de ese baúl.
- [ ] Contrastar el selector de baúles adicionales y el control de acceso con el cliente original.
- [ ] Completar el [recorrido del baúl con dos clientes originales en Windows](../evidencia/etapa-3-windows.md#recorrido-visual-y-persistencia).

### 17. Comerciar entre dos jugadores

- [x] En `crates/game/src/trade.rs` modelar invitación, oferta, confirmación de ambas partes y cancelación. Verificar cuándo un cambio invalida la aceptación. Sincronizar las dos filas de guardado, validar las dos sesiones y confirmar ítems, zen e historial en una transacción en `storage`. Cubierto por `item_and_zen_trade_settles_once_with_the_original_item_id` y `two_player_trade_replays_exact_items_and_balances_and_fences_old_sessions`.
- [ ] Probar oferta modificada, inventario sin espacio, aceptación cruzada, dos intentos sobre el mismo objeto, desconexión antes de confirmar y reinicio de PostgreSQL durante la operación. Cancelar al perder la conexión salvo lo que ya quedó confirmado. Recuperar ambos lados o ninguno. Cubierto: oferta modificada, inventario sin espacio (`a_full_receiving_backpack_rejects_trade_without_moving_items`) y cortes del proceso antes y después de confirmar (`trade_cut_before_commit_restores_both_participants`, `trade_cut_after_commit_recovers_both_participants`). Falta: reinicio de PostgreSQL durante la operación (los cortes son del proceso), desconexión antes de confirmar y dos intentos sobre el mismo objeto.

## E. Cierre

### 18. Medir las caídas y el costo

- [x] Extender `apps/mu-world/tests/{load.rs,behavior/crashes.rs}` y registrar resultados en [la evidencia](../evidencia/etapa-3.md). Para 800 y 3000 jugadores medir guardados confirmados por segundo, antigüedad del más atrasado, latencia de movimiento, desconexiones y tiempo de vaciado. La estimación de 50 escrituras por segundo para 3000 personajes que cambian es solo una referencia. Repetido sobre `a7eb64b` el 2026-12-22, con 800 y 3000 jugadores y un reinicio real de PostgreSQL: [repetición de las mediciones](../evidencia/etapa-3.md#repetición-de-las-mediciones-sobre-a7eb64b).
- [ ] Completar la [matriz de fallas](../caidas-y-respaldos.md#10-pruebas-que-tiene-que-pasar). Comparar saldos considerando cobros y entregas válidos. Medir crecimiento diario del historial y acordar su retención antes de activar limpieza. Revisar con el operador si se mantiene el juego abierto con la base caída. Medido el 2026-12-22: el crecimiento va de 737 a 1092 bytes por operación y la limpieza de 5 millones de filas no frena las escrituras. Retención (30 días) y base caída (seguir abierto) quedaron elegidas el 2026-12-21. Las mediciones están hechas; las celdas de corte del baúl que faltaban ([#152](https://github.com/GenmuOnline/mu-server/issues/152), punto 3) ya tienen prueba.

### 19. Comprobar con dos clientes originales

- [ ] Ejecutar la [guía aislada para dos clientes originales en Windows](../evidencia/etapa-3-windows.md). Conservar separadas las observaciones de MuRet, capturas y cliente original. Verificar apariencia, posición al volver, tienda, baúl, cambios visibles para vecinos, piso y comercio, incluido un corte en cada lado.
- [ ] Revisar que las diferencias estén documentadas y las pruebas pasen en ambos modos. La etapa se cierra con los resultados de Windows y la matriz de fallas completa. No marcar como verificada una operación que solo tenga una lectura de código.

## Decisiones que aún cambian el resultado

| Antes de | Punto por resolver |
|---|---|
| Primer consumo o reparación | Definir la frecuencia de persistencia de consumibles, durabilidad y gastos pequeños contra el juego. Las transferencias y la creación de ítems siguen siendo inmediatas. |
| 18 | Días de historial: 30, configurables, elegidos por el usuario el 2026-12-21 ([caídas y respaldos](../caidas-y-respaldos.md#8-poder-reparar-a-mano)). Crecimiento medido el 2026-12-22 y limpieza programada en el [plan](2026-12-22-limpieza-del-historial.md) (#151). Política de base caída: seguir abierto, elegido por el usuario el mismo día ([punto 6](../caidas-y-respaldos.md#6-base-caída)). |
