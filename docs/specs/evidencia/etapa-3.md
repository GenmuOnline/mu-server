# Etapa 3 · Primeras referencias del 1.02i

Revisión del 2026-12-17. La captura permite comprobar el inventario de entrada. Los tamaños, fórmulas y equipos iniciales provienen de lecturas del código y los datos. Todavía falta contrastarlos jugando con el cliente original. Los ejemplos de [ítems](../items.md) usan datos de season 6.

## Inventario al entrar

[Captura de entrada](../../../tests/fixtures/gameserver/server-inventory-f310.hex) del 2026-10-30 y [lectura del cliente](gameserver.md#f3-10-el-inventario--cable). La cabecera lógica es `C2 01 2E F3 10 25`. El paquete viaja cifrado como C4, incluso vacío. La [descripción del protocolo](../../../protocols/custom-1.02.09/game/inventory.toml) ya admite entradas de ocho bytes.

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
- **Durabilidad base.** Con 20 en la tabla y una Kris normal, el [GameServer reconstruido](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/reconstructed/win32-vc6/zzzitem.cpp#L2149-L2172) deja en cero la durabilidad de +12 y +13. El [repack integrado](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/win32-vc6/zzzitem.cpp#L2193-L2214) da 46 y 52. La generación de ejemplo adopta la curva del repack integrado.
- **Variantes.** Para las cajas hay que verificar el nivel que distingue cada variante. Para Dark Raven hay que verificar los datos de la mascota. Las dimensiones por sí solas no habilitan abrir cajas ni ganar experiencia.

## Equipo de un personaje nuevo

[DataServer, creación y vista previa](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/dataserver/src/reconstructed/mfc-vc6/ds_handlers.cpp#L842-L888). El DataServer consulta la durabilidad del artículo en su tabla y arma doce pares de bytes para la vista previa. Cada lugar vacío vale `FF FF`.

| Clase | Lugar 0 | Lugar 1 |
|---|---|---|
| Dark Wizard | Vacío | Vacío |
| Dark Knight | Small Axe (1, 0) | Vacío |
| Fairy Elf | Arrow (4, 15) | Short Bow (4, 0) |
| Magic Gladiator | Short Sword (0, 1) | Small Shield (6, 0) |

El DataServer usa la fila del Dark Knight cuando la clase es mayor que 3. Eso explica el hacha del Dark Lord. El [acuerdo sobre sus atributos](../errores-del-1.02i.md) fija sus cinco atributos. La configuración de ejemplo usa Short Sword en el lugar 0 y Small Shield en el 1, como las reglas de OpenMU para [la espada](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/Persistence/Initialization/PlugIns/CharacterCreated/AddShortSwordForDarkLord.cs#L24) y [el escudo](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/Persistence/Initialization/PlugIns/CharacterCreated/AddSmallShieldForDarkLord.cs#L24). El [equipo se puede reemplazar por servidor](../items.md#equipo-al-crear-un-personaje).

OpenMU agrega por separado dos Ring of Warrior en la mochila mediante [la entrega de nivel 40](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/Persistence/Initialization/PlugIns/CharacterCreated/AddRingOfWarriorLevel40ForNewCharacters.cs#L23) y [la de nivel 80](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/Persistence/Initialization/PlugIns/CharacterCreated/AddRingOfWarriorLevel80ForNewCharacters.cs#L23). Usan grupo 13, número 20 y niveles 1 y 2. En 1.02i, la tabla del repack y el [Item.bmd decodificado](https://github.com/EmaNLJN/mu-online-reverse-lab/blob/9f83b4c7/analysis/decompilacion-maxima/assets/decoded/data/Local/item.bmd.xor3) identifican ese lugar como Wizard’s Ring. La [regla de MyDLL](https://github.com/EmaNLJN/MyDLL-Research/blob/56a39acd/clean-mydll/src/game/items/item_rules.cpp#L116-L121) exige nivel 94. El cliente distingue las variantes por nivel. La entrega al crear queda desactivada por defecto.

## Comprobaciones repetibles

Desde la raíz del servidor, con las referencias de la etapa 2 ya incluidas en el repositorio, ejecutar

```sh
cargo test --locked -p protocol --features client --test world_messages the_inventory
```

El 2026-12-17 pasaron las dos pruebas. Una lee la cantidad, los lugares primero y último y el primer ítem de la captura. La otra comprueba el encabezado del inventario vacío. [MuRet](https://github.com/ealujan/modern-mu-client-season-1/blob/c77d6768/Client/src/game/Protocol/Items/InventoryList.cpp#L20-L55) también lee la cantidad en la posición 5. Falta contrastar la codificación de los atributos de cada ejemplar que produzca el juego.

Para la durabilidad, el [banco de prueba del repack](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/tests/prueba_items.cpp#L154-L160) y [su comparador](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/tests/emular_items.py#L193-L197) recorren 1024 índices × 16 niveles × 2 estados de excelente. Se comprobó por lectura cómo se construyen los 32.768 casos. Los resultados de la comparación con Rust están abajo.

### Atributos y codificación implementados

La generación de ejemplo usa los coeficientes 39/39 del repack. Una Kris normal +3 pide 35 de fuerza y de agilidad. El catálogo permite editar ambos coeficientes y los bonos de durabilidad. El perfil de ejemplo toma la curva integrada, con 46 y 52 de durabilidad máxima en +12 y +13. Excelente altera los requisitos, el daño y la durabilidad de la Kris. En las Wings of Dragon, las banderas de ala tienen sus propios efectos y la durabilidad conserva el crecimiento normal. Suerte se transmite como opción y conserva los atributos calculados en esta etapa. [Fórmulas del repack](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/win32-vc6/zzzitem.cpp#L123-L275)

Se emuló el tramo `0x482EE0` del [ensamblado del repack en uso](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/disasm/gs_live.asm#L239483-L239561) con Unicorn 2.1.4 y se compiló la [función reconstruida](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/reconstructed/win32-vc6/zzzitem.cpp#L2149-L2172) como segundo resultado. El banco usa 1024 índices, 16 niveles y ambos estados de excelente, con una durabilidad inicial sintética `20 + índice % 7` escrita en el byte `0x30` de cada fila de `0x58` bytes. Hay 24.600 coincidencias y 8.168 diferencias entre las dos referencias. Las diferencias se concentran entre +12 y +15, con 8.136 casos ordinarios y 32 de alas. Las tres identidades de durabilidad fija coinciden en sus 96 casos. El banco de Rust repite las 32.768 comprobaciones con [los resultados numéricos deduplicados](../../../tests/fixtures/gameserver/durability-repack.csv). Los registros especiales de durabilidad fija se clasifican en el banco. Ninguna de sus identidades está en el catálogo inicial.

Para el inventario, dos entradas de la captura comprueban nivel, suerte, habilidad, grado adicional y la separación del grupo alto. La opción Ancient y el indicador de tipo extendido provienen del ejemplar vivo en MyDLL. Se verificaron con bytes construidos a partir de esa lectura. La generación de ejemplo carece de ítems de esos dos tipos. Las cajas de suerte y de Kundun +1 comparten grupo y número. Su nivel de cliente es 0 y 8, respectivamente, con nivel de mejora 0 para ambas en el estado del juego. [Expansión del inventario de MyDLL](https://github.com/EmaNLJN/MyDLL-Research/blob/56a39acd/clean-mydll/src/game/items/item_packets.cpp#L15-L83) · [Opción Ancient](https://github.com/EmaNLJN/MyDLL-Research/blob/56a39acd/docs/worn-items-pet-trade.md#sets-ancient)

La creación usa los pares de tipo y opciones de DataServer. La selección coincide con los 17 bytes de `F3 00` de la captura para el mismo equipo de `F3 10`. En la lista solo se marca el compañero en la posición 9. Se comprobó el formato de creación con un ejemplo construido. Falta verificarlo con el cliente original. [Creación en DataServer](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/dataserver/src/reconstructed/mfc-vc6/ds_handlers.cpp#L854-L886) · [Selección en GameServer](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/win32-vc6/DSProtocol.cpp#L283-L358)

En la aparición, el lector de MuRet usa el byte de equipo con índice 9 como máscara de Excelente. Las manos derecha e izquierda usan los bits 2 y 1. Casco, peto, pantalón, guantes y botas usan los bits 7 a 3, en ese orden. La reconstrucción de MyDLL escribe las piezas Ancient y el indicador del set completo en las posiciones 9 y 10. El servidor sigue la lectura de MuRet para marcar Excelente al aparecer. Cuando cambia una pieza a la vista de otro jugador, el mensaje `25` transmite las opciones de esa pieza. La comprobación usa ejemplos construidos. Falta verificar la apariencia con dos clientes originales. [Bits en MuRet](https://github.com/ealujan/modern-mu-client-season-1/blob/c77d67685a08d25aa81f528038be4cc948518fd8/Client/src/game/Kernel/CharacterAppearance.cpp#L80-L87) · [Lectura de la aparición](https://github.com/ealujan/modern-mu-client-season-1/blob/c77d67685a08d25aa81f528038be4cc948518fd8/Client/src/game/Kernel/CharacterAppearance.cpp#L220-L254) · [Aparición en MyDLL](https://github.com/EmaNLJN/MyDLL-Research/blob/56a39acd/clean-mydll/src/game/world/viewport_packets.cpp#L34-L68) · [Lectura del cambio de equipo](https://github.com/ealujan/modern-mu-client-season-1/blob/c77d67685a08d25aa81f528038be4cc948518fd8/Client/src/game/Actors/In/EquipmentShown.cpp#L147-L165)

En la mano izquierda del Dark Lord, la vista de 17 bytes usa el código compacto `0xA05` para el Dark Raven. El grupo alto se conserva en los siete bytes del inventario. En la vista, el cliente interpreta el código según la clase y la mano. Se comprobó la lectura en el [adaptador de equipo](https://github.com/EmaNLJN/MyDLL-Research/blob/56a39acd/clean-mydll/src/game/items/equipment.cpp#L19-L56) y el [cliente](https://github.com/ealujan/modern-mu-client-season-1/blob/c77d6768/Client/src/game/Kernel/CharacterAppearance.cpp#L229-L240). La prueba de representación conserva esa distinción.

### Equipo guardado al subir los requisitos

En OpenMU, el ingreso restaura la ranura de equipo guardada aunque hayan subido los requisitos de nivel o atributos. La pieza permanece equipada aunque la mochila esté llena. Conserva sus efectos si tiene durabilidad y sigue vigente. Los requisitos actuales se comprueban al equiparla otra vez. Se verificó por lectura del código. `mu-server` sigue esa regla para la ranura del equipo y los requisitos de nivel y atributos. Las pruebas suben por separado el nivel y la agilidad mínima de una Kris entre dos arranques y comprueban que conserve su ranura hasta que el personaje se la quite. [Carga](https://github.com/MUnique/OpenMU/blob/4e4156949a065f7b905b3699bc676f98a3170127/src/GameLogic/Storage.cs#L415-L433) · [Efectos del equipo](https://github.com/MUnique/OpenMU/blob/4e4156949a065f7b905b3699bc676f98a3170127/src/GameLogic/InventoryStorage.cs#L345-L370) · [Acción de equipar](https://github.com/MUnique/OpenMU/blob/4e4156949a065f7b905b3699bc676f98a3170127/src/GameLogic/PlayerActions/Items/MoveItemAction.cs#L346-L392)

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
- En `saves::recovery::a_retrying_exit_does_not_prevent_saving_other_reservations_at_shutdown`, PostgreSQL rechaza la escritura de Knight antes de `SIGTERM`. Mientras se reintenta esa salida, Other conserva su paso de (220, 110) a (221, 110) con dirección 7 y versión 1. El proceso termina con error al vencer el plazo de 2 s.
- En `server::tests::entry::reconcile::queued_final_saves_get_their_own_database_deadline`, dos personajes comparten una sola conexión. Se bloquea cada sesión por separado y se adelanta el reloj de Tokio 18 s en cada bloqueo. Con un límite de 30 s por consulta, ambos guardados terminan en el primer intento.

## Cómo responden otros servidores

Revisión del código público del 2026-12-17. Los proyectos usan señales y bases distintas. Ninguno de estos casos fija un plazo universal para cerrar ingresos.

| Proyecto | Qué se comprobó |
|---|---|
| OpenMU | Si falla la consulta de [ingreso](https://github.com/MUnique/OpenMU/blob/52148fc5377bf86b517d0bb6c9fd38a715d6b626/src/GameLogic/PlayerActions/LoginAction.cs#L154-L172), responde con un error de conexión. El [guardado periódico](https://github.com/MUnique/OpenMU/blob/52148fc5377bf86b517d0bb6c9fd38a715d6b626/src/GameLogic/PlugIns/PeriodicSaveProgressPlugIn.cs#L28-L61) registra errores y sigue. Al [salir](https://github.com/MUnique/OpenMU/blob/52148fc5377bf86b517d0bb6c9fd38a715d6b626/src/GameLogic/Player.cs#L1497-L1504) se puede perder progreso. Las [comprobaciones de Kubernetes](https://github.com/MUnique/OpenMU/blob/52148fc5377bf86b517d0bb6c9fd38a715d6b626/deploy/kubernetes/openmu/templates/_helpers.tpl#L73-L85) son de infraestructura. No demuestran una regla de 30 s dentro del juego. |
| [TrinityCore 3.3.5](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/database/Database/MySQLConnection.cpp#L531-L590) y [AzerothCore](https://github.com/azerothcore/azerothcore-wotlk/blob/56736473266c6b9b86064e9f6d16348a188e055d/src/server/database/Database/MySQLConnection.cpp#L618-L687) | Ante ciertos errores de MySQL reintentan la conexión hasta cinco veces, con pausas de 3 s entre intentos. Agotarlos puede terminar el proceso. Es una política de conexión a MySQL. |
| rAthena | La [configuración](https://github.com/rathena/rathena/blob/1c3305835acb7387463b9e1395c2b58082bc8a1b/conf/inter_athena.conf#L79-L85) admite [reintentos](https://github.com/rathena/rathena/blob/1c3305835acb7387463b9e1395c2b58082bc8a1b/src/common/sql.cpp#L960-L973) limitados o ilimitados. En otro nivel, el servidor de mapas [rechaza la autenticación](https://github.com/rathena/rathena/blob/1c3305835acb7387463b9e1395c2b58082bc8a1b/src/map/chrif.cpp#L627-L633) si perdió al servidor de personajes. |

**Decisión para mu-server.** En el ejemplo de `mu-world`, la sección `[registry]` indica `close_after_seconds = 30`. Son 30 s desde la última renovación confirmada, incluso si otra sigue bloqueada. Se exige un valor mayor que `renew_seconds`. Al omitirlo se usan 30 s, salvo en archivos antiguos con `renew_seconds` de 30 s o más. Para que esos mundos no cierren entre renovaciones se usa su `takeover_seconds`. El operador puede fijar los tres valores por separado.

El valor de ejemplo coincide con los 30 s de vigencia de la lista de `mu-login`. Cada proceso usa su propio reloj. La lista se basa en la antigüedad de la fila en PostgreSQL. El cierre local se basa en la confirmación recibida por el mundo. El reemplazo del mismo número de mundo usa `takeover_seconds`. Desplazar la sesión de otro mundo requiere observarlo sin renovaciones durante `presence.world_stale_seconds` (120 s), con la conexión local sana.

### Segunda lectura para reevaluar la base caída

Revisión del 2026-12-21, para la [decisión 3](../caidas-y-respaldos.md#6-base-caída). Leído en el código de cada proyecto en la revisión del enlace, sin ejecutar ninguno. De L2J Server no se revisó este punto.

| Proyecto | Qué hace cuando pierde la base |
|---|---|
| OpenMU `45f0e43` | Sigue abierto. El [ingreso](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/PlayerActions/LoginAction.cs#L144-L171) responde error de conexión. El [guardado periódico](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/PlugIns/PeriodicSaveProgressPlugIn.cs#L40-L66) anota el error y sigue. [Tirar](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/PlayerActions/Items/DropItemAction.cs#L96-L113) y [comerciar](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/TradeExchange.cs#L163-L211) se cancelan si no se pudo escribir. [Al salir](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameServer/GameServer.cs#L648-L662) se pierde el progreso, con un pendiente para anotarlo. No cierra la entrada por tiempo ni se apaga. |
| [TrinityCore `0019b10`](https://github.com/TrinityCore/TrinityCore/blob/0019b10a14ec14dba1517db044893c8422f61b8c/src/server/database/Database/MySQLConnection.cpp#L527-L587) y [AzerothCore `79f6c35`](https://github.com/azerothcore/azerothcore-wotlk/blob/79f6c35656c522201b538c6f7e8a286e8a412654/src/server/database/Database/MySQLConnection.cpp#L618-L687) | Cuando una consulta encuentra la conexión perdida, reintentan conectar cinco veces con 3 s de pausa. Si no vuelve, esperan 10 s y terminan el proceso «para evitar datos corruptos». |
| [CMaNGOS `3d7766e`](https://github.com/cmangos/mangos-wotlk/blob/3d7766e20d9758472590646126d3b7a1fe727245/src/shared/Database/DatabaseMysql.cpp#L176-L262) | La consulta fallida se anota y se descarta, y el mundo sigue. No se encontró reconexión ni apagado. |
| [VMaNGOS `6ac8a74`](https://github.com/vmangos/core/blob/6ac8a74f11dbb246c2a2a53d67ebc37ea56b129e/src/shared/Database/DatabaseMysql.cpp#L153-L236) | Un intento de reconexión por cada consulta fallida. Si falla, la consulta se descarta y el mundo sigue. |
| rAthena `1c33058` | [Por defecto](https://github.com/rathena/rathena/blob/1c3305835acb7387463b9e1395c2b58082bc8a1b/conf/inter_athena.conf#L79-L85) reintenta sin límite. La otra opción [apaga el servidor](https://github.com/rathena/rathena/blob/1c3305835acb7387463b9e1395c2b58082bc8a1b/src/common/sql.cpp#L960-L973) tras los intentos configurados. |
| [Forgotten Server `2beaf08`](https://github.com/otland/forgottenserver/blob/2beaf08038b49bd4b428bd53a2cffa80279253a9/src/database.cpp#L61-L79) | Fuera de una transacción, reconecta cada segundo y sin límite, mientras quien pidió la consulta espera. |

Son dos familias. Cinco proyectos siguen abiertos, aunque CMaNGOS y VMaNGOS pierden en silencio lo que no pudieron escribir y OpenMU pierde el progreso de quien sale. TrinityCore y AzerothCore prefieren terminar el proceso unos 22 s después de la consulta que lo nota: cuatro pausas de 3 s y los 10 s finales, más lo que tarde cada intento. Ninguno cierra la entrada por tiempo como `registry.close_after_seconds`.

### Pruebas de corte y retorno

- En `cargo test --locked -p mu-world --test behavior admission::` se bloquea la renovación antes de que tome la fila. Con renovaciones cada segundo y cierre a los 3 s, tanto el cliente que vio el formulario antes del corte como el que conecta después reciben aviso y resultado 7 al intentar entrar. Otro jugador puede caminar. Tras la renovación y la comprobación de posiciones se permite entrar. Durante la cuenta regresiva de apagado la renovación deja el mundo cerrado.
- En `cargo test --locked -p mu-world --lib server::tests::entry` se bloquea el cambio de sesión hasta después del cierre. Se comprueban el aviso y la liberación del cupo. Se cubren el jugador inmóvil, la reserva, la cuenta en selección, la pérdida de titularidad, un conflicto de versión y el inicio de una salida mientras se comprueba otra cuenta. Un cambio externo de versión prevalece en la recuperación y en el guardado periódico. Se verifica que el siguiente ingreso lea la celda guardada, que el token reemplazante se conserve y que se descarte la reserva aun si falla el primer borrado de la sesión anterior. Con el reloj de Tokio se comprueba el siguiente vencimiento tras reconectar y que dos vencimientos durante una escritura dejan una sola copia actualizada.
- En `cargo test --locked -p mu-world --test behavior saves::recovery` se desconecta la base de prueba y se impiden nuevas conexiones. Con un intervalo de guardado de 1 s se camina hasta (181, 116) y se confirma una vez al volver. Si también muere el mundo tras caminar de X = 179 a 180, queda X = 179, versión 1.
- En `server::tests::entry::periodic::crash` se bloquea la simulación al retomar un personaje. El vigilante informa el bloqueo. La prueba activa la misma ruta de cierre del servidor que usa el programa al perder la simulación. Se completa la escritura ya enviada y se descarta el giro posterior.
- En `server::tests::entry::reentry::a_stalled_return_cannot_keep_the_database_drain_waiting_for_the_entry_packets`, el hilo de la simulación conserva el bloqueo de la sesión mientras prepara los paquetes de regreso. Al informar la pérdida de la simulación, el servidor termina de esperar a la base aunque ese hilo siga detenido.

**Pausa completa de PostgreSQL 18.** Prueba manual con un contenedor descartable con `docker-init` y un proceso real de `mu-world`. Se fijaron renovaciones cada 10 s y cierre a los 30 s. Tras entrar con un jugador se esperó que la fila indicara uno. Se suspendieron solo los procesos de PostgreSQL del contenedor con `SIGSTOP` y se verificó su estado detenido en `/proc` (15 procesos). El cierre se observó 29,55 s después de verificar la pausa. El plazo ya corría desde la confirmación anterior. Un segundo cliente recibió el aviso y el resultado 7. El jugador avanzó de (178, 116) a (179, 116) mientras la base seguía suspendida.

Se envió `SIGCONT` a los procesos. Desde el pedido de reanudación hasta observar la reapertura en el registro pasaron 476 ms en esta corrida. Al leer el personaje figuraban mapa 0, (179, 116), dirección 7 y versión 1. Se comprobó otro ingreso por TCP. La prueba usó un jugador en movimiento y una cuenta adicional. El tiempo incluye la coordinación del contenedor y la espera por el registro.

### Memoria y posiciones pendientes

La simulación ya conserva la celda actual. Por personaje se sigue la última posición confirmada, su versión y como máximo un intento de resultado incierto. Un movimiento reemplaza la posición en el juego sin agregar otra escritura a una cola. Si el proceso muere durante el corte, se pierde lo que PostgreSQL no alcanzó a confirmar.

Con `std::mem::size_of` en x86-64 se midieron 4 bytes para `CharacterPosition`, 8 para `SaveVersion`, 24 para `PositionSave` y 32 para `Option<PositionSave>`. El conjunto `Checkpoint` ocupa 48 bytes. `Progress` incluye ese conjunto y ocupa 96 bytes. Para 3000 personajes son 288 000 bytes (unos 281 KiB) ya reservados en funcionamiento normal. Quedan fuera las asignaciones de `Arc`, las tareas, las conexiones, las estructuras de la simulación y el costo de los reintentos. Esta cuenta no estima la memoria total del proceso.

**Prueba aislada de 3000 posiciones.** En una base descartable con PostgreSQL 18.7 se prepararon 3000 cuentas con personaje seleccionado y un grupo de cinco conexiones con 5 s de espera. Se lanzaron 3000 tareas concurrentes. Cada una llamó a `recover_position` con la versión aún vigente y a `save_position` con la nueva posición y `AfterSave::KeepPlaying`. Se cronometró desde el comienzo de la ronda hasta la respuesta de cada escritura. Fuera del tiempo medido se verificaron mapa, X, Y, dirección y versión de los 3000 personajes después de cada ronda.

| Ronda | Mediana | Percentil 95 | Percentil 99 | Última confirmación |
|---|---:|---:|---:|---:|
| 1 | 2953 ms | 3752 ms | 3824 ms | 3841 ms |
| 2 | 2704 ms | 3521 ms | 3592 ms | 3606 ms |
| 3 | 2734 ms | 3637 ms | 3714 ms | 3734 ms |

Este ensayo mide las operaciones de `storage` con conexiones sanas y demanda simultánea. El recorrido de cuentas de `mu-world` comprueba una por vez y convive con los guardados periódicos. Más abajo se mide la reapertura de un mundo completo con 3000 clientes tras cortar todas sus conexiones.

### Dos mundos y una misma cuenta

En `cargo test --locked -p mu-world --test behavior -- saves::takeover` se levantan dos procesos de `mu-world` y un cliente de juego sobre una base de prueba común. Cada proceso accede a PostgreSQL por su propio intermediario TCP local. Cortar el paso cierra las conexiones existentes y rechaza las nuevas. El observador de la prueba conserva su acceso directo. Solo en estas pruebas se renueva y se guarda cada segundo, se cierra la admisión a los 2 s y se exigen 5 s de observación continua para considerar vencido a otro mundo.

| Corte | Qué vio el jugador | Qué quedó en PostgreSQL |
|---|---|---|
| Solo A | A aceptó un paso al este. B rechazó el ingreso mientras A estaba vigente. Tras el vencimiento dejó entrar en (178, 116). Al volver, A desconectó a su cliente anterior. | La versión siguió en 0. Un giro posterior en B guardó la dirección 3 y la versión 1. Se perdió el paso sin confirmar de A. |
| A y B | El jugador caminó en A. B recuperó primero el acceso y rechazó el ingreso duplicado con el resultado 3, aunque el anuncio de A ya tenía más de 5 s. | A conservó la sesión y al reabrir figuraban mapa 0, (179, 116), dirección 7 y versión 1. Se conservó el paso. |

### Un minuto sin base con 3000 personajes

En una copia temporal de `df951b8` se ejecutó `mu-world` en modo release con el generador de clientes de `apps/mu-world/tests/load`, PostgreSQL 18.7 y los cinco accesos simultáneos a la base configurados por defecto. Servidor, clientes y base compartían un AMD EPYC 9V74 con cuota de cuatro CPU. Los clientes usaron el transporte ofuscado por la interfaz local y posiciones distribuidas en Lorencia.

El primer ensayo empezó el corte mientras los clientes todavía giraban cada 17 s. Se contaron 2984 respuestas de movimiento en la primera tanda. Al final, 2977 filas coincidieron con la celda al este y la dirección solicitadas. El generador contaba respuestas propias sin cotejar cada destino ni dirección y podía superponer un giro y el paso pese al intervalo de recepción de 100 ms. Con esos datos no se puede atribuir la diferencia al guardado ni asegurar qué movimientos se aceptaron. Se conservó ese resultado y se repitió el corte aislando las acciones.

En la repetición se usó el servidor sin instrumentar. Tras el ingreso de los 3000 clientes se comprobó que todas las versiones eran 0. Se bloquearon los accesos a la base aislada con `ALLOW_CONNECTIONS false` y se desconectaron sus sesiones. Se dejó el proceso de PostgreSQL en marcha. Cada cliente dio un paso al este y después giró a los 10, 20, 30, 40 y 50 s. Se cotejaron la clave, la celda y la dirección de los 18 000 ecos. La admisión se pausó durante el corte.

A los 60 s había **3000 posiciones por guardar**. Desde el pedido de restaurar el acceso se consultaron las filas y el anuncio del mundo con pausas de 25 ms entre lecturas. A los 9,79 s se observaron las 3000 posiciones finales y el mundo abierto tras su cierre. Se verificaron mapa, celda y dirección. La suma de versiones pasó de 0 a 3000. Ningún cliente se desconectó antes de la comprobación. No se perdió ninguna posición final de las 3000. Al detener el servidor después de esa lectura, el generador temporal interpretó el fin de la conexión como un error. Se corrigió el cierre del generador para repetir la prueba.

En la repetición con el cierre corregido se exigieron las seis respuestas en orden por cada cliente, se esperó el fin de cada tarea y se rechazó cualquier desconexión anterior al apagado. Pasaron los 18 000 cotejos, la verificación final de 3000 filas y los 3000 cierres. El registro y las posiciones mostraron la recuperación a los **15,42 s** desde que se pidió restaurar el acceso. Esta vez se ejecutaban en paralelo pruebas del repositorio y se dio menor prioridad al ensayo. Los dos tiempos incluyen la espera hasta la próxima renovación y el trabajo de PostgreSQL. Son observaciones locales con movimientos espaciados. No establecen un límite de recuperación ni predicen la pérdida si se termina el proceso durante el corte.

### Espera del guardado periódico en el mundo completo

Antes del corte del [ensayo de 3000 personajes](#un-minuto-sin-base-con-3000-personajes) se midieron los dos primeros vencimientos de cada personaje. Los ingresos se limitaron a 32 simultáneos. Cada cliente giró al entrar y cada 17 s, recorriendo las direcciones 1 a 7 en orden para que la posición cambiara entre guardados. Se esperaron 152 s después del último ingreso y se verificó que todas las versiones fueran al menos 2. Las entradas se completaron en 27,08 s.

La instrumentación temporal conservó el `due` original de `periodic_saves` y el ordinal del vencimiento en la tarea. Al recibir `SaveResult::Saved` de `write_position` tomó `due.elapsed()` en microsegundos. Se registró una muestra por personaje y vencimiento. Se excluyeron comprobaciones sin escritura, salidas y recuperaciones. El tiempo incluye el despertar de la tarea, la captura de la simulación, la espera de una conexión y la transacción. Se mantuvieron el primer sorteo de 30 a 90 s y el período posterior de 60 s.

| Vencimiento | Confirmaciones | Mediana | Percentil 95 | Percentil 99 | Máximo |
|---|---:|---:|---:|---:|---:|
| Primero | 3000 | 3,473 ms | 8,827 ms | 42,169 ms | 135,620 ms |
| Segundo | 3000 | 3,478 ms | 8,946 ms | 71,968 ms | 131,837 ms |

Los percentiles se calcularon ordenando las muestras y redondeando el rango hacia arriba. Es una corrida local de guardado con giros espaciados y base sana. Para estimar capacidad con movimiento continuo, combate o equipo diferente habría que repetirla con esa carga. La instrumentación quedó fuera del binario de distribución.

### Línea de base antes de piso, tiendas, baúles y comercio

Se ejecutó `mu-world` en modo release a partir de `df1ab83d126cc7e01c643fc506d4b1d16d64f0cb`, con Rust 1.97.1, PostgreSQL 18.7 descartable, cinco conexiones a la base y una cuota compartida de cuatro CPU. Los clientes corrieron en la misma máquina. La latencia se midió entre el pedido de caminar y el eco que coincidió en clave, celda y dirección.

En la carga intensiva se programó un paso cada 400 ms por cliente durante 32 s. El ensayo incluye 20 clientes que no leen y 20 conexiones adicionales que la prueba espera que se rechacen. Para repetir, ejecutar por separado `encrypted_800_in_lorencia` y `encrypted_3000_in_lorencia` con `cargo test --locked --release -p mu-world --test load <caso> -- --ignored --exact --nocapture`, apuntando `DATABASE_URL` a PostgreSQL de prueba en la interfaz local.

| Ingresos | Pasos de lectores | Ecos dentro de 3 s | Mediana de ecos | Percentil 99 de ecos | Desconexiones inesperadas de lectores |
|---:|---:|---:|---:|---:|---:|
| 800 de 800 | 62.373 | 62.373 | 35,67 ms | 118,94 ms | 0 |
| 3000 de 3000 | 237.162 | 70.450 | 1724,33 ms | 2970,31 ms | 0 |

En el caso de 3000, los percentiles excluyen 166.712 pedidos sin eco coincidente observado dentro de los 3 s. La duración de la prueba quedó por debajo del intervalo necesario para observar dos guardados de cada personaje.

En la segunda corrida, cada cliente lector programó un paso cada 17 s, repartido en el tiempo, y permaneció conectado durante 190 s de actividad. El primer guardado siguió entre 30 y 90 s y los siguientes cada 60 s. Se leyó `SUM(save_version)` una vez por segundo desde antes del ingreso. Esos personajes sintéticos solo ejecutaron movimientos. Una copia instrumentada también registró cuánto había pasado desde el vencimiento al volver de una escritura periódica confirmada.

| Ingresos | Ecos / pasos enviados | Percentil 99 de movimiento | Desconexiones inesperadas | Revisiones confirmadas / ventana | Percentil 99 del retraso de guardado | Máximo observado |
|---:|---:|---:|---:|---:|---:|---:|
| 800 de 800 | 8800 / 8800 | 63,35 ms | 0 | 2090 / 198,630 s | 76,84 ms | 184,70 ms |
| 3000 de 3000 | 32.999 / 32.999 | 123,62 ms | 0 | 7857 / 223,409 s | 96,11 ms | 237,43 ms |

Las tasas medias, incluida la admisión, fueron 10,52 y 35,17 guardados confirmados por segundo. Con 3000 hubo 3000 confirmaciones en cada uno de los intervalos de 90 a 150 s y de 150 a 210 s desde el inicio de la observación. Coincidió una compilación de almacenamiento con la primera corrida y una compilación y prueba TCP de otro mundo con la segunda. Se usaron bases distintas. Las trazas y las lecturas de revisiones tuvieron distintos puntos de corte, sin un instante común registrado para cada evento. Las trazas incluyeron 117 y cinco muestras más, respectivamente. Las tasas provienen de las revisiones de PostgreSQL y los percentiles de las muestras de la instrumentación.

Se repitió la carga espaciada en la misma línea de base para medir el apagado. Se comprobó el último eco de cada personaje con los clientes conectados. Después se pidió `quit` a `mu-world` y se midió hasta que salió el proceso. Se cotejaron el mapa, la celda y la dirección del último eco con PostgreSQL. Hubo compilaciones y pruebas en otros entornos del mismo equipo.

| Jugadores | Pasos enviados y cotejados | Tiempo hasta cerrar el proceso | Posiciones durables cotejadas |
|---:|---:|---:|---:|
| 800 | 8799 de 8799 | 2,787 s | 800 |
| 3000 | 32.995 de 32.995 | 9,230 s | 3000 |

Con 800, la suma de revisiones pasó de 2073 justo antes de pedir el cierre a 2873 después. Con 3000 pasó de 8079 a 11.091. Esas diferencias pueden incluir escrituras periódicas que terminan durante el apagado. Queda repetir las mediciones de carga y vaciado con las interacciones nuevas y completar los cortes de la matriz de fallas. [Tarea 18 de la etapa 3](../planes/2026-12-17-etapa-3-items-y-guardado.md#18-medir-las-caídas-y-el-costo)

Con `DATABASE_URL` apuntando a PostgreSQL descartable, ejecutar cada carga por separado. La prueba de dos lectores comprueba los ecos y el guardado final en una corrida corta.

```sh
cargo test --release --locked -p mu-world --test load sparse_save_and_drain_smoke -- --exact --nocapture
cargo test --release --locked -p mu-world --test load encrypted_800_periodic_save_baseline -- --ignored --exact --nocapture
cargo test --release --locked -p mu-world --test load encrypted_3000_periodic_save_baseline -- --ignored --exact --nocapture
```

El diagnóstico de guardado periódico mide cuánto pasó desde el vencimiento hasta que se recibió la confirmación de una escritura, incluidos los reintentos. El máximo observado cubre las escrituras confirmadas durante la corrida. La suma de revisiones en PostgreSQL y los registros de demora se recogen en ventanas independientes.

### Carga de movimiento con las interacciones integradas

En el conjunto preliminar `61daf33`, con piso, NPC, tienda, baúl y comercio integrados, los clientes repitieron la carga de movimiento espaciado. Se pidió `quit` con todos los clientes conectados. Las corridas de lanzamiento usaron PostgreSQL 18.7 descartable en el mismo equipo, compartido con otros trabajos. En ambas corridas entraron todos los jugadores, llegaron todos los ecos y se verificó la última posición de cada personaje después de cerrar el proceso.

| Jugadores | Ecos / pasos | Movimiento p50 / p95 / p99 | Revisiones confirmadas por segundo | Demora máxima observada en guardar | Desconexiones durante carga | Vaciado |
|---|---:|---:|---:|---:|---:|---:|
| 800 | 8.800 / 8.800 | 30 / 98 / 218 ms | 10,11 | 633 ms | 0 | 1,445 s |
| 3000 | 33.000 / 33.000 | 41 / 217 / 412 ms | 34,19 | 797 ms | 0 | 6,969 s |

La tasa de guardado incluye el ingreso de los jugadores. En 800 hubo 2027 revisiones confirmadas en 200,585 s y en 3000 hubo 7924 en 231,747 s. Tres intervalos completos de 30 s con 3000 jugadores registraron 1494, 1496 y 1524 escrituras. Los máximos de demora se calcularon sobre confirmaciones observadas en una ventana independiente. Después de pedir el apagado, se compararon mapa, celda y dirección de los 800 y los 3000 personajes con el último eco. La carga ejecuta movimiento de forma espaciada y deja las ventanas de economía sin actividad.

Sobre la integración `a2cd1bb`, los 800 jugadores entraron y cotejaron 8.800 pasos sin desconexiones inesperadas. Los percentiles p50, p95 y p99 del movimiento fueron 34,60, 200,64 y 478,89 ms. Se observaron 2050 revisiones en 208,571 s (9,829 por segundo), una demora máxima de escritura confirmada de 763,40 ms y un vaciado de 1,726 s. La lectura final cotejó las 800 posiciones.

En la primera corrida de 3000 sobre `a2cd1bb`, entraron los 3000 y coincidieron los ecos de los 32.995 pasos enviados. Quedaron cinco de los 33.000 pasos programados sin enviar. El arnés terminó el proceso al vencer sus 20 s de espera del apagado, frente al plazo de 60 s del servidor. Esa corrida quedó sin una medición de vaciado completo y sin cotejo final de posiciones.

En la repetición sobre el mismo commit, entraron los 3000 y coincidieron los 32.955 pasos enviados, sin desconexiones inesperadas. Los percentiles p50, p95 y p99 de esos pasos fueron 51,26, 280,52 y 628,16 ms. Se observaron 8067 revisiones en 305,945 s (26,368 por segundo), con una demora máxima de escritura confirmada de 1188,25 ms. El pedido de apagado completó en 18,455 s y se cotejaron las 3000 posiciones. Los registros muestran que las conexiones se cerraron en los primeros 0,902 s y que las últimas escrituras de posición y eliminación de sesiones ocurrieron unos 18,2 s después del aviso de apagado. Faltaron 45 pasos programados. El arnés actualizado exige el total previsto y conserva el final del registro si vence su espera de apagado.

La primera corrida con la aserción de carga completa y un intervalo que conserva su fase (`571a57b`) cotejó los 32.973 pasos enviados. Terminó el vaciado en 9,391 s y falló por los 27 envíos programados que faltaban. En esa versión, el fallo de cantidad ocurrió antes del cotejo de las posiciones finales. El arnés ahora admite 3 s para despachar un paso espaciado programado dentro de la ventana y conserva otros 3 s para recibir el eco. La ventana observada es de 193 s. Los 11 pasos siguen programados cada 17 s. El cotejo durable se ejecuta antes de informar si faltaron envíos.

Con el margen de despacho en `76d7335`, entraron los 3000 jugadores y el generador envió los 33.000 pasos previstos. Hubo 32.922 ecos coincidentes dentro de 3 s y cero desconexiones inesperadas. El p99 de los ecos medidos fue 2440,56 ms. Se observaron 8299 revisiones en 255,337 s (32,502 por segundo), con una demora máxima de escritura confirmada de 3365,90 ms. El vaciado tardó 5,327 s. La aserción del arnés falló por los 78 ecos que quedaron fuera de la comprobación.

En una lectura aparte de la base descartable después del cierre, se cotejó el estado esperado tras los 11 pasos programados a partir del terreno y las celdas iniciales de la prueba. Coincidieron el mapa, la celda y la orientación de los 3000 personajes. No quedaron sesiones ni mundos abiertos. Ese cotejo comprueba la posición final persistida. Los 78 pasos sin eco a tiempo siguen fuera de la muestra de latencias.

Con 800 jugadores en el mismo commit, coincidieron los 8.800 pasos programados, sin desconexiones inesperadas. Los percentiles p50, p95 y p99 fueron 29,65, 54,00 y 108,78 ms. Se observaron 2043 revisiones en 208,470 s (9,800 por segundo), con una demora máxima de escritura confirmada de 376,53 ms. El vaciado tardó 1,805 s y el cotejo automático confirmó las 800 posiciones finales.

Se repitió la carga con 3000 jugadores en `76d7335`, sin otras compilaciones o suites del proyecto en paralelo en ese entorno. Se cotejaron los 33.000 pasos programados y las 3000 posiciones finales. No hubo desconexiones inesperadas. Los percentiles p50, p95 y p99 fueron 36,17, 112,59 y 287,50 ms. Se observaron 8114 revisiones en 231,510 s (35,048 por segundo). Cuatro ventanas completas de 30 s registraron 1513, 1487, 1513 y 1488 revisiones. La demora máxima observada de escritura confirmada fue 602,65 ms, con p99 de 313,43 ms. El proceso cerró en 5,183 s desde el pedido de vaciado. Cada corrida mide movimiento espaciado y guardado en el entorno de prueba.

### Espacio de historial y recibos en una tienda

Con el servidor de tienda en `4b19580` y PostgreSQL 18.7 descartable, un cliente de prueba alternó 250 compras y 250 ventas de Kris. Cada compra debitó 240 Zen y la venta acreditó 81. Las 500 operaciones confirmadas dejaron 500 entradas de historial y 500 recibos. El saldo pasó de 100.000.000 a 99.960.250 Zen y la mochila quedó sin ítems de la prueba. [Tarea 15](https://github.com/GenmuOnline/mu-server/pull/132)

Se usó `pg_total_relation_size` después de cargar la cuenta y el inventario de prueba, y de nuevo después de confirmar todas las operaciones.

| Tabla | Antes | Después | Crecimiento |
|---|---:|---:|---:|
| `item_history_entries` | 32.768 B | 221.184 B | 188.416 B |
| `applied_operations` | 16.384 B | 196.608 B | 180.224 B |
| Total | 49.152 B | 417.792 B | 368.640 B |

El total incluye los índices. En esta muestra representa 737,28 bytes por operación. Con un ritmo hipotético de 10 operaciones por segundo, serían aproximadamente 607,5 MiB por día para esas dos tablas. La muestra empezó con las tablas vacías y el tamaño creció en bloques de PostgreSQL. La mezcla con piso, baúl y comercio se midió después, en la [repetición del cierre](#repetición-de-las-mediciones-sobre-a7eb64b).

### Repetición de las mediciones sobre `a7eb64b`

2026-12-22, sobre `main` en `a7eb64b` (con la limpieza del historial del #151). El #129 pedía repetir estas mediciones después del rebase. Se repitieron las cuatro que faltaban: carga con 800 y 3000 jugadores, crecimiento del historial con piso, baúl y comercio, costo de la limpieza con muchas filas y un reinicio real de PostgreSQL con el mundo andando.

**Máquina.** Contenedor en la nube con 4 vCPU Intel Xeon a 2,10 GHz y 15 GB de memoria, Rust en modo `release`, PostgreSQL 18.7 de conda-forge con la configuración por defecto (`fsync` y `synchronous_commit` activos, `max_connections = 300`) en el mismo equipo. Servidor, generador de clientes y base comparten esas cuatro CPU. Es parecida a la de las corridas anteriores (4 vCPU y 2,3 GHz en la etapa 2, cuatro CPU de cuota en Codex Cloud en la etapa 3), pero no es la misma: los números sirven para comparar el orden de magnitud, no para promediar con los anteriores. Una corrida por caso. Los comandos son los de [la carga](#carga-de-movimiento-con-las-interacciones-integradas) y el reinicio y la limpieza se midieron con pruebas descartables, que no están en el repositorio.

#### Carga con 800 y 3000 jugadores

Con `encrypted_800_periodic_save_baseline` y `encrypted_3000_periodic_save_baseline`, movimiento espaciado y guardado periódico de 60 s. Entraron todos, coincidieron todos los ecos, no hubo desconexiones y se cotejaron las posiciones finales de todos los personajes.

| Jugadores | Pasos / ecos | Movimiento p50 / p95 / p99 / máx | Guardados confirmados por segundo | Demora hasta confirmar p50 / p99 / máx | Vaciado | Hilo del mundo | Memoria del mundo |
|---|---:|---|---:|---|---:|---:|---:|
| 800 | 8800 / 8800 | 27,5 / 50,1 / 52,0 / 54,1 ms | 10,23 | 3,75 / 7,19 / 26,35 ms | 0,340 s | 1,07 % de un núcleo | 339 MiB |
| 3000 | 33.000 / 33.000 | 33,9 / 57,2 / 61,5 / 71,7 ms | 36,73 | 3,64 / 17,37 / 40,95 ms | 1,493 s | 6,51 % de un núcleo | 962 MiB |

Con 3000, los guardados confirmados por intervalo de 30 s fueron 1493, 1507, 1493 y 1507, y las 7978 revisiones tardaron 217 s. Ingreso con login cifrado hasta el resultado: p50 202 ms con 800 y 231 ms con 3000 (p99 372 y 443 ms). Frente a la última corrida de 3000 anterior (`76d7335`: p99 de movimiento 287,50 ms, demora máxima de guardado 602,65 ms, vaciado 5,2 s) esta salió mejor en latencia, demora de guardado y vaciado, y igual en guardados por segundo (35,0 antes, 36,7 ahora). Las máquinas no son las mismas, así que no se atribuye a un cambio del código. 3000 jugadores entraron en esta máquina; no hubo que estimar.

#### Crecimiento del historial con piso, baúl y comercio

Con el mundo real y un cliente por operación, sobre `a7eb64b`. Cada operación confirmada deja una entrada de historial y un recibo. Se sumó `pg_total_relation_size` de `item_history_entries` y `applied_operations` antes y después, con los índices. El tamaño crece en páginas de 8 KiB y las tablas empezaron vacías (48 KiB): con tan pocas filas el error por página puede ser de varias decenas de bytes por operación.

| Operación | Cuántas | Entradas / recibos | Crecimiento total | Por operación |
|---|---:|---|---:|---:|
| Piso: tirar y levantar el mismo ítem | 300 | 300 / 300 | 229.376 B | 764 B |
| Baúl: depositar y retirar el mismo ítem | 150 | 150 / 150 | 147.456 B | 983 B |
| Comercio: un ítem pasa de un jugador a otro | 150 | 150 / 150 | 163.840 B | 1092 B |
| Tienda (medida el 2026-12-17) | 500 | 500 / 500 | 368.640 B | 737 B |

Son 737 a 1092 bytes por operación según el tipo. Con un ritmo hipotético de una operación por segundo sostenida, son entre 61 y 90 MiB por día y entre 1,8 y 2,6 GiB por 30 días de retención. Ese ritmo es hipotético; el real se sabrá al abrir. No se midieron operaciones con muchas opciones ni la compra de varios ítems en un recibo.

#### Costo de la limpieza del historial

Con `Database::purge_item_history_step` (el del #151), lotes de 1000 filas y sin pausa entre lotes (en `mu-login` el valor por defecto es 100 ms), una pasada completa sobre tablas de 100 mil, 1 millón y 5 millones de entradas, cada una con su recibo. Las edades bajan de 400 a 0 días siguiendo el orden de `id` y el 10 % de las entradas pertenece a 320 ítems vivos, así que cerca del 92 % vence. Las filas de la prueba son más angostas que las reales (sin comando en el recibo). Mientras corría la pasada, otra conexión hacía en bucle una transacción corta (una actualización de `characters`, un recibo y una entrada). No es `save_position`, pero compite por los mismos discos y bloqueos.

| Filas por tabla | Borradas (entradas + recibos) | Lotes | Pasada completa | Lote p50 / p99 / máx | Escritura concurrente p50 / p99 / máx | Misma escritura sin limpieza p50 / p99 / máx |
|---:|---:|---:|---:|---|---|---|
| 100.000 | 185.000 | 186 | 2,5 s | 11,9 / 30,6 / 30,9 ms | 2,1 / 4,3 / 17,3 ms | 1,2 / 2,3 / 3,8 ms |
| 1.000.000 | 1.850.002 | 1852 | 61,1 s | 22,7 / 84,7 / 102,8 ms | 2,0 / 5,1 / 58,4 ms | 1,0 / 3,7 / 4,1 ms |
| 5.000.000 | 9.250.240 | 9252 | 856,1 s | 43,7 / 301,1 / 590,0 ms | 2,1 / 4,6 / 151,6 ms | 1,1 / 2,9 / 4,9 ms |

- La pasada **no frenó las escrituras**: la mediana subió de 1 ms a 2 ms y el p99 quedó en 4 a 5 ms. El peor caso fue una escritura de 151,6 ms con 5 millones de filas.
- **El costo no es lineal.** Con cinco veces más filas la pasada tardó 14 veces más y el lote mediano se duplicó. Con la pausa de 100 ms, la pasada de 5 millones suma otros 925 s (unos 30 min). Es la pasada que se hace una sola vez, al activar la limpieza sobre un historial viejo. Después cada pasada diaria solo borra el último día (la segunda pasada seguida tardó 10, 30 y 76 ms y no borró casi nada).
- Con estos números, **no hace falta un índice por fecha** (lectura mía). Un cambio de esquema solo se justificaría si se quisiera acortar esa primera pasada.
- No se midió el espacio que dejan las filas borradas (la prueba descarta la base) ni el volumen de WAL.

#### Reinicio real de PostgreSQL con el mundo andando

Se repitió la carga de guardado periódico y, a los 70 s de su ventana, se reinició PostgreSQL con `pg_ctl restart`. Los clientes seguían conectados y caminando; se vigiló la suma de revisiones cada segundo.

| Caso | Parada y arranque (`pg_ctl`) | Revisiones por segundo después | Desconexiones | Ecos | Demora de guardado p99 / máx (sin reinicio) | Posiciones finales |
|---|---:|---|---:|---|---|---|
| 800 jugadores, `-m fast` | 0,235 s | siguieron: de +8 a +21 por segundo | 0 | 8800 / 8800 | 8,12 / 47,63 ms (7,19 / 26,35 ms) | 800 de 800 |
| 3000 jugadores, `-m immediate` (corte sin apagado limpio, recuperación del registro de escrituras) | 0,324 s | siguieron: +63, +51 y +32 en los tres primeros segundos | 0 | 33.000 / 33.000 | 17,02 / 337,35 ms (17,37 / 40,95 ms) | 3000 de 3000 |

En el registro de PostgreSQL consta el pedido de parada, la terminación de las conexiones y, en el caso inmediato, la recuperación (0,05 s de redo). El mundo reabrió sus conexiones solo y ningún cliente se desconectó. **Alcance:** la base de la prueba es chica y el reinicio dura menos de medio segundo. No se corrió con una caída larga: ese caso lo cubre el [minuto sin base con 3000 personajes](#un-minuto-sin-base-con-3000-personajes). No se leyeron los registros del mundo durante el reinicio.

### Cuánto conservan otros servidores el historial de ítems

Revisión del 2026-12-21, para fijar los días del [historial](../caidas-y-respaldos.md#8-poder-reparar-a-mano). Leído en el código de cada proyecto en la revisión del enlace. «No se encontró que la borre» significa que su código no tiene ese borrado.

| Proyecto | Dónde anota los movimientos de ítems | Cuánto lo conserva |
|---|---|---|
| OpenMU `45f0e43` | Sin tabla. Una línea en el registro de texto, por ejemplo [al tirar](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/PlayerActions/Items/DropItemAction.cs#L121) | [Un archivo por día, que se corta a los 4 MiB, y solo los últimos 48](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/Startup/appsettings.json#L26-L36). Es un tope por [cantidad de archivos](https://github.com/serilog/serilog/blob/main/src/Serilog.Sinks.File/README.md#rolling-policies), no por días |
| AzerothCore `79f6c35` | [`log_money`](https://github.com/azerothcore/azerothcore-wotlk/blob/79f6c35656c522201b538c6f7e8a286e8a412654/src/server/game/Handlers/TradeHandler.cpp#L632-L642): solo el oro, desde 10 monedas de oro, en comercio, correo, banco del gremio y subasta. Aparte, [`recovery_item`](https://github.com/azerothcore/azerothcore-wotlk/blob/79f6c35656c522201b538c6f7e8a286e8a412654/src/server/apps/worldserver/worldserver.conf.dist#L2852) para ítems borrados o vendidos, apagado por defecto | `log_money`: no se encontró que la borre. `recovery_item`: [nunca por defecto, 30 días como valor de ejemplo](https://github.com/azerothcore/azerothcore-wotlk/blob/79f6c35656c522201b538c6f7e8a286e8a412654/src/server/apps/worldserver/worldserver.conf.dist#L2898-L2904) |
| VMaNGOS `6ac8a74` | [`logs_trade` y `logs_transactions`](https://github.com/vmangos/core/blob/6ac8a74f11dbb246c2a2a53d67ebc37ea56b129e/src/game/World.cpp#L3124-L3158), en una base aparte y [apagadas por defecto](https://github.com/vmangos/core/blob/6ac8a74f11dbb246c2a2a53d67ebc37ea56b129e/src/mangosd/mangosd.conf.dist.in#L891-L892). También un archivo `Trades.log` | No se encontró que las borre |
| rAthena `1c33058` | [`picklog`](https://github.com/rathena/rathena/blob/1c3305835acb7387463b9e1395c2b58082bc8a1b/conf/log_athena.conf#L44-L74): por defecto, todos los movimientos de todos los ítems | No se encontró que la borre. Deja [filtrar qué se anota](https://github.com/rathena/rathena/blob/1c3305835acb7387463b9e1395c2b58082bc8a1b/conf/log_athena.conf#L49-L84) |
| L2J Server `abfde04` | [Un archivo](https://bitbucket.org/l2jserver/l2j-server-game/src/abfde0490ac52a2106e884b7242c0276c44cdf76/src/main/resources/log4j2.xml#lines-42:48), [apagado por defecto](https://bitbucket.org/l2jserver/l2j-server-game/src/abfde0490ac52a2106e884b7242c0276c44cdf76/src/main/resources/config/general.properties#lines-121) | Corta el archivo a los 100 MB. No tiene regla para borrar los anteriores |
| TrinityCore `0019b10` y CMaNGOS `3d7766e` | No se encontró una tabla de movimientos de ítems | |

Dónde sí borran por antigüedad, en otras tablas:

| Plazo | Qué | Quiénes |
|---|---|---|
| 14 días | La tabla `logs`, el registro general en la base. Se limpia cada 10 minutos | [AzerothCore](https://github.com/azerothcore/azerothcore-wotlk/blob/79f6c35656c522201b538c6f7e8a286e8a412654/src/server/apps/worldserver/worldserver.conf.dist#L614-L629) y [TrinityCore](https://github.com/TrinityCore/TrinityCore/blob/0019b10a14ec14dba1517db044893c8422f61b8c/src/server/worldserver/worldserver.conf.dist#L471-L486) |
| 30 días | Personajes borrados | [AzerothCore](https://github.com/azerothcore/azerothcore-wotlk/blob/79f6c35656c522201b538c6f7e8a286e8a412654/src/server/apps/worldserver/worldserver.conf.dist#L1992), [TrinityCore](https://github.com/TrinityCore/TrinityCore/blob/0019b10a14ec14dba1517db044893c8422f61b8c/src/server/worldserver/worldserver.conf.dist#L3269), [CMaNGOS](https://github.com/cmangos/mangos-wotlk/blob/3d7766e20d9758472590646126d3b7a1fe727245/src/mangosd/mangosd.conf.dist.in#L2007) y [VMaNGOS](https://github.com/vmangos/core/blob/6ac8a74f11dbb246c2a2a53d67ebc37ea56b129e/src/mangosd/mangosd.conf.dist.in#L3123) |
| 30 días y 1000 MB | El archivo de paquetes de las cuentas en observación | [OpenMU](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/Network/Analyzer/Archive/NetworkObservationOptions.cs#L24-L37) |
| Las últimas 25 entradas | El registro del banco de cada gremio | [AzerothCore](https://github.com/azerothcore/azerothcore-wotlk/blob/79f6c35656c522201b538c6f7e8a286e8a412654/src/server/apps/worldserver/worldserver.conf.dist#L3752-L3759) y [TrinityCore](https://github.com/TrinityCore/TrinityCore/blob/0019b10a14ec14dba1517db044893c8422f61b8c/src/server/worldserver/worldserver.conf.dist#L1214) |

En los plazos por antigüedad, 0 significa no borrar. No hay una regla común de días para un historial de ítems: quien lo guarda en la base lo deja crecer, y limpiarlo queda en manos del operador.

### Reinicio de PostgreSQL durante una salida

En `4b19580` se detuvo PostgreSQL 18.7 y se lo inició con el mismo contenedor y volumen desechables. Antes del corte, la posición confirmada era mapa 0, celda (179, 116) y dirección 7. Con el proceso PostgreSQL detenido, el mundo devolvió el eco de movimiento hasta (180, 116), dejó la salida pendiente y respondió a un nuevo ingreso que la base no estaba disponible.

Desde el inicio de PostgreSQL hasta observar el guardado final pasaron 2,915 s. PostgreSQL confirmó la celda (180, 116), dirección 7, revisión 2 y cero sesiones antes de que el personaje volviera a entrar. El reingreso conservó esa posición y revisión. La misma prueba en una compilación de lanzamiento sin las características por defecto pasó en otra corrida, con un tiempo observado de 1,512 s.

### Cortes durante transferencias

Las pruebas cortan el proceso descartable de `mu-world` y comparan la base y el cliente al reiniciar.

- **Tienda.** Se corta una compra antes de escribir, con las escrituras ejecutadas dentro de la transacción y después de confirmar. En el segundo corte, el proceso que espera insertar el recibo ya tiene los bloqueos de escritura de ítems, Zen e historial. Antes de confirmar se conservan el saldo y la mochila originales. Después persisten el UUID de la compra, el débito y el mismo recibo.
- **Piso.** Se corta antes y después de tirar y levantar. Se verifica el único dueño de cada ítem que sobrevivió, la limpieza de la corrida anterior y la relación entre los UUID de los recibos y el historial.
- **Baúl.** Se corta antes de confirmar un depósito y después de confirmar un retiro, tanto para un ítem con opciones como para Zen. Se comprueban los objetos, el saldo del personaje, el baúl extra seleccionado, la tarifa de retiro y el aislamiento del baúl principal.
- **Comercio.** Se corta antes y después de confirmar un intercambio. Se cotejan los dos inventarios, opciones, saldos, historial y recibo al volver a entrar.

También se detuvo y arrancó PostgreSQL durante un comercio sobre `8fc0eb7`, con y sin las características por defecto. Antes de detener la base, la escritura del recibo esperaba mientras la transacción tenía los bloqueos de escritura de ambas partes. Con el mismo volumen al volver la base, los dos personajes conservaron ítems, opciones y Zen originales. Se comprobó la ausencia de un recibo e historial de transferencia antes del reingreso y de nuevo después de reiniciar el mundo.

La prueba de consumo y entrega usa una operación de inventario con un material, un resultado y un débito de Zen. Se termina su backend descartable de PostgreSQL mientras espera grabar el recibo, después de tomar los bloqueos de escritura. El material y el Zen siguen en su estado original, sin recibo ni historial de la operación. Un reintento con el mismo identificador completa el consumo y la entrega una sola vez. Se termina la nueva conexión después de recibir la confirmación y se recuperan el UUID del objeto, sus opciones, el saldo y el historial asociado al mismo recibo. La prueba ejercita la transacción de almacenamiento. La mezcla jugable queda en la etapa 5.

En los cortes posteriores a confirmar, la prueba deja sin leer las respuestas del mundo. Pueden haber quedado en la memoria del socket. Las comprobaciones de PostgreSQL y del reingreso indican qué quedó guardado.

### Pruebas por fila de la matriz

| Caso de etapa 3 | Prueba o registro | Qué se cotejó |
|---|---|---|
| `SIGTERM` durante el movimiento | `saves::recovery::sigterm_saves_both_the_retained_character_and_the_one_still_online` y las corridas de vaciado con `quit` de esta evidencia | Se verificó la posición del personaje conectado y del que estaba en reserva. Las corridas de carga cotejaron mapa, celda y dirección de cada lector tras el cierre. |
| `SIGKILL` durante el movimiento | `saves::shutdown::killing_before_the_first_save_restores_the_entry_position` y `killing_after_a_periodic_save_restores_the_last_committed_cell_and_facing` | El reingreso leyó la última posición confirmada antes o después del primer guardado, según el caso. |
| Parada de PostgreSQL durante una salida | [Reinicio de PostgreSQL durante una salida](#reinicio-de-postgresql-durante-una-salida) y `saves::recovery::a_failed_logout_saves_after_the_database_recovers_without_another_login` | Durante la parada se rechazó el ingreso. Al volver la base, se guardó la última posición del jugador y se liberó la sesión. |
| Corte del proceso durante una compra, un traslado al baúl, un comercio o una transferencia de piso | `crashes::shop_process_cut_*`, `crashes::vault::vault_*_process_cut_*`, `crashes::trade_cut_*` y `crashes::ground_cut_*` | Los cortes cubren antes y después de confirmar según el detalle anterior. Se cotejaron identidad, propietario, opciones, saldos e historial que aplicaban en cada caso. |
| Consumo y entrega de una mezcla | `backend_cut_before_receipt_rolls_back_consumption_creation_and_zen` en las pruebas de inventario de `storage` | Se verificó la transacción de prueba al terminar su backend PostgreSQL, con recuperación y reintento. El corte del mundo durante una mezcla jugable queda para la etapa 5. |
| Reinicio de PostgreSQL durante un comercio | [Reinicio y comprobación durante transferencias](#cortes-durante-transferencias) y la barrera de `crashes::trade_cut_before_commit_restores_both_participants` | En el reinicio dedicado, ambos lados conservaron sus estados anteriores y la operación quedó sin historial ni recibo. |
| Caída con objetos todavía en el piso | `crashes::restarting_one_world_preserves_another_worlds_ground_item`, `picked_up_items_survive_restart_while_confirmed_ground_is_cleaned` y `cleanup_waiting_for_a_replacement_keeps_both_runs_items` | Dos mundos comparten la base y cada uno tiene un ítem confirmado en el piso. Se reinicia solo el primero tras `SIGKILL`. La nueva corrida limpia su propio piso con historial. El otro cliente sigue conectado, conserva el UUID del ítem y puede recogerlo. Una limpieza anterior pierde la autorización si el dueño cambió. |

Los resultados corresponden a [las pruebas de apagado](../../../apps/mu-world/tests/behavior/saves/shutdown.rs), [la recuperación de posiciones](../../../apps/mu-world/tests/behavior/saves/recovery.rs), [los cortes del mundo](../../../apps/mu-world/tests/behavior/crashes.rs), [la recuperación de baúl](../../../apps/mu-world/tests/behavior/crashes/vault.rs), [el consumo y entrega](../../../crates/storage/src/sessions/tests/inventory.rs) y [el aislamiento del piso por mundo](../../../crates/storage/src/sessions/tests/ground.rs).

El repack 1.02i revisado y el código base de OpenMU aceptan la celda transitable solicitada en el mapa actual. MuRet elige la celda bajo el cursor. En `mu-world`, levantar un objeto exige distancia de dos celdas por eje. La validación de una distancia adicional para tirar queda como decisión de juego. [Caída en OpenMU](https://github.com/MUnique/OpenMU/blob/52148fc5377bf86b517d0bb6c9fd38a715d6b626/src/GameLogic/PlayerActions/Items/DropItemAction.cs#L23-L31)

En [#130](https://github.com/GenmuOnline/mu-server/pull/130), el vencimiento de las caídas de jugadores se configura por mundo con `[world].ground_item_lifetime_seconds`. El ejemplo y las configuraciones anteriores usan 120 segundos, como un [objeto común del repack](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/MapItem.cpp#L109-L139). La simulación usa el mismo vencimiento para cerrar nuevas recogidas y solicitar la destrucción. Si una recogida reservó el ítem antes, puede confirmar después. Las tres pruebas TCP observaron la desaparición con el mundo activo, la recogida reservada que cruzó el vencimiento con un bloqueo real de la fila, y la recogida rechazada cuando el vencimiento reservó primero. Se verificaron el UUID, el dueño, el resultado y el historial en PostgreSQL. Pasaron 19 casos de piso con la configuración normal y 18 sin obfuscación en `5571c41`.

### Anillos del guerrero

La tabla base identifica el ítem 13,20 como Wizard’s Ring. El [nombre que muestra el cliente](https://github.com/EmaNLJN/mu-online-reverse-lab/blob/9f83b4c7/analysis/mainexe/functions/ghidra/handlers/005b1c70_FUN_005b1c70.c#L130-L145) cambia con el nivel. El servidor codifica 436 y el cliente 6676. Las entradas 922 y 928 de Text.bmd dicen «Anel de Guerreiro». Se verificaron [los textos y los umbrales](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/005b2aa0_FUN_005b2aa0.asm#L2488-L2545) y [el intento de tirar](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/005d8d50_FUN_005d8d50.asm#L7237-L7336) en las dos imágenes de main.exe. Los niveles fijos 1 y 2 corresponden a 40 y 80 respectivamente. La [regla de equipamiento](https://github.com/EmaNLJN/MyDLL-Research/blob/56a39acd/clean-mydll/src/game/items/item_rules.cpp#L63-L91) fija 94 para ambos dedos.

En el backup MuOnline.bak del laboratorio, dos inventarios de 760 bytes contienen la variante 80 en los lugares 10 y 11. Los cuatro registros tienen durabilidad 32. No se identificó la variante 40 entre los inventarios leídos. Su durabilidad 31 es la esperada con la base 30 de la VM y un nivel. No se identificó la entrega o el premio original. El [alta del DataServer](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/dataserver/src/reconstructed/mfc-vc6/ds_handlers.cpp#L842-L899) solo completa las dos primeras casillas.

Para las entregas opcionales se comparó el [filtro de clase y la casilla de OpenMU](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/Persistence/Initialization/PlugIns/CharacterCreated/AddInitialItemPlugInBase.cs#L42-L64) con el equipo base más los objetos adicionales por cantidad de [TrinityCore 3.3.5](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/game/Entities/Player/Player.cpp#L498-L535) y [AzerothCore](https://github.com/azerothcore/azerothcore-wotlk/blob/ff8fb08e16fbf4eb858d8f07cf6082bff80be9a4/src/server/game/Entities/Player/Player.cpp#L640-L677). En mu-world se eligen las clases por nombre y se valida la grilla completa antes de publicar la configuración. El operador puede elegir lugares fijos o dejar que se busque espacio en la mochila.

### NPC estacionarios y ventanas

Las cuatro posiciones son ejemplos configurables, no una reproducción completa de un servidor: Lorencia tienda 251 en (116,141), dirección 3, y baúl 240 en (147,145), dirección 1; Noria tienda 242 en (173,125), dirección 1, y baúl 240 en (172,96), dirección 3. Proceden de [MonsterSetBase.txt](https://github.com/EmaNLJN/mu-online-reverse-lab/blob/9f83b4c7/analysis/mydll/evidence/new-packages/server-extracted/Muserver%201.2i%202020/Muserver/data/MonsterSetBase.txt), líneas 15–16, 21, 24 y 36–38. Las dos tiendas coinciden con la [configuración de la VM](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/client-research/mu-golden/servidor-en-uso-vm2003/MonsterSetBase.txt), líneas 227, 229, 267 y 268, que no contiene clase 240. Dos observaciones del servidor original [confirman la tienda de Lorencia](https://github.com/EmaNLJN/MyDLL-Research/blob/56a39acd/docs/movement-npc-shops-fix.md#L249-L277). Las cuatro celdas son transitables en los terrenos del repositorio (`configured_npcs_are_on_walkable_cells_on_both_maps`).

El GS reconstruido `user.cpp:10996–11010` y MuRet `Protocol/Actors/Viewport.cpp:143–165`, `Monsters/In/MonsterViewport.cpp:118–132` describen `C2 13` y el bit de aparición; las listas de `gameserver-wire.json:27,41,49` tienen el bit apagado. `protocol.cpp:2914–3017,8775–8789` sustenta el alcance de cinco por eje, la ventana única y `30`, `31` y `82`; el cierre al admitir movimiento se apoya además en `protocol.cpp:6245–6267,6427–6441` y MuRet `Movement/GameMovement.cpp:92–94,285–293`. El servidor difiere la apertura del baúl hasta disponer de la lectura real. No se ha verificado un paquete para cerrar una ventana desde el servidor: al invalidar una interacción se rechazan acciones posteriores, y queda pendiente observar el estado visual en Windows. La apertura de tienda por TCP no verifica stock ni interfaz visual; quedan para las tareas 15 y 19.

### Zen del baúl (`81`)

La lectura estática de `main.exe` 1.02i muestra tres sitios que arman el mismo pedido, `C1 08 81 <modo> <monto:4 LE>`, con el XOR32 solo sobre los bytes 3 a 7 y el envío directo por `send`, cuyo slot de IAT `0x6B8588` FoxAnti hooquea sin alterar este paquete. El diálogo del baúl los manda inline en `0x627316–0x6276b3` (depósito, modo 0) y `0x627c46–0x627fc5` (retiro, modo 1). Con el baúl bloqueado guarda el retiro pendiente en `0x627be5–0x627c41` y lo manda después `0x4e6f80`, a la que llama el manejador de `83` desde `0x4e478e`. En el C descompilado de `0x4e6f80` no se ve cómo se guarda el modo: Ghidra omitió `MOV [EAX],CL` en `0x4e704a` y solo aparece en el ensamblador. MuRet coincide: `Client/src/game/Protocol/Npc/NpcWindows.cpp:197–200` escribe con `Xor32C1` y `Client/src/Scenes/NpcWindowSteps.cpp:630–672` describe los dos envíos del diálogo y la espera del PIN.

En el GameServer descompilado, `FUN_00414170` despacha `81` sin pasar por `FUN_00414110`, el control que desconecta si un opcode de su lista llegó sin cifrar. Por eso el switch nativo admite el pedido en C1 y en C3. `FUN_00422cd0` lee el modo en el byte 3 (0 deposita y 1 retira) y el monto en los bytes 4 a 7, y rechaza con `FUN_004231e0(índice, 0, 0, 0)`. Esa función arma `C1 0C 81` con `FUN_0044d820` y lo manda con `FUN_00440230`, que solo cifra C3 y C4. El lector de MuRet admite `C1` y `C3` en `NpcWindows.cpp:133–147`. Con el relay que MyDll instala (`DAT_07312f28`, `PTR_07312f34`) el switch nativo no corre y su destino es desconocido; lo anterior vale para el binario sin ese relay.

El perfil `custom-1.02.09` reconoce solo el pedido C1 que construye el cliente; un `81` en C3 se ignora sin respuesta. Es una [diferencia deliberada](../../differences.md). La respuesta de `mu-world` es C1, igual que la del GameServer. El GameServer manda también el estado del PIN (`83`) como `C1 04 83` en claro (`FUN_004233a0`); el perfil lo manda en C3, registrado asimismo en diferencias.

Los bytes deducidos para el depósito de 50 Zen son `C1 08 81 08 86 34 AB D8` y los del retiro de 20 Zen son `C1 08 81 09 A1 13 8C FF`.

**Ensayo del operador, 2026-12-21.** Entre las 02:33 y las 02:34 (UTC−3) el operador jugó con el cliente original, conectado desde otra máquina de la red local, contra un `mu-world` con este arreglo y la configuración base. Comunicó que los depósitos y los retiros funcionaban. Los siete recibos de tipo `vault` de `applied_operations` registran estas operaciones, todas aplicadas; los saldos están en Zen.

| Hora | Operación | Zen llevado | Zen en el baúl | Comisión |
|---|---|---|---|---|
| 02:33:03 | Depositar 100 | 325 → 225 | 0 → 100 | 0 |
| 02:33:34 | Depositar un Small Axe | 225 | 100 | 0 |
| 02:33:51 | Retirar 100 | 225 → 323 | 100 → 0 | 2 |
| 02:34:18 | Retirar el Small Axe | 323 → 321 | 0 | 2 |
| 02:34:34 | Depositar el Small Axe | 321 | 0 | 0 |
| 02:34:39 | Depositar 200 | 321 → 121 | 0 → 200 | 0 |
| 02:34:44 | Retirar 200 | 121 → 320 | 200 → 0 | 1 |

Los depósitos no cobraron comisión y los tres retiros descontaron 5 Zen en total: la suma de ambos saldos pasó de 325 a 320. El operador confirmó que puso y quitó el PIN con el teclado durante el ensayo. Con nivel 1, la regla por defecto cobra 2 con PIN y 1 sin PIN (`crates/game/src/vault.rs`), que es lo que muestran los recibos.

**Pendiente.** El intercambio sigue sin captura. No se comprobó si `main.exe` acepta también una respuesta C3. No quedaron registrados la versión del ejecutable del cliente, su SHA-256 ni su sistema. Falta el recorrido con dos clientes originales en Windows de la [prueba manual](etapa-3-windows.md#recorrido-visual-y-persistencia). El ensayo usó la comisión por defecto: no cubre una tarifa fija ni una regla de MUna.

### Avisos del retiro (`0x645`, `0x646`)

En `analysis/gameserver/decompile-all/00422cd0.c`, el GameServer rechaza un retiro de Zen con el baúl bloqueado mediante `FUN_004231e0(índice, 0, 0, 0)` y luego envía `CMsg::Get(0x646)`. Si después de mover el monto ni el Zen llevado ni el del baúl pueden pagar la comisión y quedar por encima de cero, revierte los saldos, manda la misma respuesta de rechazo y luego el mensaje `0x645`, con la comisión en `%d` (`wsprintfA`).

El dueño indicó el 2026-12-21, en la conversación de trabajo, que el cliente original abre el diálogo de retiro de Zen aunque el baúl muestre cero, por lo que el jugador puede enviar al servidor un pedido que supere el saldo del baúl. Es una declaración del dueño; no hay una captura de ese caso. Solo las pruebas TCP verificaron la respuesta de `mu-world`: con la fórmula por defecto, la tarifa fija o MUna, rechaza ese pedido sin aviso, como lo hace el GameServer reconstruido antes de calcular la comisión.

En `analysis/gameserver/decompile-all/0041a6f0.c:95–135`, un retiro de ítem del baúl a la mochila en esas condiciones recibe primero el resultado `0xFF` (`FUN_0041a670`) y después el aviso correspondiente. Esa función comprueba primero la comisión y luego el bloqueo, antes de validar el movimiento; `mu-world` decide el bloqueo en el hilo del mundo antes de leer PostgreSQL y valida el movimiento antes de calcular la comisión. Los dos caminos del GameServer llaman a `FUN_00416430(texto, índice, 1)`, que arma un aviso `0x0D` de tipo 1 con el texto desde el byte 4. En el repack, el hook de envío de MyDll (`MyDllTranslateNotice`, `0x10007e8d`) inserta nueve bytes en cero antes del texto de los avisos `0x0D`, por lo que `main.exe` lee el texto completo desde el byte 13 y `mu-world` envía directamente los mismos bytes con `Notice` en ese [formato de cable](gameserver.md#0d-el-aviso-del-servidor--cable). Fuentes: [reconstrucción de `MyDllTranslateNotice`](https://github.com/EmaNLJN/MyDLL-Research/blob/main/clean-mydll/src/game/chat/notices.cpp) y [tamaño del relleno](https://github.com/EmaNLJN/MyDLL-Research/blob/main/clean-mydll/src/wire/packet_layout.h#L143).

Se decodificaron las dos entradas de `analysis/mydll/evidence/new-packages/server-extracted/Muserver 1.2i 2020/Muserver/data/message_chs.wtf` (`EmaNLJN/mu-online-reverse-lab`, `main`). El archivo tiene SHA-256 `a3c9602facecda90ecd1e8af310c780b1984c04e4e63287c717feaa1bad4ae51`: tras la cabecera de 28 bytes, se leen el id y el largo de cada entrada como enteros de 16 bits little-endian y se aplica XOR con `0xCA` al texto.

| Id | Texto del archivo |
|---|---|
| `1605` (`0x645`) | `Usted necesita %d zen para retirar items del bault` |
| `1606` (`0x646`) | `WareHouse` |

El paquete también trae `data/lang/message_chs.wtf` con los mensajes chinos. Se infiere que el GameServer carga el archivo de `data/`: el binario nombra `message_chs.wtf` sin el prefijo `lang\chs\` que usa para otros archivos de idioma. No se observó la carga en ejecución.

Para `custom-1.02.09`, el comportamiento se leyó en el GameServer decompilado y los textos predeterminados se tomaron del archivo del repack que se infiere que carga. En el GameServer, el bloqueo depende del interruptor global `DAT_005135fc == 1` (`00422cd0.c:52–53`). `vaults.fee_notice` usa `{fee}` una sola vez en lugar de `%d`; `vaults.locked_notice` conserva el literal `WareHouse` del repack, donde el original chino dice que el baúl está cerrado. Las pruebas TCP de `mu-world` envían las solicitudes directamente y comprueban que el rechazo llega antes del aviso y no genera un recibo de baúl. Ninguno de estos avisos se observó en ejecución con el cliente original.
