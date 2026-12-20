# Resets en varios mundos rápidos

Revisión del 18 de diciembre de 2026. Las [reglas de reset](../resets.md) y el [criterio de guardado](../caidas-y-respaldos.md#1-qué-se-guarda-y-cuándo) ya fijan una garantía. Cuando un reset cobra o entrega Zen o ítems, el cobro y el resultado se confirman juntos. La propuesta de ejecución que sigue extiende esa garantía al reset gratuito. No hay un comando de reset integrado en el servidor de esta revisión.

## Qué hace OpenMU

Lectura del código de OpenMU en `9822410f`. Se siguió el camino del personaje humano, con verificación independiente de Astra 6.3 sobre `83d04c2`. Se distinguen tres casos.

1. El [comando](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/Resets/ResetChatCommandPlugIn.cs#L21-L33) y el [NPC](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/Resets/ResetCharacterNpcPlugin.cs#L21-L33) comparten una [acción sobre el jugador](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/Resets/ResetCharacterAction.cs#L65-L108). Comprueba condiciones, [descuenta el costo](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/Resets/ResetCharacterAction.cs#L148-L174) y modifica el estado en memoria. Al habilitar la función, [`LogOut` vale `true` por defecto](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/Resets/ResetConfiguration.cs#L110-L119). [Volver a selección](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/PlayerActions/LogoutAction.cs#L19-L35) pasa por la salida del mundo y [se intenta guardar en ese momento](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/Player.cs#L1492-L1508).
2. Si el jugador sigue en el mundo, la acción de reset no exige una confirmación propia. El [guardado periódico](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/PlugIns/PeriodicSaveProgressPlugIn.cs#L28-L54) recorre los jugadores en `EnteredWorld` por servidor. El [intervalo predeterminado](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/PlugIns/PeriodicSaveProgressPlugInConfiguration.cs#L15-L16) es de un minuto. [PlayerPersistence](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/PlayerPersistence.cs#L60-L123) coordina el guardado con el procesamiento del jugador.
3. El [camino de los bots](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/Bots/BotResetHandler.cs#L159-L175) intenta guardar enseguida aunque el personaje siga en el mundo. Si falla, registra el problema y queda el guardado periódico.

**Límite de la evidencia.** El orden de las mutaciones sugiere que una excepción después del descuento podría dejar cambios parciales en memoria. La [revisión anterior](../consultas/revision-de-openmu-astra.md#5-resets) describe el mismo riesgo. No se reprodujo una pérdida ni se midió OpenMU en ejecución.

## Qué puede refrescar el cliente en el juego

**Decisión.** El reset por comando o NPC debe poder [terminar dentro del mundo](../resets.md#reset-dentro-del-juego). Conservar la sesión y la selección es independiente de quedarse en la celda o viajar al pueblo. Evitar la selección también evita volver a leer todo el personaje y su inventario por ese motivo.

**Referencia de OpenMU.** Con `LogOut = false`, [la acción](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/Resets/ResetCharacterAction.cs#L84-L107) calcula la experiencia del nivel de destino, actualiza al cliente y, si corresponde, traslada al personaje. [La actualización](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameLogic/Resets/ResetCharacterAction.cs#L247-L255) distingue el cambio de nivel del de atributos base. El [envío de nivel](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameServer/RemoteView/Character/UpdateLevelPlugIn.cs#L33-L56) incluye los puntos libres. El [complemento de atributos base](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/GameServer/RemoteView/Character/UpdateCharacterBaseStatsExtendedPlugIn.cs#L18-L47) exige `MinimumClient(106, 3, …)`. No alcanza para acreditar la misma operación en 1.02i.

**Lectura del cliente 1.02i del repack.** El [despachador documentado](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/analysis/mainexe/functions/paso5-protocolo-handlers.md#L942-L946) identifica los tres mensajes siguientes. La evidencia proviene del código reconstruido. Falta una captura de un reset dentro de la partida.

| Mensaje | Qué se observó | Qué queda por comprobar |
|---|---|---|
| [`F3 05`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/004d2ed0_FUN_004d2ed0.c#L129-L146) | Escribe el nivel y los puntos libres desde los bytes 4 y 6, además de valores de recursos. | Bajar de nivel y mostrar la experiencia y el próximo umbral correctos. La rutina también produce [efectos de subida](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/004d2ed0_FUN_004d2ed0.c#L212-L223). Verificar lo que ve y oye el jugador. |
| [`F3 06`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/004d3200_FUN_004d3200.c#L91-L113) | Descuenta un punto libre y aumenta en uno un atributo según el caso. | Encontrar una vía compatible para reemplazar o reducir atributos al redistribuirlos. Repetir incrementos no resuelve una reducción. |
| [`F3 04`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/004c4b80_FUN_004c4b80.c#L58-L69) | Escribe recursos y campos que también se actualizan al entrar. | Verificar el alcance de la reaparición y sus efectos de movimiento. No se adopta como mecanismo de reset. |

La [entrada al mundo](gameserver.md) ya define los datos iniciales. Que [`F3 03`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/004c3940_FUN_004c3940.c#L90-L120) escriba los atributos al entrar no demuestra que pueda repetirse durante una partida. El perfil debe acreditar por separado el caso que conserva los atributos y el que los reemplaza. La habilitación de una regla exige comprobar los cambios que produce. Si falta soporte, se informa antes de cobrar. El servidor conserva la opción de selección solo cuando la regla la pide expresamente.

**Ensayo pendiente en Windows.** Usar dos jugadores. Pedir el reset por comando y por NPC con cada combinación de atributos conservados o redistribuidos y destino en la celda o en el pueblo. Comprobar que el jugador conserva el mundo, la sesión y el personaje seleccionado, sin un nuevo login ni una nueva selección. Comparar la ficha y la barra de experiencia con el resultado confirmado. Moverse, asignar un punto y ganar el siguiente nivel. El observador ve al mismo personaje si se queda en la celda y el cambio de visibilidad correcto si viaja. Verificar después, mediante una reconexión voluntaria, que el progreso coincide con el guardado.

## Propuesta de ejecución para MU Server

El jugador recibe la confirmación cuando PostgreSQL confirma la operación. Mientras tanto el mundo sigue avanzando. Cada personaje puede tener un solo reset pendiente entre el comando y el NPC.

1. **Filtrar en memoria.** Verificar la sesión local, los permisos, la frecuencia y si hay una operación incompatible. Un pedido repetido mientras se resuelve el anterior no inicia otra consulta. Si la base se sabe caída, se rechazan pedidos nuevos. Los límites de carga y espera se configuran por mundo.
2. **Preparar una sola vez.** Usar la revisión activa de Luau sobre una copia coherente del personaje, fuera del hilo de simulación y sin retener una conexión. Validar requisitos, saldo, ítems, equipo posterior, puntos, nivel y destino. Una negativa que pueda resolverse con el estado vigente no requiere SQL. Reservar solo las acciones que puedan invalidar el resultado.
3. **Ordenar los cambios.** Resolver primero un guardado ya enviado y volver a comprobar la versión. Incorporar el progreso compatible que aún esté pendiente. Si cambia un dato que afecta el cálculo, descartar la propuesta obsoleta. Sincronizar el guardado de posición, la salida y el inventario para que una escritura atrasada no restaure el nivel o la ubicación anterior.
4. **Confirmar en una transacción corta.** Identificar el intento con una clave estable y custodiar el resultado bajo el mismo bloqueo. Seguir el [orden mundo, cuenta, sesión y personaje](../../../crates/storage/src/operations/participants.rs). Comprobar arranque, sesión, selección, versión, contador de resets y saldo esperado. Actualizar en conjunto Zen, contador, nivel, experiencia, atributos, puntos, posición y versión. Comprobar los ejemplares exactos y bloqueos, consumirlos por conjunto y escribir historial y resultado en la misma transacción. Si corresponde volver a selección, coordinar la liberación con la misma operación.
5. **Aplicar lo confirmado.** Actualizar la memoria de la sesión que sigue vigente, incluida la [versión del guardado](../../../crates/storage/src/sessions/position.rs), y enviar la respuesta una vez. Si se perdió la respuesta de PostgreSQL, reconciliar la clave original bajo el mismo bloqueo. Un resultado confirmado se recupera. Solo se reintenta el mismo pedido tras comprobar que no se aplicó. Si cambió el dueño de la sesión, prevalece la base. Una reconexión debe cargar el estado confirmado.

Una transacción puede incluir varias sentencias. El [registro de operaciones de inventario](../../../crates/storage/src/operations.rs) sirve como referencia de reintentos. Su API actual confirma por su cuenta. Llamarla para cobrar y luego guardar el reset dejaría dos confirmaciones independientes. La [migración 0004](../../../crates/storage/migrations/0004_items.sql) limita los tipos de operación y aún no admite un reset. Cualquier cambio de esquema requiere revisión aparte.

## Capacidad y ráfagas

La demanda media se estima con los personajes que efectivamente completan resets, divididos por los segundos entre resets. Se suman los mundos que comparten PostgreSQL. Estos son ejemplos matemáticos.

| Personajes que completan resets | Cada 60 s | Cada 30 s | Cada 10 s |
|---|---:|---:|---:|
| 4 mundos × 750 | 50/s | 100/s | 300/s |
| 4 mundos × 3.000 | 200/s | 400/s | 1.200/s |

Un mensaje rechazado en memoria ahorra una consulta, aunque siga consumiendo CPU. Una cola acotada por mundo debe dejar capacidad para renovar el mundo, admitir jugadores, guardar inventarios y cerrar sesiones. Si se agota, responder que se reintente antes de aceptar más trabajo. El ejemplo de [mu-world](../../../config/mu-world.example.toml) tiene cinco conexiones compartidas por proceso. Cuatro mundos con esa configuración sumarían hasta veinte, además de las de login y otros servicios.

**Otros costos de un servidor rápido.** Si cada premio sube varios niveles, guardar el estado final de ese premio evita una escritura por cada nivel intermedio, manteniendo los hitos y premios únicos. Con 3.000 personajes que pasan de 1 a 400 en un minuto, una escritura por nivel generaría 19.950 solicitudes por segundo frente a 50 resets por segundo. Es un extremo teórico. A 50 resets por segundo sostenidos, un registro por reset también implica 4,32 millones de filas diarias. Medir retención, índices y espacio antes de elegir una política de archivo.

Como referencia de otra carga del proyecto, la [prueba aislada de posiciones](etapa-3.md#prueba-aislada-de-la-operación-de-guardado) midió de 2,98 a 4,84 segundos en tandas de 3.000 con cinco conexiones. Esa operación usa otro camino. Las cifras no permiten estimar por sí solas la latencia de un reset.

### Medición aislada con PostgreSQL 18

El 18 de diciembre se ejecutó `pgbench` por socket local en un contenedor separado, con PostgreSQL 18.7, dos CPU, 768 MiB, `fsync` y `synchronous_commit` activos. Se usaron las migraciones 0001 a 0004 de la rama [de adiciones a kits](https://github.com/GenmuOnline/mu-server/blob/6c2459fb9544305dee4ee0b184991b3532a8c405/crates/storage/migrations/0003_characters_sessions.sql), datos ficticios, 4 mundos con 3.000 personajes cada uno y una tabla experimental de comprobantes. Cada corrida empezó con los mismos valores de nivel, saldo, versión y contador.

Cada personaje presentó un pedido válido. El script envió `BEGIN`, cinco consultas de bloqueo o lectura, una sentencia para actualizar el personaje e insertar el comprobante y `COMMIT`. Incluyó sesión, arranque, versión, nivel, contador y cobro de Zen. Se usaron sentencias preparadas, una corrida de calentamiento y una por escenario. El tiempo de cada fila es el del cliente de base de datos. Con tasa objetivo incluye el retraso respecto del horario programado. En las corridas sin pausa los clientes envían el siguiente pedido cuando se libera una conexión.

| Escenario | Conexiones totales | Transacciones/s observadas | Mediana | p99 | Tiempo para las 12.000 |
|---|---:|---:|---:|---:|---:|
| Objetivo 400/s | 8 | 408 | 1,02 ms | 8,07 ms | 29,40 s |
| Sin pausa | 4 | 4.414 | 0,78 ms | 2,07 ms | 2,72 s |
| Sin pausa | 8 | 5.060 | 1,23 ms | 6,27 ms | 2,37 s |
| Sin pausa | 20 | 6.786 | 2,40 ms | 7,85 ms | 1,77 s |

Se comprobaron 12.000 comprobantes y 12.000 personajes con un solo reset, una versión nueva, nivel 1 y el descuento esperado en cada corrida. No hubo transacciones fallidas. El p99 representa el tiempo que cubrió el 99 % de las operaciones medidas. Si los 12.000 jugadores pidieran el reset juntos, también esperarían en la cola del mundo. Para ese caso importa el tiempo total para completar la tanda.

**Alcance.** Se midió SQL local con casos válidos y distintos. No se midieron Luau, la red, la cola del mundo, el consumo de ítems, el guardado simultáneo de niveles o posiciones, los reintentos ni la recuperación de fallos. Los resultados justifican ensayar la transacción por reset en el servidor completo. No fijan una capacidad de producción ni una cantidad recomendada de conexiones.

## Antes de habilitarlo

- La [tabla de personajes](../../../crates/storage/migrations/0003_characters_sessions.sql) tiene `reset_count`. Falta cargarlo en [StoredCharacter](../../../crates/storage/src/characters.rs). Los puntos disponibles allí y en [EnterWorld](../../../crates/protocol/src/profiles/custom_1_02_09/game.rs) son `u16`. El ejemplo de 1.500 × 44 da 66.000 y excede 65.535. El límite de 64.000 por atributo es otra regla. Definir cómo conservar y mostrar un excedente antes de aceptar esa configuración.
- El [ingreso](../../../apps/mu-world/src/playing.rs) comprueba el equipo contra el personaje. Definir qué ocurre con una pieza que deja de cumplir el nivel o los atributos y qué hacer si la mochila está llena. Evitar cobrar un reset que impediría volver a entrar.
- Medir latencia total, espera en cola, bloqueos, consultas por pedido, renovaciones, crecimiento del historial y efecto sobre otros jugadores. Ensayar varios mundos, resets con y sin ítems, picos simultáneos, cambios de sesión, respuestas perdidas y cortes antes y después de la confirmación.
- Quedan por acordar el tratamiento del reset gratuito y la política de retención de comprobantes. La [prueba del perfil](#qué-puede-refrescar-el-cliente-en-el-juego) debe verificar que se pueda seguir en el juego sin forzar una selección.
