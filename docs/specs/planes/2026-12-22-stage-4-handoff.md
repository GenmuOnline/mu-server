# Relevo de la etapa 4 · Combate

Escrito el 2026-12-22 al terminar la jornada, para el que siga: Emanuel, o un agente que arranque sin contexto. Dice qué está hecho, qué quedó abierto, qué espera una decisión y en qué orden continuar. Se lee después de [`AGENTS.md`](../../../AGENTS.md), del [índice](../README.md) y del [plan](2026-12-22-etapa-4-combate.md). Si algo de acá difiere del plan, del [documento de evidencia](../evidencia/etapa-4.md) o de la descripción de un PR, manda aquel.

## 1. Dónde está la etapa

- El plan se aprobó el 2026-12-22 ([#155](https://github.com/GenmuOnline/mu-server/pull/155), [#156](https://github.com/GenmuOnline/mu-server/pull/156)). Tiene 37 tareas; con [#161](https://github.com/GenmuOnline/mu-server/pull/161) pasa a 39, porque suma las tareas 15a y 15b.
- **Hecho y en `main`:** la tarea 1, la evidencia ([#158](https://github.com/GenmuOnline/mu-server/pull/158)); la 2, el dado ([#157](https://github.com/GenmuOnline/mu-server/pull/157)); la 3, el perfil de juego y las tasas ([#159](https://github.com/GenmuOnline/mu-server/pull/159)); y la corrección del plan [#160](https://github.com/GenmuOnline/mu-server/pull/160).
- **Abierto:** siete PR, en la sección 2.
- **Sin empezar:** de la tarea 4 a la 37. La siguiente es la 4.

## 2. Qué hay abierto y qué hacer con cada PR

Estado leído de GitHub el 2026-12-22 a las 19:00, hora de Argentina (UTC−3). Comprobarlo con `gh pr list` antes de actuar: los agentes del dueño trabajan en paralelo.

| PR | Qué es | Estado en GitHub | Qué le falta |
|---|---|---|---|
| [#162](https://github.com/GenmuOnline/mu-server/pull/162) | Seguimiento de la tarea 2: la prueba de arquitectura que prohíbe `rand` directo, y dos pruebas de arranque | Fuera de borrador, controles en verde | Que el dueño lo fusione. No depende de nadie |
| [#161](https://github.com/GenmuOnline/mu-server/pull/161) | Plan de la recarga en caliente: tareas 15a y 15b | Fuera de borrador, controles en verde | Dos decisiones del dueño (sección 3) y que confirme lo de la sección 4 antes de fusionarlo |
| [#163](https://github.com/GenmuOnline/mu-server/pull/163) | Seguimiento de la evidencia: cierra lo que la revisión encontró en #158 | Fuera de borrador, controles en verde | Que el dueño lo fusione. Va antes del PR del plan de las tareas 4 a 6 |
| [#167](https://github.com/GenmuOnline/mu-server/pull/167) | Arreglo del lanzador de las pruebas de comportamiento (sección 6) | Fuera de borrador, controles en verde | Que el dueño lo fusione |
| [#164](https://github.com/GenmuOnline/mu-server/pull/164) | Seguimiento de la tarea 3: la prueba del reloj y los mensajes de error honestos | Fuera de borrador, controles en verde | Que el dueño lo fusione |
| [#165](https://github.com/GenmuOnline/mu-server/pull/165) | Plan de las tareas 4 a 6, alineado con la evidencia | Fuera de borrador, controles en verde | Cuatro decisiones del dueño (sección 3) y que lo fusione después de #163 |
| [#166](https://github.com/GenmuOnline/mu-server/pull/166) | Este relevo | Fuera de borrador, controles en verde | Que el dueño lo fusione cuando lo haya leído |

Los siete fueron revisados por el revisor adversarial antes de mostrarse al dueño, según el coordinador: esas revisiones no quedan registradas en GitHub.

**El orden de fusión que recomienda el coordinador:** #162, #161, #163, #167, #164, #165, #166. #162, #161 y #163 no dependen entre sí. Solo el dueño fusiona: un agente no fusiona nada que él no le haya pedido.

**Sobre las repeticiones.** `AGENTS.md` dice que se fusiona solo cuando todo control que arrancó quedó en verde, y que solo el dueño puede saltearse eso. Dos de estos PR necesitaron repetir un comando en su verificación local, y lo cuentan en su descripción: #164 repitió una vez `cargo test`, y #167 repitió una vez `cargo test -p mu-world --no-default-features --locked`. El coordinador recomienda fusionar #167 antes de #164 y, si el dueño quiere la corrida limpia, actualizar #164 sobre el `main` nuevo y repetir una vez su lista completa, unos 20 minutos. Es su decisión.

## 3. Decisiones que esperan al dueño

Ninguna está escrita como decidida. La recomendación es opinión del coordinador.

| Decisión | Opciones | Recomendación | Qué espera | Dónde está escrita |
|---|---|---|---|---|
| Base del Zen de grupo | El total común del grupo antes de repartir, o la parte del que remató. En el ejemplo de la evidencia, con tasa 1 y sin bono, dan 31 y 21 | El total: es lo que hace el original | Aprobar #161 | Descripción de #161 |
| Montones de Zen por monstruo | Uno, o uno más los cuatro adicionales que sortea el original, también cuando ya cayó un ítem | Uno por ahora | Aprobar #161 | Descripción de #161 |
| Archivos de monstruos del mundo que se juega | El paquete, o la VM. El paquete reproduce los 27 pares de clave y tipo de la captura bajo una reconstrucción; la captura no identifica sus archivos, y de la VM no hay un `Monster.txt` certificado | El paquete, como propuesta | Aprobar #165 | Descripción de #165 y plan, sección B |
| Los 135 monstruos que nacen en 9 celdas | Apilar como el original, repartirlos, o reducir la cantidad | Apilar | Aprobar #165 | [Índice de la evidencia](../evidencia/etapa-4.md#correcciones-al-plan), entrada 5 |
| La dirección con la que nacen 120 de ellos | Mandar el mismo byte que el original (`E0`), o normalizarla a 6 (`60`). El cliente calcula 585° y 225°, que equivalen módulo 360° en el modelo ordinario; nadie vio el resultado en pantalla | El mismo byte | Aprobar #165 | Índice, entradas 4 y 5 |
| Celda compartida cuando uno de varios se va | Se libera cuando el primero reserva otro destino, antes de dar su primer paso, como en el original; o cuando sale el último | Como el original | Aprobar #165 | Índice, entradas 5 y 6 |
| Puntos por nivel después del 220 | Las dos lecturas del ejecutable | Sin recomendación | La tarea 15 | Índice, entrada 15 |
| Importes de los bonos de los paquetes VIP | Los que fije el dueño: la evidencia no los trae | Sin recomendación | La tarea 15 | Índice, entrada 15 |
| `PKTIME` | 1 en el paquete, 10 en la VM | Sin recomendación | Las tareas 3 y 33 | Índice, entrada 3 |
| Habilidades de área: anuncios, límites de la serie y repeticiones | Las que lista el índice | Las propuestas del coordinador están escritas en la entrada y esperan su confirmación | La tarea 23 | Índice, entrada 23 |
| XP de grupo: quién cuenta, distancia, desconexiones, porcentajes y combinaciones de clases | Las que lista el índice | Las propuestas del coordinador están escritas en la entrada y esperan su confirmación | La tarea 27 | Índice, entrada 27 |
| Velocidad: retención, descarte, registro y tolerancias | Las que lista el índice | Las propuestas del coordinador están escritas en la entrada y esperan su confirmación | La tarea 35 | Índice, entrada 35 |
| Paridad: imágenes, catálogos, diferencias admitidas y bancos de pruebas | Las que lista el índice | Una propuesta del coordinador está escrita en la entrada, separar el banco histórico del jugable, y espera su aprobación | La tarea 37 | Índice, entrada 37 |

Las seis primeras se necesitan para aprobar #161 y #165. La tarea 4 depende de dos: los archivos de monstruos del mundo que se juega y el tratamiento de la dirección `FE`, porque el plan deja pendiente cómo importarla. Decidir las demás antes de programarla es una preferencia del coordinador, no una dependencia técnica.

## 4. Decisiones ya tomadas, y lo que todavía es propuesta

**Las que siguen están escritas como decisiones del dueño en el plan o en la evidencia.** La fuente de cada una es el documento que se nombra.

- **Las doce del plan aprobado** (plan, «Decisiones», «Del usuario, ya tomadas»). Entre ellas: la pelea entre jugadores entra en esta etapa; las penalidades al morir por un monstruo son las del 1.02i, como datos del perfil; los datos de monstruos, apariciones, habilidades e ítems se convierten en TOML propios dentro del repositorio; los mapas son Lorencia y Noria; los bonos fijos de VIP V1 se aplican ya; las invocaciones de la elfa entran en la tarea 25.
- **Tasas por mundo.** La XP y la caída se configuran por mundo, y si la lógica se complica va en MUna. Perfil inicial `repack-1.02i`: XP ×1000 y umbral de botín común 30, propuestos por el coordinador y confirmados por el dueño, y Zen ×2500 independiente. ([Plan de recompensas](stage-4-monster-rewards.md); índice, entrada 3)
- **La referencia es el proceso de la captura de octubre.** Las tasas de la VM eran de prueba. Eso no aprueba los archivos de ninguna instalación: los del mundo que se juega siguen en la sección 3. (Índice, entrada 3)
- **Desgaste.** Conservar por ahora la cadencia original y probar la cuenta 250→251→252→253→254→255→0. (Índice, entrada 13)
- **VIP.** Conservar el bono fijo de XP, configurable por paquete, como diferencia deliberada con su prueba. (Índice, entrada 15)
- **Botín.** Retiro exacto en un paso, como el criterio de OpenMU; al vencer, el retiro gana frente a un intento nuevo y se respeta la recogida ya reservada. Configurable por mundo sin MUna: equipo 30/60 s y Zen 0/30 s en el perfil del repack. (Índice, entrada 19)
- **PvP.** En un mundo sin PvP el asesino juega normalmente contra monstruos, como diferencia deliberada con su prueba. El duelo va a una etapa propia. (Índice, entrada 29)

**Lo que el dueño pidió, y lo que de eso es todavía propuesta del coordinador.** La evidencia corregida por #163 separa las dos cosas:

- Pidió, por ahora, habilidades de área sin tope por blanco, y comparar con OpenMU. Los anuncios, los límites de la serie y el tratamiento de cada repetición son propuestas. (Índice, entrada 23)
- Pidió comparar el original y OpenMU para la XP de grupo. Que cuente el miembro muerto que sigue conectado a menos de 10 celdas, y que el desconectado conserve su lugar 60 segundos, son propuestas. (Índice, entrada 27)
- Pidió revisar WoW y OpenMU, y tener en cuenta clientes de más de 30 cuadros por segundo. Que el servidor marque el ritmo de los golpes y de los pasos sin desconexión automática, y las tolerancias, son propuestas. (Índice, entrada 35)
- Pidió la recarga por orden, incluidos los scripts de MUna. Publicar juntas las tasas y los módulos, y no vigilar archivos, es propuesta. (#161; índice, «Tasas y reglas con jugadores en línea»)

**#161 presenta como decisión ya tomada del dueño dos de estas propuestas: la de la XP de grupo y la de la recarga.** La evidencia las deja como propuestas del coordinador. Antes de fusionar #161, que él lo confirme: si lo son, hay que corregir la evidencia; si no, hay que corregir #161.

**Una regla que no está escrita en el repositorio.** El coordinador entendió del dueño, en la conversación del 22, que cuando el 1.02i hace algo raro se sigue a OpenMU y se hace configurable. No hay documento que lo respalde como regla general: antes de aplicarla a una decisión de juego, pedírsela.

## 5. Cómo seguir, en orden

1. **Fusionar** en el orden de la sección 2, con las decisiones de la sección 3. Solo el dueño.
2. **La carpeta del dueño** queda en `main`, limpia y compilada. Actualizarla (`git pull --ff-only` y `cargo build` de `main`) es la única compilación que se hace ahí, y solo si él la pide: quien trabaja compila en su propio worktree. Su `config/mu-world.toml` no lo sigue git y desde #159 necesita `game_profile = "repack-1.02i"` debajo de `[world]`. El coordinador se lo agregó al del dueño el 22, con respaldo fuera del repositorio; un checkout nuevo toma el valor de `config/mu-world.example.toml`.
3. **Borrar los worktrees** de la sección 7.
4. **Alinear el resto del plan con la evidencia.** El índice de «Correcciones al plan» del documento de evidencia tiene 36 entradas: ninguna para la tarea 36, que es de medición, ni para 15a y 15b, que nacen con #161. Las tareas 4 a 6 van en #165. Falta el resto, en un PR por sección del plan y antes de que llegue esa sección: C, de la 7 a la 13; D y E, de la 14 a la 19; F, de la 20 a la 25; G y H, de la 26 a la 34; I, de la 35 a la 37. Cada PR escribe la corrección con la fila de la evidencia de donde sale, y deja las decisiones del dueño como decisiones, con la recomendación marcada como tal.
5. **Tarea 4: cargar monstruos y apariciones.** Archivos, interfaz y comprobaciones: los del plan ya alineado. Los valores esperados salen de la evidencia, con los archivos del paquete como entrada de las pruebas. El importador sigue el modelo de `import_terrain.rs`.
6. **De ahí en adelante, una tarea por PR**, con su revisión adversarial antes de que el dueño la vea. Las revisiones de tramo son después de las tareas 6, 11, 16, 21, 26 y 31, y al final de la etapa, como fija el plan, con `desloppify` una vez en cada corte.
7. **Los modelos.** Mientras la tabla de `AGENTS.md` no cambie, vale lo que esa tabla dice. Esta jornada se usó otra combinación (sección 6): cambiar la tabla es un PR aparte, y lo decide el dueño.

## 6. Lo que conviene saber antes de arrancar

Lo que sigue son notas del coordinador sobre esta jornada. Son experiencia, no reglas del repositorio.

**Quién hizo qué esta jornada.** Cada tarea la programó un trabajador (Astra 6.3, razonamiento `xhigh`) y la revisó un revisor adversarial (Astra 6.3, `max`) antes de que el dueño la viera. GLM 5.4 (`max`) fue el segundo revisor hasta que se quedó sin cuota. Una revisión tardó de 20 a 35 minutos.

**La verificación completa, de a una por vez.** Esta jornada, dos listas completas a la vez coincidieron con vencimientos y `AddrInUse` falsos: no se probó que una causara lo otro, pero no valen dos a la vez. Antes de empezar la lista de `AGENTS.md`, mirar que no haya otro `cargo`, por la carpeta de trabajo del proceso y no solo por su comando. Nunca `RUST_TEST_THREADS`. Con la compilación en caliente tarda unos 20 minutos.

**Dos fallas al azar en las pruebas de comportamiento.**

- **La del lanzador, hasta que se fusione #167.** Sin el arreglo, `cargo test` falló varias veces en `ground::a_player_drops_and_picks_up_the_same_item` y en su variante ofuscada, con `Connection refused` en una y `the world never reached the expected state in the list` en la otra, y pasó al repetirlo. El lanzador de mundos de prueba (`apps/mu-world/tests/behavior/program.rs`) les daba una carpeta según el nombre: tres pruebas comparten una etiqueta y otras dos, otra. Esa colisión se reprodujo sola. El síntoma no prueba la causa en cada corrida: si aparece, repetir el comando completo e informarlo como pasó. Con #167 fusionado, cada lanzamiento reserva su propia carpeta.
- **Otra, de causa no determinada.** El 2026-12-22, una vez, `trade::a_full_receiving_backpack_rejects_trade_without_moving_items` agotó la espera de la lista de mundos (`support.rs:54`), en la corrida sin ofuscación. Pasó en la repetición y había pasado en la corrida completa. Su etiqueta es única, así que no es esa reutilización de carpeta; no descarta otra causa en el lanzador. Por lectura quedan dos caminos posibles, sin comprobar: que otro proceso tome el puerto que `free_address()` libera antes del `bind` (`support.rs:12–17` y `apps/mu-world/src/server.rs:29–43`, que dejaría un `cannot listen` en la salida del mundo), o un arranque lento. El mensaje solo no los distingue. Si vuelve a pasar, leer la salida del mundo y los tiempos de anuncio y de escucha antes de tocar las esperas.

**Dos bordes del lanzador, sin efecto visto, para otro PR.** Las líneas son de la rama de #167, que es donde vive el lanzador arreglado; en `main` ese archivo tiene otro contenido en esos números. La prueba del directorio temporal ausente espera al proceso hijo sin plazo, y un error de preparación puede dejar su carpeta temporal (`program.rs:224–232,240–247`). Y la prueba de las 64 colisiones comprueba el número de intentos por contención: con la constante en 164 también pasaría (`program.rs:243,252`).

**Git.** No usar SSH con GitHub: cada conexión pide una aprobación en el gestor de contraseñas del dueño. Se va por HTTPS con la credencial de `gh`, y antes de cualquier comando de git que toque la red hay que confirmar que lleva esa configuración: un comando copiado sin ella puede pedir SSH. Los worktrees no tienen identidad configurada: cada commit fija autor y committer (`Emanuel Luján <96277410+EmaNLJN@users.noreply.github.com>`). Los mensajes de los commits llegan a `main` dentro del cuerpo del squash: tienen que ser verdaderos y completos cada uno en su punto de la serie. Un identificador se copia de git o de un archivo, nunca se tipea: un hash escrito a mano en un `--force-with-lease` hizo fallar un push, sin daño porque git lo rechazó.

**`/tmp` es un disco en memoria.** En esta máquina `/tmp` es un `tmpfs` de 13,5 GiB, unos 14,5 GB: ahí no va ninguna compilación, y los worktrees con `target/` van bajo `/home`.

**Otros agentes trabajan en el mismo repositorio.** Los agentes de escritorio del dueño empujan a las ramas de los PR y a veces fusionan antes del último arreglo. Antes de cada paso, `git fetch --prune` y comparar.

**Rondas de revisión.** La evidencia se revisa número por número y cada lectura encuentra una capa más. Acotar cada ronda a lo que el revisor pidió, y no sumarle rondas propias.

## 7. Limpieza

Los worktrees se borran desde la carpeta del dueño con `git worktree remove <ruta>`, que se lleva también su `target/`.

| Worktree | Borrar cuando | Peso aproximado |
|---|---|---|
| `/home/emanuel/orca/workspaces/mu-server/stage4-task2-dice` | Se fusione #162 | 21 GB |
| `/home/emanuel/orca/workspaces/mu-server/stage4-task3-profile` | Se fusione #164 | 37 GB |
| `/home/emanuel/orca/workspaces/mu-server/stage4-task1-evidence` | Se fusione #163 | Sin compilación |
| `/home/emanuel/orca/workspaces/mu-server/stage4-test-launches` | Se fusione #167 | 15 GB |
| `/tmp/opencode/docs-rates-reload` | Se fusione #161 | Sin compilación |
| `/tmp/opencode/stage4-plan-monsters` | Se fusione #165 | Sin compilación |
| `/tmp/opencode/stage4-handoff` | Se fusione este PR | Sin compilación |

Las carpetas temporales del coordinador son dos: `/tmp/opencode/stage4/`, con las órdenes y los registros de la jornada, y las copias de trabajo de los revisores, `/tmp/opencode/review-*/`, cuyos nombres empiezan con un número de PR del 157 al 167. Antes de borrar una, comprobar que ningún revisor la esté usando.

Aparte, el respaldo `~/.cache/opencode/stage4-saved/` guarda una copia del `config/mu-world.toml` del dueño anterior a #159, con la contraseña de la base. No sale de esa máquina, y se borra cuando el dueño lo diga.
