# Etapa 3 · Primeras referencias del 1.02i

Revisión del 2026-12-17. La captura permite comprobar el inventario de entrada. Los tamaños, fórmulas y equipos iniciales provienen de lecturas del código y los datos. Todavía falta contrastarlos jugando con el cliente original. Los ejemplos de [ítems](../items.md) usan datos de season 6.

## Inventario al entrar

[Captura de entrada](../../../tests/fixtures/gameserver/server-inventory-f310.hex) del 2026-10-30 y [lectura del cliente](gameserver.md#f3-10-el-inventario--cable). La cabecera lógica es `C2 01 2E F3 10 25`. El paquete viaja cifrado como C4, incluso vacío. La [descripción del protocolo](../../../protocols/webzen-1.02i/game/inventory.toml) ya admite entradas de ocho bytes.

| Verificación en la captura descifrada | Resultado |
|---|---|
| Longitud | 302 bytes, seis de encabezado y 37 × 8 de contenido |
| Lugares distintos | 37, ocho de equipo y 29 de mochila |
| Primera entrada | `00 10 EF 73 40 00 00 00` |
| Última entrada | `3A 10 6F 6A 40 00 90 00` |

El primer byte identifica el lugar. Los otros siete describen el ítem para el cliente. [MyDLL, expansión y armado de listas](https://github.com/EmaNLJN/MyDLL-Research/blob/56a39acd/clean-mydll/src/game/items/item_packets.cpp#L15-L83) completa datos del ejemplar vivo que faltan en los cuatro bytes que arma el GameServer. El programa de referencia [prueba_items.cpp](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/tests/prueba_items.cpp#L42-L52) emite esos cuatro bytes. Para comparar con el cable hay que incluir también la transformación de MyDLL.

Quedan tres representaciones distintas para verificar. La creación devuelve 24 bytes de equipo, la lista de personajes usa 17 y el inventario tiene un registro por ítem. La [aparición de otro personaje](gameserver.md) sigue pendiente de la [prueba de dos clientes](etapa-2-windows.md). Un acierto en el inventario propio no valida la apariencia que ven los demás.

## Espacio disponible

El GameServer comprueba el rectángulo entero. [MyDLL](https://github.com/EmaNLJN/MyDLL-Research/blob/56a39acd/clean-mydll/src/gs/gs_offsets.h#L75-L81) confirma los límites y los doce lugares anteriores a la mochila.

| Lugar | Ancho × alto | Primera y última celda | Lectura del GameServer |
|---|---|---|---|
| Mochila | 8 × 8 | 12 a 75 | [user.cpp, inventario](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/reconstructed/win32-vc6/user.cpp#L6555-L6579) |
| Baúl | 8 × 15 | 0 a 119 | [user.cpp, baúl](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/reconstructed/win32-vc6/user.cpp#L6742-L6765) |
| Oferta de comercio | 8 × 4 | 0 a 31 | [user.cpp, comercio](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/reconstructed/win32-vc6/user.cpp#L7759-L7780) |

Casos deducidos para probar el borde de la mochila. Un objeto de 1 × 2 en 67 ocupa también 75. En 68 sobresale. Uno de 2 × 1 en 19 cruzaría de fila. La unicidad de la celda inicial en SQL deja pasar el caso de dos objetos que empiezan en 67 y 75 y se pisan. El juego tiene que validar la superficie completa también al cargar.

## Catálogo y fórmulas

En la [tabla del servidor en uso](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/client-research/mu-golden/servidor-en-uso-vm2003/item%28Kor%29.txt) figuran los cuatro ejemplos que pide el diseño. Los números de grupo e ítem son del perfil del cliente. Las reglas del juego usan claves estables.

| Nombre | Grupo, número | Línea | Tamaño |
|---|---|---|---|
| Kris | 0, 0 | 13 | 1 × 2 |
| Wings of Dragon | 12, 5 | 345 | 3 × 3 |
| Box of Luck | 14, 11 | 425 | 1 × 1 |
| Dark Raven | 13, 5 | 377 | 1 × 1 |

- **Requisitos.** La Kris tiene nivel base 6. Los coeficientes de fuerza y agilidad son 39/39 en el repack y 40/40 en el cliente según el [laboratorio](https://github.com/EmaNLJN/mu-online-reverse-lab/blob/9f83b4c7/analysis/mainexe/evidence/s31-assets/divergencias-cliente-servidor.md#L118-L128). Con la [fórmula entera del servidor](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/win32-vc6/zzzitem.cpp#L177-L197), una Kris normal +3 sin opciones requiere 35/35 usando 39. Sustituir 40 en esa misma fórmula da 38/38. Son cuentas para probar el redondeo. Falta comprobar el texto del cliente.
- **Durabilidad base.** Con 20 en la tabla y una Kris normal, el [GameServer reconstruido](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/reconstructed/win32-vc6/zzzitem.cpp#L2149-L2172) deja en cero la durabilidad de +12 y +13. El [repack integrado](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/win32-vc6/zzzitem.cpp#L2193-L2214) da 46 y 52. Documentar qué fórmula adopta la generación antes de fijar estos dos resultados en las pruebas.
- **Variantes.** Para las cajas hay que verificar el nivel que distingue cada variante. Para Dark Raven hay que verificar los datos de la mascota. Las dimensiones por sí solas no habilitan abrir cajas ni ganar experiencia.

## Equipo de un personaje nuevo

[DataServer, creación y vista previa](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/dataserver/src/reconstructed/mfc-vc6/ds_handlers.cpp#L842-L888). El DataServer consulta la durabilidad del artículo en su tabla y arma doce pares de bytes para la vista previa. Cada lugar vacío vale `FF FF`.

| Clase | Lugar 0 | Lugar 1 |
|---|---|---|
| Dark Wizard | Vacío | Vacío |
| Dark Knight | Small Axe (1, 0) | Vacío |
| Fairy Elf | Arrow (4, 15) | Short Bow (4, 0) |
| Magic Gladiator | Short Sword (0, 1) | Small Shield (6, 0) |

El DataServer usa la fila del Dark Knight cuando la clase es mayor que 3. Eso explica el hacha del Dark Lord. El [acuerdo sobre sus atributos](../errores-del-1.02i.md) fija sus cinco atributos. Queda por elegir el equipo inicial del Dark Lord en la configuración de ejemplo.

## Comprobaciones repetibles

Desde la raíz del servidor, con las referencias de la etapa 2 ya incluidas en el repositorio, ejecutar

```sh
cargo test --locked -p protocol --features client --test world_messages the_inventory
```

El 2026-12-17 pasaron las dos pruebas. Una lee la cantidad, los lugares primero y último y el primer ítem de la captura. La otra comprueba el encabezado del inventario vacío. [MuRet](https://github.com/ealujan/modern-mu-client-season-1/blob/c77d6768/Client/src/game/Protocol/Items/InventoryList.cpp#L20-L55) también lee la cantidad en la posición 5. Falta contrastar la codificación de los atributos de cada ejemplar que produzca el juego.

Para la durabilidad, el [banco de prueba del repack](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/tests/prueba_items.cpp#L154-L160) y [su comparador](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/tests/emular_items.py#L193-L197) recorren 1024 índices × 16 niveles × 2 estados de excelente. Se comprobó por lectura cómo se construyen los 32.768 casos. Sigue pendiente la comparación de Rust contra resultados independientes.

## Cuándo guardar la posición

Fuentes consultadas en GitHub el 2026-12-17. Se revisó código y configuración de estas revisiones. Las cifras de cada proyecto describen su programación del guardado. El tiempo hasta que la base lo confirma se mide aparte.

| Proyecto | Primera escritura y siguientes | Consecuencia para un personaje que acaba de entrar |
|---|---|---|
| OpenMU | El [reloj por mundo](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/PlugIns/PeriodicTasks/PerServerSchedule.cs#L34-L51) admite la primera ronda de inmediato. Fija la próxima al inicio de la ronda más el [intervalo de un minuto](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/PlugIns/PeriodicSaveProgressPlugInConfiguration.cs#L12-L16). [Espera cada guardado](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/PlugIns/PeriodicSaveProgressPlugIn.cs#L28-L61) de los personajes en juego. | Entra en la próxima enumeración que lo incluya. Su espera depende de cuándo entró y de cuántos estén delante. |
| TrinityCore 3.3.5 | [Sorteo al cargar](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/game/Entities/Player/Player.cpp#L17351-L17353) entre medio intervalo y uno y medio. El [archivo distribuido](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/worldserver/worldserver.conf.dist#L359-L363) indica 90 s. Al [iniciar un guardado](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/game/Entities/Player/Player.cpp#L19005-L19010) reinicia la cuenta. | Con ese archivo, primero entre 45 y 135 s. Si falta la clave el [valor interno](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/game/World/World.cpp#L719) es 15 min. |
| AzerothCore | Mismo [sorteo individual](https://github.com/azerothcore/azerothcore-wotlk/blob/05414bd894b554658df7ab11f4b448137d83af41/src/server/game/Entities/Player/PlayerStorage.cpp#L5436-L5438). El [ejemplo](https://github.com/azerothcore/azerothcore-wotlk/blob/05414bd894b554658df7ab11f4b448137d83af41/src/server/apps/worldserver/worldserver.conf.dist#L1884-L1888) indica 15 min y [se reinicia al guardar](https://github.com/azerothcore/azerothcore-wotlk/blob/05414bd894b554658df7ab11f4b448137d83af41/src/server/game/Entities/Player/PlayerStorage.cpp#L7253-L7259). | Entre 7,5 y 22,5 min al cargar. Adaptar ese sorteo a un período de 60 s da los 30–90 s del borrador. |
| rAthena | [Inicia la rotación](https://github.com/rathena/rathena/blob/1c3305835acb7387463b9e1395c2b58082bc8a1b/src/map/pc.cpp#L16148) tras un período. [Guarda como máximo uno por turno](https://github.com/rathena/rathena/blob/1c3305835acb7387463b9e1395c2b58082bc8a1b/src/map/pc.cpp#L13002-L13038) y separa los turnos según la población. El [ejemplo](https://github.com/rathena/rathena/blob/1c3305835acb7387463b9e1395c2b58082bc8a1b/conf/map_athena.conf#L87-L96) usa 300 s y un mínimo de 100 ms. | Depende del lugar en la rotación. Ese mínimo limita a diez por segundo. A 3000 jugadores la vuelta tarda al menos 300 s. |
| Paper | [Revisa los vencimientos por jugador y limita cuántos guarda por turno](https://github.com/PaperMC/Paper/blob/8e8510ac0a09a4c3ade4cb64d7e5bb7780d0166e/paper-server/patches/features/0014-Incremental-chunk-and-player-saving.patch#L113-L151). | Si varios vencen a la vez, algunos esperan más turnos. |
| Luanti | [Reloj compartido](https://github.com/luanti-org/luanti/blob/b9f2853b39cef24b8c10b419a831c2819728486d/src/server.cpp#L1115-L1137) y [guardado de los jugadores modificados](https://github.com/luanti-org/luanti/blob/b9f2853b39cef24b8c10b419a831c2819728486d/src/serverenvironment.cpp#L380-L394). | Un jugador sin cambios evita una escritura innecesaria. |

### Calendario elegido para cada `mu-world`

El usuario eligió el sorteo de WoW el 2026-12-17. El intervalo por defecto de `[presence]` es `save_interval_seconds = 60`. Cada personaje tiene su primer vencimiento entre 30 y 90 s del ingreso confirmado y los siguientes cada 60 s. Al cambiar el intervalo en un mundo se sortea el primero entre medio intervalo y uno y medio. La espera hasta la confirmación se suma al tiempo de progreso que se puede perder.

La rama local `feat/world-position-saves` en `3bc6307` implementa el calendario. El plan se publica antes de integrar ese código.

- La tarea periódica sigue activa durante la reserva. Si el primer vencimiento es a los 42 s, los siguientes son a los 102 y 162 s. Reconectar a los 55 s debe conservar el vencimiento de los 102 s. Falta comprobar ese instante en la prueba de reconexión.
- La tarea toma una copia y omite la escritura si coincide con la posición confirmada. Espera el resultado antes de volver a tomar una copia periódica. Tras una escritura lenta, `next_save` salta los vencimientos pasados y respeta el calendario original. Si la escritura falla, el reintento toma la posición actual. La salida detiene la marcha al terminar la cuenta regresiva y espera la confirmación del guardado final antes de responder.
- Sigue pendiente probar dos vencimientos durante una escritura bloqueada y evaluar la propuesta de conservar solo la copia pendiente más reciente y atender primero a los más atrasados.

La prueba de carga del mundo completo debe medir por separado la demora desde cada vencimiento hasta la confirmación y la antigüedad del primer cambio aún sin confirmar. Si un personaje no se movió en una hora, la edad de su última escritura por sí sola exagera la pérdida posible. Se conserva la política de [base caída](../caidas-y-respaldos.md#6-base-caída). Las transferencias de ítems y zen y la salida requieren confirmación sin esperar al próximo vencimiento.

### Prueba aislada de la operación de guardado

Las mediciones y las pruebas siguientes corresponden al código local de `3bc6307`. El 2026-12-17 se midió `Database::save_position` en Codex Cloud con cuatro CPU de cuota, Rust 1.97.1 en modo de prueba y PostgreSQL 18.7 local en Docker. Se usó una base descartable independiente, con `fsync` y `synchronous_commit` activados. Se ejecutaban a la vez las pruebas del proyecto en otras bases del mismo contenedor. Es una comparación exploratoria. Falta la prueba de la tarea 18 con jugadores, simulación y red.

Se crearon 3000 cuentas sintéticas con un personaje seleccionado por cuenta en el mismo mundo. Había cinco conexiones disponibles. Las cinco rondas usaron la misma sesión de cada jugador y cambiaron la coordenada X en cada escritura. Cada respuesta suministró la versión esperada para la siguiente ronda. Tras los 15.000 guardados se volvieron a leer los 3000 personajes. En todos se verificó que X valía 187 y que la versión coincidía con la devuelta por la última escritura.

La demora se cuenta desde el vencimiento previsto de cada personaje hasta recibir la respuesta de la transacción. Incluye cualquier espera antes de pedir la conexión. En ambos bancos de prueba Tokio ejecutó las tareas concurrentes en un solo hilo. En este primero cada tarea procesa su parte de los jugadores en serie. Cuando vencen juntos, todos tienen el mismo instante de partida. La ronda repartida fija el vencimiento del jugador de índice `i`, a partir de cero, en `inicio + i × 20 ms`. En ambos bancos se ordenaron las 3000 demoras de menor a mayor y se tomaron los valores en los puestos 1500 y 2970 para la mediana y el percentil 99.

| Orden | Vencimientos | Tareas | Ronda completa | Demora mediana | Percentil 99 | Máximo |
|---|---|---:|---:|---:|---:|---:|
| 1 | Juntos | 1 | 17,750 s | 8419 ms | 17.695 ms | 17.749 ms |
| 2 | Juntos | 5 | 4,840 s | 2261 ms | 4780 ms | 4840 ms |
| 3 | Cada 20 ms | 5 | 59,999 s | 5,5 ms | 82,2 ms | 143,1 ms |
| 4 | Juntos | 5 | 2,982 s | 1671 ms | 2952 ms | 2982 ms |
| 5 | Juntos | 1 | 9,804 s | 4818 ms | 9713 ms | 9804 ms |

La ronda repartida duró un minuto por diseño. Lo relevante es cuánto esperó cada personaje a partir de su propio vencimiento. En esta prueba la base atendió 50 escrituras por segundo en promedio con una demora máxima de 143,1 ms. El sorteo individual puede agrupar más vencimientos y se midió por separado. Los casos simultáneos dan una referencia para el apagado. Todos usaron `AfterSave::KeepPlaying`, sin cerrar sesiones. No se ejecutó el código de los otros servidores para obtener estos tiempos.

### Prueba del sorteo con 3000 personajes

El 2026-12-17 se repitió la medición en una base nueva del mismo PostgreSQL de laboratorio. Se usaron los identificadores de 3000 personajes creados en un mapa de prueba de `game`, un mismo instante de ingreso para todos, el código de calendario de `apps/mu-world/src/presence/schedule.rs` y una tarea de Tokio por personaje. Las tareas compartieron cinco conexiones. Al mismo tiempo se ejecutaban pruebas del proyecto en otras bases del contenedor.

Se calculó el primer vencimiento de cada personaje con `first_save`. Cada tarea esperó hasta ese instante, escribió la posición con `save_position` y usó la versión recibida para la segunda escritura. Se comprobó en segundos enteros que `next_save` fijara el segundo vencimiento 60 s después del primero. Se contaron los primeros vencimientos por segundo desde el ingreso y se midió el tiempo desde cada vencimiento hasta la respuesta de PostgreSQL.

Los primeros vencimientos estuvieron entre 30,013 y 89,995 s. El segundo más concurrido tuvo 64 vencimientos. Tras las 6000 escrituras se volvieron a leer los 3000 personajes. En todos se verificó que X valía 184 y que la versión coincidía con la devuelta por la segunda escritura. En ambos bancos la lectura final comprobó solo X y la versión. El mapa, la coordenada Y y la orientación se verificaron en pruebas funcionales separadas.

| Ronda | Mediana | Percentil 99 | Máximo |
|---|---:|---:|---:|
| Primer vencimiento sorteado | 6,778 ms | 109,363 ms | 303,052 ms |
| Segundo vencimiento | 6,576 ms | 121,198 ms | 206,325 ms |

Es una corrida con posiciones sintéticas. Mide el calendario, la espera por una conexión y la transacción. Falta medir el efecto de los clientes TCP, la simulación en marcha y las demás operaciones de un mundo completo. El máximo observado puede cambiar en otra corrida.

### Pruebas de posición, salida y recuperación

Las pruebas de guardado por TCP en `apps/mu-world/tests/behavior/saves.rs` y sus módulos usan procesos de `mu-world` y bases descartables. En los casos rápidos se configura un intervalo de un segundo. Las pruebas de calendario en `presence/schedule.rs` comprueban los extremos de 30 y 90 s con sorteos controlados.

- Con la escritura periódica bloqueada en PostgreSQL, un vecino ve la corrección de la caminata al terminar la cuenta regresiva. Al liberar el bloqueo, la celda guardada coincide con la de esa corrección.
- El primer paso se guarda con el personaje en reserva. Tras reconectar con otro token, se guarda el siguiente paso y la versión llega a 2. Esto comprueba la continuidad de las escrituras sin medir el instante del siguiente vencimiento.
- Los tres modos de salida, el cambio de personaje y el vencimiento de la reserva conservan la posición. En pruebas sin una reserva previa, una celda bloqueada o un mapa inexistente impiden entrar y quedan registrados sin cambiar la posición guardada.
- Un corte de conexiones durante la salida impide confirmar el cierre al cliente. Cuando vuelve la base, el mundo termina la escritura. Si fallan varias escrituras mientras el jugador camina, se guarda la última celda. En las pruebas de `crates/storage/src/sessions/tests/position.rs` la recuperación espera la transacción anterior y rechaza una revisión incompatible.
- `SIGTERM` guarda a un personaje conectado y otro en reserva. Si vence el límite mientras la fila sigue bloqueada, el proceso identifica al personaje y termina con error. Con `SIGKILL` antes del primer guardado vuelve la posición de ingreso. Después de un guardado periódico se recuperan la celda y la orientación confirmadas.
