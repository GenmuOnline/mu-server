# Etapa 4 · Combate

> Para ejecutar el plan con agentes, usar `superpowers:subagent-driven-development` o `superpowers:executing-plans` por tarea. Las casillas indican resultados comprobados.

**Estado al 26 de diciembre de 2026.** Las tareas 1 a 14 ya están en `main`. También se integraron la [entrega de XP y las subidas](https://github.com/GenmuOnline/mu-server/pull/198), el [reparto de puntos](https://github.com/GenmuOnline/mu-server/pull/201), el [sorteo de botín](https://github.com/GenmuOnline/mu-server/pull/199) y la [recogida](https://github.com/GenmuOnline/mu-server/pull/200). Ya están en `main` la [preparación](https://github.com/GenmuOnline/mu-server/pull/203) y la [recarga de reglas](https://github.com/GenmuOnline/mu-server/pull/204), la [entrega de Zen](https://github.com/GenmuOnline/mu-server/pull/208) y los [primeros conjuntos de habilidades de las tareas 20 a 25](2026-12-22-stage-4-handoff.md#por-dónde-seguir). Después de la [formación de grupos](https://github.com/GenmuOnline/mu-server/pull/213), se integraron avisos de vida del grupo y reparto de XP ([#214](https://github.com/GenmuOnline/mu-server/pull/214)), animaciones de muerte de monstruos completas ([#215](https://github.com/GenmuOnline/mu-server/pull/215)), orientación del monstruo hacia su blanco antes del golpe ([#217](https://github.com/GenmuOnline/mu-server/pull/217)), demora configurable de aparición del Zen ([#218](https://github.com/GenmuOnline/mu-server/pull/218)), registros globales del juego y trazas de protocolo por sesión ([#219](https://github.com/GenmuOnline/mu-server/pull/219)) y prioridad de recogida para los miembros actuales del grupo ([#220](https://github.com/GenmuOnline/mu-server/pull/220)). La [tarea 29](#29-pegarle-a-otro-jugador) habilita el combate entre jugadores en los mundos que lo declaran. Atacar la invocación ajena queda para la [tarea 29b](#29b-atacar-una-invocación-ajena). Las casillas de cada tarea distinguen los casos comprobados de los pendientes.

Emanuel aprobó el [plan original](https://github.com/GenmuOnline/mu-server/pull/155) el 22 de diciembre, tomó por tarjeta las [seis decisiones](#decisiones) y sumó la pelea entre jugadores. Las propuestas nuevas para las tareas 15a y 15b y el Zen se distinguen de las decisiones ya tomadas.

**Objetivo.** Un personaje sale de la ciudad y encuentra monstruos que deambulan, lo persiguen y lo atacan. Les pega con golpes y habilidades, muere y reaparece, gana experiencia, sube de nivel, reparte puntos, junta botín y Zen, y comparte todo eso en un grupo. Donde el mundo lo permite, pelea con otros jugadores y carga con su reputación. Cada mundo aplica sus tasas.

**Arquitectura.** `game` suma monstruos, combate, habilidades y grupos como lógica pura: el reloj y el azar le llegan como datos. `content` carga los catálogos y el perfil de juego de cada mundo. `mu-world` sigue con un solo hilo dueño del juego, que nunca espera. El daño se calcula en Rust. La fórmula base de XP corre en Luau con MUna, y Rust valida su resultado y aplica la tasa una vez. `storage` guarda los hitos en el momento y el progreso con el guardado periódico.

**Tecnología.** A la base de la etapa 3 se sumó `rand` en `mu-world`. El plan contempla `criterion` para las mediciones. Ver [Qué aprueba este plan](#qué-aprueba-este-plan).

**Diseño aprobado.** [Servidor](../2026-12-15-servidor-rust-design.md#etapas) · [Caídas y guardado](../caidas-y-respaldos.md) · [Reconexión](../reconexion.md) · [Subservidores](../subservidores.md) · [Errores del 1.02i](../errores-del-1.02i.md) · [MUna](../muna.md) · [Motor de Lua](../motor-de-lua.md) · [Ítems](../items.md) · [Habilidades](../habilidades.md) · [Librerías](../librerias.md) · [Paquetes](../paquetes.md).

**Planes parciales que este plan ordena.** [Recompensas de monstruos](stage-4-monster-rewards.md) y [botín de monstruos](botin-de-monstruos.md) siguen valiendo tal como están. Sus siete tareas quedan repartidas así: las dos de configuración en la tarea 3, la XP en la 15, el sorteo en la 18, la resolución por muerte en la 9 y los plazos y la recogida única en la 19.

**Plan que sale de este.** Desde el 24 de diciembre, los ítems y las habilidades se ordenan en el [catálogo de datos](2026-12-24-catalogo-de-datos.md). Reemplaza la tarea 17 y la parte de la 18 que llena las listas de ítems. Las tareas 20 a 25 siguen acá, con el formato que fija ese plan.

## Alcance confirmado en el diseño

La fila de la etapa 4 en el [diseño](../2026-12-15-servidor-rust-design.md#etapas) dice: «Monstruos, habilidades, grupos y tasas de XP y botín. El daño en Rust, la fórmula base de XP en Lua. Rust valida las contribuciones y aplica una vez la tasa fija resuelta en TOML». Termina con «paridad con el 1.02i de referencia y prueba de carga con monstruos».

Entonces la etapa incluye **habilidades y grupos**, además de monstruos, experiencia y botín. La fila no nombra el combate entre jugadores: Emanuel lo sumó a la etapa el 2026-12-22. Otros documentos ya dejaron cosas para esta etapa:

| Qué | Dónde se prometió |
|---|---|
| Control de velocidad al caminar, incluidos los desplazamientos repetidos al origen declarado | [Etapa 2](2026-12-16-etapa-2-entrar-y-caminar.md#qué-entra-y-qué-no) |
| Guardar al momento los hitos de nivel, puntos y habilidades | [Caídas](../caidas-y-respaldos.md), tabla por etapa |
| Guardar la XP, la vida y el maná reales en el guardado periódico | [Etapa 3](2026-12-17-etapa-3-items-y-guardado.md), tarea 5 |
| Cada cuánto se guardan consumibles, durabilidad y gastos chicos | [Etapa 3](2026-12-17-etapa-3-items-y-guardado.md#decisiones-que-aún-cambian-el-resultado) |
| A un personaje sin conexión le pueden pegar y puede morir. Sigue en el grupo durante la reserva de reconexión | [Reconexión](../reconexion.md) |
| Medir si Luau alcanza para una fórmula por golpe, con `criterion` | [Motor de Lua](../motor-de-lua.md#cuándo), [librerías](../librerias.md) |
| Repetir la prueba de carga, ahora con monstruos y combate | [Diseño](../2026-12-15-servidor-rust-design.md), [decisiones](../decisiones-abiertas.md) |

## Orden y alcance

| Bloque | Tareas | Qué puede comprobar el operador al terminar |
|---|---|---|
| A. Referencia y base | 1–3 | Qué está capturado, leído o deducido del 1.02i. Dos mundos con tasas distintas |
| B. Monstruos | 4–6 | Los monstruos de Lorencia y Noria aparecen y deambulan por su zona |
| C. Pelear | 7–13 | Atacar a un monstruo, verlo perseguir y reaparecer, curarse, morir, volver a la zona segura y reparar equipo |
| D. Progreso | 14, 15, 15a, 15b y 16 | Ganar XP, subir de nivel, validar las reglas al arrancar, recargarlas con las tasas sin desconectar a nadie y repartir puntos |
| E. Botín | 17–19 | Ver caer Zen. El equipo empieza a caer con la unidad [E10](2026-12-24-catalogo-de-datos.md#e10-la-caída-de-ítems) del catálogo de datos. En el perfil del repack, la prioridad y la vida son 30 y 60 s para equipo y 0 y 30 s para Zen |
| F. Habilidades | 20–25 | Aprender y usar las habilidades de cada clase |
| G. Grupos | 26–28 | Armar un grupo de cinco y compartir vida, XP y botín |
| H. Pelea entre jugadores | 29–34 | En un mundo con PvP, pegarle a otro jugador, defenderse, quedar como asesino y limpiar la reputación |
| I. Cierre | 35–37 | Controles de velocidad, carga con monstruos y paridad con el 1.02i |

| Entra | Queda para |
|---|---|
| Monstruos de Lorencia y Noria, con sus zonas de aparición | Los demás mapas: PR de datos después de la etapa |
| Golpe básico, habilidades con blanco, de área, mejoras, curación, teletransporte e invocaciones | Cuervo y caballo del Dark Lord: plan propio |
| Muerte por monstruos y sus penalidades | |
| Pelea entre jugadores, defensa propia, reputación, guardias y caída de ítems | El duelo queda fuera de esta etapa. La guerra de clanes y los mapas de pelea permanente quedan para la etapa 5 |
| XP por monstruos con tasa fija por mundo hasta la próxima recarga. Bono fijo de VIP V1 | Ventanas de tasas y condiciones de MUna: etapa 5 |
| Una preparación común al arrancar (15a) y una orden local `reload` (15b) para XP, probabilidad de botín común e importe de Zen junto con la fórmula, los módulos de kits, `/move` y la comisión del baúl | Recargar el catálogo y las tiendas más adelante, según el [diseño](../2026-12-15-servidor-rust-design.md#datos-y-reglas-en-caliente). Los permisos, límites y demás ajustes requieren reinicio |
| Botín ordinario, Excelente y Zen, con plazos propios para el Zen | Monstruos dorados, premios de evento y de misión, cajas: etapa 5 |
| Grupos de hasta cinco | Clanes, eventos, Devil Square, Blood Castle y mezclas: etapa 5 |
| Desgaste del equipo y reparación | Trampas de los calabozos: con sus mapas |

## Revisiones por tramos

Los cortes quedan después de las tareas 6, 11, 16, 21, 26 y 31, y al final de la etapa. En cada corte se hace una revisión con GPT-6.2 Sol en `xhigh` y se ejecuta `desloppify` una vez. La última revisión de tramo y el [cierre de etapa](#cuándo-está-terminada) pueden compartir reunión. [Guía de revisión](../../../AGENTS.md#review-checkpoints).

Propongo además una revisión adversarial con Claude Opus 5.5 en siete tareas donde un error regala progreso o ítems: la 9 (una resolución por muerte), la 15 (entrega de XP), la 15a (validación de reglas y premios), la 15b (publicación con jugadores en línea), la 19 (recogida única), la 30 (ítem que cae al morir por otro jugador) y la 35 (controles de velocidad).

## Decisiones

**Del usuario, ya tomadas**

| Decisión | Dónde |
|---|---|
| El daño va en Rust y la fórmula base de XP en Lua. Rust valida las contribuciones y aplica la tasa una vez | [Diseño](../2026-12-15-servidor-rust-design.md#etapas) |
| Un solo hilo del juego por `mu-world`, con el estado por mapa. Se revisa si una prueba con monstruos no cumple | [Decisiones](../decisiones-abiertas.md), 2026-12-16 |
| Los hitos se guardan en el momento y el progreso cada minuto | [Caídas](../caidas-y-respaldos.md), 2026-12-16 |
| Un personaje sin conexión queda 60 s en el mundo y puede morir | [Reconexión](../reconexion.md), 2026-12-16 |
| En un mundo sin PvP los asesinos juegan normal y nadie ataca a otro jugador | [Subservidores](../subservidores.md), 2026-12-15 |
| Elegir la opción mejor, reutilizable y escalable aunque sume código | 2026-12-16 |
| **La pelea entre jugadores entra en esta etapa,** como bloque H. La recomendación de Claude era dejarla para un plan propio | 2026-12-22, por tarjeta |
| **Penalidades por muerte ante un monstruo.** El perfil determina la pérdida de XP, Zen e ítems por reputación. De entrada se aplican los tramos del 1.02i a la mochila y se protegen los baúles. El TOML permite cobrar al principal. Una [regla de MUna](../perdida-de-zen.md) puede decidir los importes de la mochila y de todos los baúles disponibles. Ante una falla de evaluación se registra el error y se usan los valores del perfil | 2026-12-22, por tarjeta. Alcance de los baúles y regla de respaldo confirmados el 2026-12-23 |
| **Las especies y las zonas se publican por versión en PostgreSQL** con el [editor visual](2026-12-23-editor-de-zonas.md). La conversión de `Monster.txt` y `MonsterSetBase.txt` de D en el repositorio permite comprobar la revisión inicial. Se conservan las claves en inglés y se excluyen los originales. Los ítems y las habilidades siguen el mismo camino desde el 24 de diciembre, en la fila siguiente | 2026-12-22 y 2026-12-23, Emanuel |
| **Los ítems y las habilidades se publican por revisión en PostgreSQL y se editan desde el panel.** Manda la tabla del cliente en lo que el jugador ve o el cliente comprueba. Las tablas D y V quedan de respaldo. El equipo que falta se puede usar antes de que caiga | 2026-12-24. Las [nueve decisiones](2026-12-24-catalogo-de-datos.md#decisiones-del-dueño) están en el plan del catálogo |
| **Mapas de la etapa: Lorencia y Noria.** Los demás entran después como PR de datos | 2026-12-22, por tarjeta |
| **Los bonos fijos de XP y de botín de VIP V1 se aplican ya,** sumados a la tasa del mundo al resolver cada muerte. Con base 10, XP ×5 y +20 % dan 52 | 2026-12-22, por tarjeta |
| **Las invocaciones de la elfa entran, en la tarea 25. El cuervo y el caballo del Dark Lord quedan para un plan propio** | 2026-12-22, por tarjeta |
| **El operador edita los archivos y da una sola orden `reload` en la consola local de `mu-world`.** Se publican juntas las tres tasas (XP por monstruos, probabilidad de botín común e importe de Zen) y las reglas de MUna del mundo (lista y código). Sin vigilancia automática. La consola avisa qué queda para el reinicio | 2026-12-22 |
| **Retirar la caída en un paso, como en OpenMU.** Ante un pedido nuevo simultáneo gana el vencimiento. Se respeta la reserva anterior. Plazos configurables por mundo, separados para equipo y Zen | 2026-12-22 |
| **El grupo sigue el orden de [OpenMU](../evidencia/etapa-4.md#openmu).** Si sale un miembro y el grupo sigue, los de atrás suben y se renumeran. Los nuevos entran al final. Se usa el mismo número para lista, vida, salida y expulsión | 2026-12-26, Emanuel, [caso 36](../errores-del-1.02i.md#d-se-notan-al-jugar) |
| **XP de grupo al confirmar la muerte.** Cuenta el miembro conectado en el mismo mapa a menos de 10 celdas del monstruo, aunque esté muerto. El desconectado sigue en el grupo 60 s y conserva lo ganado con la misma sesión antes del corte | 2026-12-22 |
| **El Zen de grupo se calcula sobre el total común `party_total`,** antes de porcentajes, reparto, topes, tasas y bonos | 2026-12-23, Emanuel |
| **Además del montón ordinario puede haber hasta cuatro montones extra de Zen, también si cayó un ítem,** como en el 1.02i | 2026-12-23, Emanuel |
| **Los puntos por nivel son un dato configurable por clase y tramo de nivel,** con una regla opcional de MUna para lo complejo | 2026-12-23, Emanuel |
| **Los bonos de VIP son configurables por paquete.** V1 arranca en +0 de XP y +0 de botín | 2026-12-23, Emanuel |
| **El alcance de `reload` queda confirmado** como lo describe la [tarea 15b](#15b-publicar-las-tasas-y-las-reglas-en-caliente) | 2026-12-23, Emanuel |
| **Las habilidades de área van sin tope de golpes por blanco por ahora.** Se conservan el anuncio y los límites de tiempo, listas y entradas | 2026-12-23, Emanuel |

La tarjeta decía, para la opción elegida: «Sumo al final un bloque de seis tareas de pelea entre jugadores. Las otras cinco quedan como las recomiendo». Las otras opciones de cada decisión eran: dejar sin efecto de entrada el baúl o la caída del ítem al morir, tener los datos fuera del repositorio, sumar Devias y Dungeon, esperar a la etapa 5 para los bonos de VIP, y dejar afuera o adentro a la vez invocaciones y mascotas.

**Evidencia pendiente.** La [captura completa](../evidencia/etapa-4.md#paquetes) incluye cuatro pedidos de golpe, tres de área, seis muertes de monstruos y tres usos de la casilla 42, compatibles con una poción grande de vida. Siguen pendientes una muerte del personaje, grupo, habilidad con blanco y combate entre jugadores. Las [preguntas para Windows](../evidencia/etapa-4.md#preguntas-para-la-guía-de-windows) separan lo que falta observar de lo leído en los ejecutables.

### Propuestas de Claude

Las propuestas del plan original se aprobaron sin discutirlas punto por punto. Se ajustan con las pruebas. La recarga agrega propuestas técnicas. Las dos decisiones de juego sobre el Zen, aprobadas el 2026-12-23, figuran en [Qué aprueba este plan](#qué-aprueba-este-plan).

| Tema | Propuesta | La otra opción |
|---|---|---|
| Cómo se prende el PvP | `[world] pvp` es obligatorio, sin valor por defecto. Nadie abre un mundo con PvP por olvido | Que falte quiera decir sin PvP |
| Guardias en un mundo sin PvP | No persiguen a nadie. Es mi lectura de «los asesinos juegan normal» de [subservidores](../subservidores.md#asesinos-en-un-subservidor-sin-pvp) | Que persigan igual a forajidos y asesinos, como el 1.02i |
| El azar | `game` recibe un dado como dato en cada vuelta. `mu-world` lo implementa con `rand`. Las pruebas usan un dado guionado | Un generador con semilla dentro de `game`. Evita la dependencia, pero `game` pasa a ser dueño del azar |
| Dónde corre la fórmula de XP | Fuera del hilo del mundo, en un trabajador con cola acotada. La XP llega una o dos vueltas después de la muerte (50 a 100 ms) | En el hilo del mundo, con tope de instrucciones. Es repetible y sin demora, pero una regla lenta frena todos los mapas. La medición de la tarea 14 puede dar vuelta esta elección |
| La regla falla o la cola está llena | Esa muerte no da XP. Se registra y se cuenta en la pantalla del mundo | Una copia de la fórmula en Rust como reserva. Son dos fórmulas que pueden divergir |
| Preparación y publicación | Un PR para validar al arrancar (15a) y otro para publicar (15b). El hilo del mundo publica también los kits de S3 | Un PR para todo. Evita coordinar dos entregas, pero junta los riesgos del arranque y los de la consola |
| Una segunda orden `reload` | Una sola operación por mundo desde la lectura hasta la respuesta, compartida con la revisión y la activación de kits. El operador sabe enseguida si debe repetirla | Una cola acotada con una clave para el límite. Permite esperar, pero puede aplicar una lectura ya reemplazada por otra |
| Argumentos de `reload` | Mostrar `usage: reload` y rechazar la orden, como hace `panel` si recibe argumentos. Un error al escribir no cambia la economía | Ignorarlos como en `mu-login`. Conserva el hábito del operador, pero puede aplicar un cambio por error |
| Lectura de la recarga | Una tarea aparte sin plazo adicional. Rigen los límites de MUna y el mundo sigue atendiendo a los jugadores | Fijar otro plazo en la configuración. Acota la espera del operador, pero no asegura que termine la lectura |
| Selección de la base | Si cambia `world.game_profile`, `world.generation` o la ruta de `world.content_settings`, esperar al reinicio para publicar todo junto | Aplicar las tasas y reglas sobre la base anterior. Mezcla dos configuraciones |
| Cambios en la generación y en los permisos | Guardar un resumen por archivo que deba compararse con el arranque. Los cambios de formato fuera de lo recargable también avisan | Conservar otra generación y comparar sus estructuras. Ocupa más memoria y exige definir igualdad para cada tipo |
| Activar módulos sin límites vigentes, cambiar de modalidad de cobro o habilitar o quitar un modo de `/move` | Esperar al reinicio con el conjunto entero. Se conserva la política del mundo | Aplicar los límites nuevos en caliente obliga a coordinar los cupos y las operaciones en curso |
| Cuenta regresiva de `shutdown N` | Al aceptarla, invalidar la vista previa, cancelar lo pendiente y rechazar `reload`, `muna check` y `muna apply` durante la cuenta. Conservar los resultados ya publicados | Dejar terminar la pendiente. Puede cambiar la economía justo antes del cierre |
| Resultado de la recarga | Indicar si cambiaron las tasas, las reglas o ambas. Mostrar las tasas anteriores y nuevas, la vuelta y el tiempo del mundo. Se puede ubicar qué muertes alcanzó el cambio | Mostrar solo las tasas nuevas. Es más corto, pero obliga a buscar el valor anterior en el registro |
| Tasas de cada muerte | Copiar los tres números en `Kill` y conservar la revisión de MUna en `mu-world` al confirmar la muerte. Sortear el botín en esa vuelta. Solo el importe de Zen espera la propuesta | Esperar a la XP para sortear. Una regla lenta demora también el ítem |
| De dónde sale el Zen de un monstruo | **Aprobado.** De la XP base por `zen_amount_multiplier`. En individual se suman las partes base positivas antes de la tasa y del bono de XP. Así, subir la tasa de XP deja el Zen igual | El 1.02i usa la XP ya otorgada en individual. Cambiar la tasa de XP también cambia la cantidad de Zen |
| Monstruos que nadie ve | Al salir el último observador se suspenden las decisiones. El recorrido iniciado puede terminar y el reloj de reaparición sigue activo, como en [OpenMU](../evidencia/etapa-4.md#openmu) | El 1.02i también decide sin observadores. Puede dispersar un grupo antes de que llegue el primer jugador |
| Cómo busca caminos un monstruo | El caminante del 1.02i reescrito en `game`: voraz, con retroceso y 15 nodos como máximo. No se suma `pathfinding` | A* con `pathfinding`. Da mejores caminos, pero los monstruos se moverían distinto que en el original y es una dependencia más |
| Ritmo de los monstruos | Deciden en un pulso de 500 ms y avanzan su camino en uno de 300 ms, como el 1.02i. Los dos números salen del perfil | Decidir en cada vuelta de 50 ms. Reaccionan hasta 450 ms antes que en el original |
| Cuántos niveles sube una muerte | Uno, y la XP que sobra se pierde, como el 1.02i | Subir todos los niveles que alcance la XP. Con tasas altas cambia el ritmo del juego |
| Guardado de consumibles y desgaste | Se confirma cada unidad de poción o munición antes de aplicar el efecto. El desgaste se guarda con el progreso periódico y las reparaciones se confirman en el momento | La propuesta inicial difería el guardado de las unidades restantes |
| Tope de nivel y puntos por nivel | **Decidido el 2026-12-23.** Los puntos son un dato configurable por clase y tramo de nivel, con una regla opcional de MUna para lo complejo. El tope de nivel también es un dato: 400 de entrada | Constantes en Rust |

## Qué aprueba este plan

`AGENTS.md` pide preguntar antes de sumar una dependencia o de cambiar el esquema o la tabla de arquitectura. **El merge de este plan aprobó lo de esta lista, y nada más.** Lo que aparezca después se pregunta.

| | |
|---|---|
| Programas y crates | Ninguno nuevo |
| Dependencias | `rand` 0.10, solo en `mu-world`. `criterion` 0.8 como dependencia de desarrollo para las mediciones. Cada una pasa `cargo deny check` en el PR que la trae |
| MUna | Un contrato nuevo de fórmula para la XP de monstruos y la actualización de la revisión fijada en `apps/mu-world/Cargo.toml`. El contrato se escribe primero en el repositorio de MUna. Autorizado por Emanuel el 2026-12-23: el contrato separado `MUna.on_stat_points`, en un PR propio de MUna, con `class`, `level` y `default_points` como entradas |
| Esquema | La tabla `character_skills` del [borrador](../sql/schema_draft.sql). Desde el 24 de diciembre guarda la clave de la habilidad y no su número ([qué aprueba el plan del catálogo](2026-12-24-catalogo-de-datos.md#qué-aprueba-este-plan)). Valores nuevos en las listas `CHECK` que ya existen en `applied_operations` e `item_history`, si los piden el botín, el consumo o la reparación. Cada cambio llega en la migración de su tarea. La reputación no pide esquema: `reputation`, `murder_count` y `reputation_progress` ya existen |
| Tabla de `AGENTS.md` | La descripción de `game` suma monstruos, combate, habilidades y grupos. Las dependencias entre capas no cambian |
| Configuración | Carpeta `profiles/` en la generación, y `game_profile` y `pvp` obligatorios en `[world]` |
| Datos del juego en el repositorio | Lo que Emanuel [decidió](#decisiones) el 2026-12-22: monstruos y apariciones de Lorencia y Noria, habilidades de las clases del 1.02i y los ítems que pueden caer |

Se propone además configurar los presupuestos de la fórmula y la espera de su respuesta en la tarea 14, el extra fijo de dinero en la 18 y los plazos propios del Zen en la 19. El porcentaje adicional de dinero no se configura: sale del equipo del rematador. Sus valores de ensayo no fijan límites de producción.

**Decisiones de juego aprobadas por Emanuel el 2026-12-23.** La base quedó como se propuso. En la cantidad de montones se eligió la otra opción.

| Tema | Propuesta | La otra opción |
|---|---|---|
| Base del Zen de grupo | **Aprobada el 2026-12-23.** Usar `party_total` antes de porcentajes, reparto, topes, tasas y bonos, como en F82. Con total 24, partes de 14, tasa de Zen 1 y sin bono de dinero da 31. El total existe aunque el rematador quede fuera | Tomar la parte del rematador da 21 y deja sin base una muerte en que no participa del reparto |
| Cantidad de montones | Como máximo un montón ordinario. Simplifica el sorteo y la recogida, pero se pierde el premio adicional de F83 | **Aprobada el 2026-12-23, distinto de lo propuesto.** Reproducir también la oportunidad de cuatro montones extra, incluso si cayó un ítem. Con base de 24 y tasa 1 pueden sumar 96 más. Hay que sortear su ubicación y gestionar hasta cuatro caídas adicionales por muerte |

El plan aprobado separa las tasas y deja la muerte sin XP si falla la regla o se llena la cola. Exige [descartar la propuesta entera](https://github.com/GenmuOnline/mu-server/blob/3a430d53a1e597c739aaa30a6faedc33b5331239/docs/specs/planes/2026-12-22-etapa-4-combate.md#L354-L358) si aparece un destinatario ajeno a la muerte o una parte negativa o no numérica, y [entregar XP una vez por destinatario elegible](https://github.com/GenmuOnline/mu-server/blob/3a430d53a1e597c739aaa30a6faedc33b5331239/docs/specs/planes/stage-4-monster-rewards.md#L50). Esta revisión concreta ese contrato: también se descarta la propuesta entera si falta un elegible o se repite un destinatario. El [cálculo del Zen](stage-4-monster-rewards.md#importe-del-zen-ordinario) conserva el orden de los adicionales del 1.02i.

## Reglas para todas las tareas

Valen las de la [etapa 3](2026-12-17-etapa-3-items-y-guardado.md#reglas-para-todas-las-tareas). Se agregan:

- `game` no conoce el reloj ni el azar: recibe el instante y el dado en cada llamada. Ninguna prueba de `game` usa azar real.
- El hilo del mundo no espera a MUna, a la base ni a la red. Una respuesta tardía se aplica solo si el personaje, su sesión y la muerte que la pidió siguen siendo los mismos.
- Todo número de combate sale de los catálogos, del perfil de juego o de la configuración: daños, tiempos, alcances, probabilidades y topes.
- Los valores esperados de una prueba salen de `docs/specs/evidencia/etapa-4.md`, que trae la tarea 1. Ejecutar el código nuevo para obtenerlos no vale.
- Una cuenta que en el 1.02i trunca, se trunca acá en el mismo paso. Un desborde es un error con su origen, nunca un valor que da la vuelta.
- `world_thread.rs` y `presence.rs` ya pasan las 1.400 líneas. Lo nuevo va en módulos propios y en esos dos archivos solo se agrega el cableado.
- Cada diferencia deliberada con el 1.02i entra en [differences.md](../../differences.md) con su prueba, en el PR que la introduce.
- Antes de usar una API de `rand`, `criterion`, `mlua` o `sqlx`, consultar su documentación con Context7. Antes de abrir cada PR, pasar la skill `rust-review`.

## Números iniciales

Las citas `archivo.cpp:línea` son del GameServer reconstruido, en [`gameserver/src/reconstructed/win32-vc6`](https://github.com/EmaNLJN/mu-server-repack-research-102i/tree/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6) del commit `7253ea15`. La tabla distingue los valores leídos en el fuente y los archivos de datos de la decisión de Emanuel para el perfil inicial `repack-1.02i`. La [evidencia de la tarea 1](../evidencia/etapa-4.md) detalla qué se pudo contrastar con el ejecutable y la captura.

| Qué | Valor | De dónde sale |
|---|---|---|
| Pulsos de los monstruos | **Leído.** Decisión cada 500 ms, revisión del avance cada 300 ms y actualización de estados cada 1000 ms | [F03](../evidencia/etapa-4.md#monstruos-tiempos-y-contribuciones), R (reconstruido) `GameServer.cpp:133–142,367–383` |
| Paso de un monstruo ordinario sin efectos | **Leído.** Hay que superar el intervalo desde que preparó el camino o dio el último paso. Base de 400 ms, multiplicada por 1,3 en diagonal. **Deducido.** Más de 400 ms en recta o de 520 ms en diagonal | [F129](../evidencia/etapa-4.md#caminata-del-personaje), G (descompilado) `459e80:13–55, 4077d0:71–85`, I (integrado) `gObjMonster.cpp:1920–1934` |
| Camino de un monstruo | **Leído.** El 15 de la [propuesta original](#propuestas-de-claude) es el umbral de fallo, incluso al agregar el destino. **Deducido.** Máximo efectivo de 14 nodos contando origen y destino, 13 pasos | [F03](../evidencia/etapa-4.md#monstruos-tiempos-y-contribuciones), G (descompilado) `445cc0:17–50`, I (integrado) y R (reconstruido) `PATH.h:16,203–248` |
| Bull Fighter (0) | **Leído.** Atributo 2, nivel 6, vida 120, daño 19 a 26, defensa 6, defensa mágica 0, puntería 30, esquive 6, radio de movimiento 3, tipo de ataque 0, alcance 1, vista 5, paso 400 ms, ataque 1600 ms, reaparición 10 s. Divisores de ítem y Zen 130 y 10, nivel máximo de ítem 5, habilidad 0, resistencias 0/0/0/0 | [F01](../evidencia/etapa-4.md#monstruos-tiempos-y-contribuciones), D `Monster.txt:18–19` |
| Aparición del Bull Fighter en D:300 | **Leído.** 15 altas, distancia 5 desde el origen de cada monstruo. **Deducido.** En el 1.02i solo sale (180,127). En el mundo jugable se incluyen también (180,128), (181,127) y (181,128) | [F04](../evidencia/etapa-4.md#monstruos-tiempos-y-contribuciones) y [F128](../evidencia/etapa-4.md#nacimiento-y-reserva-de-celdas), D `MonsterSetBase.txt:300` |
| Orientación al nacer en el 1.02i | **Leído.** Solo con `FF` (−1) se sortea `r % 8` para la primera alta y de nuevo para cada réplica. Cualquier otro byte se copia, incluido `FE` (−2) | [F128, dirección](../evidencia/etapa-4.md#nacimiento-y-reserva-de-celdas), I (integrado) `MonsterSetBase.cpp:214–218,220–231,247–248` |
| Reaparición de un monstruo | Su tiempo de reaparición más 1 s | `user.cpp:1979` y `:9256` |
| Lista de atacantes de un monstruo | 40 | `gObjMonster.cpp:291-356` |
| Fallo con puntería positiva mayor o igual al esquive | `(2 × r) % puntería < esquive` | [F21 y F22](../evidencia/etapa-4.md#atributos-y-golpe) y [cálculo de acierto](../../../crates/game/src/combat/hit.rs) |
| Fallo cuando la puntería es menor | 97 %. El 3 % que acierta hace el 20 % del daño | `ObjAttack.cpp:359-365` y `:443-445` |
| OpenMU, la misma cuenta | 3 % si defensa ≥ ataque. En otro caso, `1 − defensa / ataque` | [`AttackableExtensions.cs`](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/AttackableExtensions.cs#L939-L966) |
| Daño base del Dark Knight | Entre fuerza / 7 y fuerza / 4 | `ObjCalCharacter.cpp:14-200` |
| XP base de un monstruo | `(nivel + 10) × nivel / 4`, con ajuste si el jugador lo supera por más de 10 niveles y un extra al azar de hasta la mitad | `user.cpp:5380-5424` |
| Tasas de prueba de la VM | `AddExperience = 2500`, `ItemDropPer = 70` | `commonserver.cfg:10` y `:34` de la VM |
| Perfil inicial `repack-1.02i` | XP ×1000, umbral de botín común 30 (factor `30/70`) y Zen ×2500 independiente | [Valores confirmados por Emanuel el 2026-12-22](stage-4-monster-rewards.md#configuración-de-etapa-4) |
| Subida de nivel | Un nivel por muerte, la XP queda en el umbral. Tope 400. 5 puntos, 7 el Magic Gladiator en la base; el perfil jugable usa la [tabla de la tarea 15](#15-entregar-xp-y-subir-de-nivel). Vida y maná completos | `user.cpp:3457-3499` |
| Reaparición del personaje | Mínimo de 5 s en el perfil inicial. Un cobro de Zen pendiente demora el regreso | [Reaparición](#12-morir-y-reaparecer) y [confirmación del cobro](../perdida-de-zen.md#si-postgresql-no-confirma-el-cobro) |
| XP que pierde al morir | 0 hasta el nivel 5. 2 % del tramo del nivel hasta el 220. 1 % después. Nunca baja de nivel. Es la fila de `ApplyHeroSystem = 1`, que carga la VM. Sin él son 4, 3, 2 y 1 % | `user.cpp:4330-4382`, `commonserver.cfg:140` |
| Zen al morir por un monstruo | Mochila al 1 % en niveles 1–99, 2 % en 100–199, 0 % en 200 y 3 % desde 201. Los baúles empiezan en 0 % | `user.cpp:4387-4430` para los tramos y [perfil jugable](../../../generations/season-1/profiles/repack-1.02i.toml) para los saldos |
| Ítem que tira al morir | 1 de cada 32 muertes, de una casilla al azar de la mochila. Sin `ApplyHeroSystem`, 1 de cada 16 | `user.cpp:4240-4326` |
| Ruta Excelente del botín | Entra 1 de cada 60 muertes | `gObjMonster.cpp:3218` |
| Opciones de un ítem común | Habilidad 6 %, suerte 4 %, adicional 4, 8 o 12 % según un sorteo de tres | `gObjMonster.cpp:3305-3336` |
| Montón ordinario de Zen en el original | En individual suma los abonos positivos de XP. En grupo multiplica el total común por la tasa de XP y trunca. Sin ítem, con base positiva y `rand() % MoneyRate < 10`, suma el porcentaje de dinero y 7 y trunca | [F82–F84](https://github.com/GenmuOnline/mu-server/blob/f645581777c87306873d6d95ca9264f92c1c5e99/docs/specs/evidencia/etapa-4.md#L301-L303) |
| Prioridad y vida del botín | Equipo: 30 s de prioridad en la VM y 60 s de vida en la imagen A. Zen: 0 s y 30 s. El original retira en un barrido posterior | [F85](https://github.com/GenmuOnline/mu-server/blob/f645581777c87306873d6d95ca9264f92c1c5e99/docs/specs/evidencia/etapa-4.md#L304) |
| Grupo | Cinco miembros. Diferencia de nivel de 130 como máximo. Invitación de 5 s | `Party.cpp`, `protocol.cpp:4101-4284` |
| XP de grupo, por miembros cerca | 120, 150, 170 y 190 % para 2, 3, 4 y 5. Con Dark Wizard, Dark Knight y elfa juntos: 200, 230 y 260 % para 3, 4 y 5 | `user.cpp:5571-5632` |
| Alcance del grupo para la XP | Mismo mapa y menos de 10 celdas | `user.cpp:5551-5693` |
| TrinityCore, las mismas dos cosas | Incluye al autor y a los compañeros vivos dentro del radio, con el límite incluido. El valor inicial es 74 y las mazmorras tienen una regla propia. Bono de 1,166 con 3 y 1,3 con 4 | [`KillRewarder.cpp`](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/game/Entities/Player/KillRewarder.cpp#L86-L99), [`Formulas.h`](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/game/Miscellaneous/Formulas.h#L207-L229) |
| Quiénes pueden pelear entre sí | Los dos por encima del nivel 5, fuera de zona segura y en un mundo con PvP | `ObjAttack.cpp:167-241` |
| Defensa propia | 30 s desde el último golpe elegible. Hasta 5 a la vez. Retiro en el primer barrido estrictamente posterior | [F65–F66](../evidencia/etapa-4.md#muerte-reputación-y-defensa-propia) |
| Reputación por asesinatos | 1 advertido, 2 forajido, 3 o más asesino, con tope de 100. Matar a un asesino de nivel mayor que 20 resta uno, hasta −3 | `user.cpp:4048-4162` |
| Limpieza de la reputación | Baja un asesinato cada 3.600 puntos con más de 3, y cada 10.800 con 3 o menos. Suman el tiempo jugado por `PKTIME`, que es 10 en la VM, y el nivel de cada monstruo muerto | `user.cpp:4520-4615`, `:5778`, `:9836` |
| Ítem que tira quien muere por otro jugador | Según el grado efectivo de la víctima: 1 de cada 64, 32, 16, 8, 4 y 2 para grados 1 a 6. Con `ApplyHeroSystem = 1` el común guardado carga como grado 2. Desde advertido se prueba primero el equipo. Con `PKItemDrop = 0`, como en la VM, el grado 4 o mayor del matador veta la caída después del dado inicial y antes de sortear casilla | [F58–F60](../evidencia/etapa-4.md#muerte-reputación-y-defensa-propia) |
| Quien muere por otro jugador | No pierde XP ni Zen | `user.cpp:4327-4328` |
| Guardias | Atacan a forajidos y asesinos a su vista y fuera de zona segura | `gObjMonster.cpp:761-800` |
| Forajidos y asesinos ante un NPC | Al asesino no lo atiende, y al forajido según el tiempo que le falte limpiar. El asesino tampoco se traslada por comando | `NpcTalk.cpp:173-190`, `GMMng.cpp:400` |
| Duelo | El repack incluye código de duelo. Falta comprobar su activación. Queda fuera de la etapa | [F71](../evidencia/etapa-4.md#muerte-reputación-y-defensa-propia) |
| Control de velocidad de ataque | Dos golpes de reserva. Intervalo de 800 ms menos 5,33 por punto, mínimo de 200 ms. `observe` registra los excesos y `limit` descarta los golpes sin saldo | [Decisión sobre la cadencia](../evidencia/etapa-4.md#control-de-velocidad-del-golpe-básico) |
| XP y daño en sus paquetes | En el original, el aviso de XP transmite los 16 bits bajos. `D7` solo conserva el daño hasta 4095. En [nuestro servidor](../../differences.md) el daño se limita a 65 535 al enviarlo y el tipo ocupa otro byte | [P02, P03 y P07](../evidencia/etapa-4.md#paquetes) |

**Tres precisiones de la tarea 1.**

- Para comprobar cómo muestra el cliente una XP mayor que 65.535 sirve una base de 100. Con una base de 24, el perfil inicial da 24.000 y la tasa del archivo de prueba de la VM da 60.000 ([F47–F48](../evidencia/etapa-4.md#experiencia-nivel-y-puntos)).
- Para el Bull Fighter, [F08](../evidencia/etapa-4.md#monstruos-tiempos-y-contribuciones) deduce 2000 ms entre decisiones de ataque: el plazo de 1600 ms se cumple al cuarto pulso regular de 500 ms si el blanco sigue en alcance y no hay demoras ni interrupciones. Queda pendiente medir el intervalo entre daños.
- El fuente reconstruido usa `15` para el pedido de golpe y el envío de daño. En la captura, el pedido llega como `A4` y el daño sale como `D7` (P02–P03).

## Casos para la revisión

| Si ocurre esto | Resultado exigido | Tarea |
|---|---|---|
| Llega un golpe para un monstruo que murió en esa misma vuelta, o que ya reapareció con el mismo número | El golpe no daña al nuevo y la muerte anterior no se resuelve dos veces | 8, 9 |
| La XP calculada llega cuando el personaje cambió de mapa, perdió la conexión o salió | Se aplica si el personaje sigue en la memoria del mundo con la misma sesión. Si no, se descarta y se cuenta. Nunca cae en otro personaje | 15 |
| El módulo compila pero falla al invocarlo o el kit pide un ítem que aún no existe en el mundo | Falla la preparación entera. El diagnóstico identifica el origen. El mundo en marcha conserva tasas y reglas | 15a, 15b |
| Se preparan las tasas y las reglas, se confirma una muerte, se publica el cambio y después llega en plazo la propuesta de MUna | La muerte conserva sus tres tasas y su revisión de la regla, también en grupo. El primer combate de la vuelta de publicación ya usa las nuevas | 15b, 18, 27 |
| Una recarga coincide con una activación de kits o con el apagado | Solo el hilo del mundo publica. La consola conserva el resultado real aunque se pierda la respuesta del hilo | 15b |
| La regla de XP falla, su cola se llena o se vence la espera | El mundo sigue. La muerte queda sin XP y se cuenta. Si se sorteó Zen se pierde y se cuenta una sola vez, aunque llegue una respuesta tardía | 14, 18 |
| El jugador muere con una tienda, el baúl o un comercio abiertos | La ventana se cierra y la operación en curso termina con las reglas de la etapa 3, sin perder ni duplicar | 12 |
| Cae botín en un mapa con el piso lleno | La caída se descarta y se cuenta. Nunca desplaza un ítem que tiró un jugador | 18, 19 |
| Le pegan a un personaje sin conexión hasta matarlo | Recibe las penalidades y su guardado de salida las incluye | 10, 12 |
| Un cliente manda golpes más rápido que su velocidad de ataque | Los golpes de más no hacen daño. Al repetirse se corta la conexión | 35 |
| Dos jugadores se matan en la misma vuelta | Mueren los dos. Cada muerte se resuelve una vez y la reputación de cada uno cambia una vez | 30, 32 |
| Un jugador corta la conexión para escapar de otro jugador o de un guardia | Sigue 60 s en el mundo, le pueden pegar y matar, y su guardado de salida incluye la muerte y la reputación | 29, 34 |
| Un miembro del grupo está en otro mapa, lejos o sin conexión | Conserva su lugar. No recibe XP ni tiene prioridad sobre el botín | 27, 28 |
| El mundo se cae entre subir de nivel y el guardado del hito | Al volver el personaje tiene el último estado confirmado completo: nivel, XP y puntos del mismo guardado | 15, 16 |

## A. Referencia y base

### 1. Traer la evidencia del combate

**Archivos.** `docs/specs/evidencia/etapa-4.md`, `tests/fixtures/gameserver/` y, si hace falta, una nota en [`gameserver.md`](../evidencia/gameserver.md). Sin código.

- [x] La [tabla P01–P47](../evidencia/etapa-4.md#paquetes) identifica función, sentido, códigos, largos, cifrado y respaldo de cada variante.
- [x] La captura C contiene 553 envíos del servidor y 129 del cliente. Se incorporaron [44 archivos de ejemplo](../../../tests/fixtures/gameserver/) para 54 envíos de combate.
- [x] Las [cuentas para las pruebas](../evidencia/etapa-4.md#cuentas-para-las-pruebas) documentan las fuentes y las deducciones sobre combate, recuperación, equipo, contribuciones y habilidades.
- [x] Las [tres preguntas del plan](../evidencia/etapa-4.md#las-tres-preguntas-del-plan) tienen respuesta hasta donde permiten las fuentes. Las mediciones faltantes están en la lista para Windows.
- [x] La [comparación con otros servidores](../evidencia/etapa-4.md#comparación-con-otros-servidores) enlaza revisiones concretas de OpenMU, TrinityCore y AzerothCore.

### 2. Recibir el azar como dato

**Archivos.** `crates/game/src/dice.rs` y `lib.rs`. `apps/mu-world/src/simulation.rs` y un módulo `dice.rs`. `Cargo.toml` del workspace y de `mu-world`.

**Interfaz.** `pub trait Dice { fn roll(&mut self, sides: NonZeroU32) -> u32; }` devuelve un valor entre 0 y `sides − 1`, igual que `rand() % sides`. `World::advance` recibe `&mut dyn Dice`. `mu-world` lo implementa con `rand::rngs::StdRng` sembrado por el sistema. Cada crate define dentro de sus pruebas los dados que necesita: en esta tarea, el que entra en pánico si lo tiran; el guionado, en la primera prueba que pida valores fijos.

La [prueba de la tarea 6](../../../crates/game/tests/monster_wandering.rs#L338) reproduce los mismos hechos con el mismo dado guionado, reloj y órdenes.

- [x] El [dado de `mu-world`](../../../apps/mu-world/src/dice.rs#L49-L60) respeta el intervalo en 10.000 tiradas de 1, 2, 100 y 32.768 caras.
- [x] Las [pruebas de arquitectura](../../../tests/architecture/tests/dependencies.rs#L151-L169) comprueban que `game`, `protocol` y `obfuscation` siguen sin depender de `rand`.

### 3. Resolver el perfil de juego y las tasas

**Archivos.** `crates/content/src/profile.rs` y `generation.rs`. `generations/season-1/profiles/repack-1.02i.toml`. `apps/mu-world/src/config.rs`. `config/mu-world.example.toml` y `config/content.example.toml`.

**Interfaz.** Cada mundo declara `world.game_profile`. El ejemplo usa `repack-1.02i`. [`GameRules`](../../../crates/content/src/profile.rs) reúne las tasas, el botín, los monstruos, el ataque, la recuperación y la muerte. Cada campo se resuelve en el orden generación, perfil y ajustes del mundo.

- [x] Las [pruebas de tasas](../../../apps/mu-world/src/config/startup_tests/game_profile.rs#L64-L114) comprueban herencia y reemplazos por campo entre mundos. Los valores negativos o no finitos se rechazan con su origen.
- [x] Las [pruebas de botín](../../../apps/mu-world/src/config/startup_tests/game_profile.rs#L335-L417) cubren los plazos de 30 y 60 s, el acceso por mundo y la coincidencia de reglas Excelente y por ítem. También se validan los [plazos y sus límites](../../../apps/mu-world/src/config/startup_tests/game_profile/loot.rs). Los plazos propios del Zen corresponden a la tarea 19.
- [x] El [arranque](../../../apps/mu-world/src/config/startup_tests/game_profile.rs#L633-L720) rechaza perfiles ausentes o desconocidos e identifica el origen de `rewards.events`.

## B. Monstruos

**Referencia de las pruebas de las tareas 4 a 6.** Emanuel declaró el 2026-12-22 que la referencia es el proceso que atendió la captura C. En la [carga inicial reconstruida](../evidencia/etapa-4.md#contraste-de-instalaciones), D coincide en 27 de 27 pares de clave y tipo de C y la copia de la VM (V) en 0 de 27. Las pruebas usan `Monster.txt` y `MonsterSetBase.txt` del [paquete extraído D](../evidencia/etapa-4.md#procedencia-de-los-datos) como hipótesis histórica. Incluso intercambiar D:295 y D:296 conserva las 27 coincidencias. Quedan sin identificar los archivos efectivos de C y las posiciones y orientaciones de esas altas.

**Mundo jugable.** El 2026-12-22 Emanuel eligió por ahora `Monster.txt` y `MonsterSetBase.txt` de D para Lorencia y Noria. También decidió conservar `FE` al importar las 120 altas de D:296–303. En cada anuncio P01 se envía `E0` mientras conserven la orientación inicial y la nueva dirección cuando cambie. Ver [la lectura de ambos ejecutables](../evidencia/etapa-4.md#nacimiento-y-reserva-de-celdas). La elección de ítems y habilidades queda aparte.

**Decisión del 2026-12-23.** Emanuel eligió seguir a [OpenMU](../evidencia/etapa-4.md#openmu) en la ubicación al nacer, la ocupación durante el movimiento y la actividad fuera de vista. Se mantienen el catálogo de D, el orden, las cantidades, la orientación y los tiempos del perfil. La misma regla de área alcanza las 26 filas. Por ejemplo, el único Red Dragon de D:329 tiene cuatro posiciones posibles.

| Tema | Mundo jugable | Contraste con el 1.02i |
|---|---|---|
| Nacimiento | Ordenar cada eje e incluir sus dos extremos. Sortear cada alta por separado. Pueden coincidir varias en la misma celda | D:295–303 sigue dando 135 altas. En vez de nueve puntos hay ocho áreas de 2 × 2 y una de 2 × 34 |
| Ocupación | Consultar el terreno fijo. Un monstruo puede elegir o cruzar una celda donde haya un personaje, un NPC u otro monstruo | El original marca el destino y borra el bit del origen aunque queden otros |
| Observadores | Al perder el último, suspender las decisiones nuevas. Un camino activo puede terminar. Al recuperar uno, reanudar sin acumular turnos. Para el primer turno se conserva el pulso de F07. OpenMU usa la demora de ataque más 0–99 ms | En el original puede haber nuevos recorridos antes de que llegue un jugador |

Ver [nacimiento y reserva](../evidencia/etapa-4.md#nacimiento-y-reserva-de-celdas) y [efecto sobre las claves](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L156). Cada diferencia se anota con su prueba en [differences.md](../../differences.md) en el PR que la implemente.

### 4. Cargar monstruos y apariciones

**Archivos.** `crates/game/src/monster.rs`, `crates/content/src/{generation.rs,monsters.rs,spawns.rs}`, `crates/content/examples/import_monsters.rs` y `generations/season-1/content/{monsters.toml,spawns.toml}`.

**Importación.** Conservar las 26 filas de la sección 1 de D para los mapas 0 y 3 en el orden original, con sus extremos, orientaciones y cantidades. Importar las 18 especies referenciadas. Verificar 516 altas en Lorencia y 415 en Noria. Las 28 altas de la sección 3 de estos mapas corresponden a los [dorados de la etapa 5](#orden-y-alcance). Probar el nombre de Goblin con el byte `B0` de D:54 y el Red Dragon de D:191 con 9.999.999 de vida y 200.000 de daño máximo.

**Interfaz.** `game::MonsterKind` lleva clave, número del cliente, atributo de la especie (`Attribute`), nivel, vida, daño mínimo y máximo, defensa, defensa mágica, puntería, esquive, radio de movimiento, tipo y alcance de ataque, vista, intervalo de paso y de ataque, reaparición, `item_rate`, `money_rate`, nivel máximo de ítem, habilidad y resistencias.

`game::Spawn` lleva la clave del monstruo, el mapa, una celda o un área, la distancia desde el origen (`m_Dis`), la orientación y la cantidad. La orientación distingue sorteo por alta (`FF`) de valor fijo. `FE` es fijo y se guarda separado de las ocho direcciones de movimiento. `Generation` suma `monsters` y `spawns`. La migración 0010 conserva el orden e identifica cada zona. El mundo lee la última revisión de su generación en PostgreSQL al arrancar. Si falta la publicación de Season 1, falla el arranque. Las demás generaciones sin publicación cargan sin monstruos. Para la conversión de archivos se sigue exigiendo el par. El importador sigue el modelo de [`import_terrain.rs`](../../../crates/content/examples/import_terrain.rs).

Los campos `item_rate` y `money_rate` del catálogo admiten enteros sin signo de 32 bits. Al cargar el catálogo, `content` aplica `max(1, valor)` a los divisores `item_rate` y `money_rate`. Es el mismo mínimo que aplica el 1.02i al usarlos ([F78](https://github.com/GenmuOnline/mu-server/blob/ad53f689710dce161f12ca40f1af9a1cc8ebc342/docs/specs/evidencia/etapa-4.md#L334)); adelantarlo a la carga conserva el resultado. El multiplicador de importe del mundo se resuelve aparte.

- [x] El catálogo cargado trae al Bull Fighter con los valores de [Números iniciales](#números-iniciales) y a la araña con nivel 2 y vida 40.
  Comprobar los tipos 0 y 3 de [F01](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L187) y distinguir en el primero el atributo 2 y el radio 3 de la distancia 5 de [D:300](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L191).
- [x] [Lorencia en D, F02](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L244-L253): 60 Bull Fighter, 45 Hound, 30 Skeleton, 175 Budge Dragon, 80 Spider, 60 Elite Bull Fighter, 20 Lich, 15 Giant, 15 Thunder Lich, 15 Hell Hound, 1 Red Dragon y ningún guardia de tipo 249.
- [x] [Noria en D, F02](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L254): los tipos 26 a 33 dan, en orden, 45, 0, 65, 55, 55, 70, 70 y 55 altas.
- [x] Al expandir [D:295–303, F128](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L218-L228) sin modificar las cantidades y con el dado guionado, la fila 295 (−1) consume 15 sorteos de orientación. Las filas 296 a 303 (−2) no consumen ninguno y dan 120 copias de `FE`.
- [x] Se acepta el Hound de [D:326, F128](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L238) con distancia 30. El original admite 17.990 de 20.038 celdas. El mundo jugable admite 18.266 de 20.358 en `[8,94] × [11,244]`. La carga valida el área aunque después fallen los 100 intentos de ubicarlo.

**Validación del mundo.** Probar cada rechazo por separado a partir de [F01](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L187) o de [D:326](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L238). En cada eje recorrer desde el menor extremo hasta el mayor, ambos incluidos. Dos puntos iguales definen una sola celda. Exigir al menos una celda de terreno fijo `00`. Un `02` escrito en el mapa es terreno bloqueado para el monstruo. Dos altas en el mismo punto válido no modifican el terreno. Probar por separado (8,11) con `04` y (77,146) con `01` en Lorencia.

- [x] Se rechazan con archivo y clave una clave o número de monstruo repetido, una aparición con monstruo o mapa desconocido, un área sin celdas aptas para nacer y un intervalo en cero.
- [x] Cargar un catálogo con `money_rate = 0`. El monstruo queda con divisor 1. Conservar el caso para el sorteo de la tarea 18.

**Comprobación.** Las [pruebas del catálogo incluido](../../../crates/content/tests/season_1_monsters.rs) contrastan las especies y las 26 filas. Las [pruebas de carga](../../../crates/content/tests/monsters.rs) cubren los rechazos, las dos celdas de Lorencia y los divisores. Las [pruebas de importación](../../../crates/content/examples/import_monsters/tests.rs) comprueban la conversión y la escritura de ambos archivos. La aparición en pantalla corresponde a la tarea 5.

### 5. Poner los monstruos en el mundo y a la vista

**Archivos.** `crates/game/src/{monster.rs,world.rs,world/monsters.rs,world/viewport.rs,view.rs}`. [`protocols/custom-1.02.09/game/npcs-appear.toml`](../../../protocols/custom-1.02.09/game/npcs-appear.toml). `apps/mu-world/src/world_thread/monsters.rs`.

**Interfaz.** `MonsterId` es una clave de `slotmap`. `World::set_monsters(kinds, spawns, dice, limits)` ubica los monstruos al arrancar y devuelve la lista de altas omitidas. Cada omisión identifica la fila del catálogo y el número de ejemplar dentro de la fila para que `mu-world` pueda informar el fallo. `mu-world` reserva sus números de objeto por debajo de los de jugadores. El alta usa `Fact::MonstersAppeared { to, monsters }` y la salida de la vista, `ObjectsDisappear`. Al crear cada ejemplar se resuelve la vida con `spawn.life(kind)` y se conserva la identidad de la zona.

**Paquete.** Generalizar la definición existente de `NpcsAppear`. NPC y monstruos comparten un único mensaje `C2 13` del servidor al cliente, con registros de 16 bytes y orientación en +12. Conservar el ejemplo de NPC y agregar [la captura #20](../../../tests/fixtures/gameserver/server-monsters-appear-13.hex) como ejemplo de monstruos. Probar la lectura y la escritura de ambos. El [generador](../../../tools/protocol-gen/src/check.rs#L201-L233) rechaza dos listas de largo variable con ese mismo código y sentido.

**Nacimiento.** Cada alta usa el área inclusiva de la tarea 4. Por eje sortear `mínimo + r % (máximo − mínimo + 1)` con el ancho en al menos 16 bits. Para un punto probar una vez. Para un área probar hasta `[monsters].birth_attempts` pares. La generación incluida fija ese límite en 100. Si todos fallan, informar qué alta falló y omitirla como en [OpenMU](../evidencia/etapa-4.md#openmu). No mover las claves posteriores ni instalarla sobre un obstáculo. El [selector del 1.02i](../evidencia/etapa-4.md#nacimiento-y-reserva-de-celdas) queda como contraste.

**Vista.** Jugadores, monstruos, invocaciones, NPC e ítems comparten 75 lugares en la vista directa del jugador. Primero se recorren los ítems y después los demás objetos, cada lista por índice creciente. Cada par nuevo de índice y tipo ocupa el primer hueco. Una lista llena conserva las altas anteriores. Para cada objeto salvo ítems se intenta además anotar al observador en la lista inversa del observado ([admisión de P01, P41 y P43](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L85-L86)).

- [x] D:295–303 conserva 15 altas por fila, 135 en total. Con dados guionados comprobar las cuatro esquinas de D:300 y permitir que las 15 coincidan. D:298 abarca `[92,93] × [94,127]` y D:299, `[88,89] × [127,128]`. Ninguna se sale de su área para buscar una celda sin otros monstruos.
- [x] Con 100 pares de restos (0,0) en D:326, el Hound falla al arrancar. Verificar diagnóstico, ausencia del alta, estabilidad de las claves siguientes y terreno `04` intacto en (8,11). La tarea 9 prueba por separado el reintento de [F09](../evidencia/etapa-4.md#monstruos-tiempos-y-contribuciones) al reaparecer.
- [x] El mensaje compartido reproduce los bytes de [P01, captura #20](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L88): cabecera `C2`, código `13`, claves `02B4` y `02B5`. Con lugar en la vista del jugador, al entrar recibe exactamente una alta del monstruo. Repetir el [par de índice y tipo](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L85) no genera otra alta. Al alejarse, el jugador recibe la salida.
- [x] Con `FE` y sin cambio de dirección, `Dir << 4` deja `E0` en el byte +10 del registro interno y +12 del cable. Para el modelo ordinario se deducen 585° frente a 225° con `60`. No se comprobó en pantalla ([F128 y P01](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L228-L232)).
- [x] Con la vista vacía y 300 monstruos ordinarios elegibles, entran los primeros 75 por índice. [P01](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L35) mide `5 + 12n` bytes internos y `5 + 16n` en el cable: [905 y 1205](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L614). Fragmentar el envío no admite más monstruos.
- [x] Con un ítem elegible en la misma pasada entran el ítem y los [primeros 74 monstruos](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L86): P01 de 893/1189 bytes (interno/cable). [P43](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L99) va aparte: 13/16 con un ítem común y 14/16 si en su lugar hay una pila de Zen.
- [x] Si 21 jugadores admiten al mismo monstruo, su [lista inversa](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L85-L86) inicialmente vacía registra a los primeros 20. El jugador 21 conserva el alta directa.

**Comprobación.** Las [pruebas de nacimiento y vista](../../../crates/game/tests/monster_births.rs) cubren los extremos, las omisiones, los huecos de ambas listas, el movimiento simultáneo y los traslados con la vista llena. Se sortean las orientaciones de cada fila antes de ubicar a sus ejemplares. Este orden es una decisión de la simulación. La [prueba con PostgreSQL](../../../apps/mu-world/tests/behavior/monsters.rs) comprueba D:295–303 y D:326 en la primera revisión. Otra publicación coloca un monstruo en el límite y comprueba por TCP el alta, la reconexión y la baja.

Los [mensajes de 74 y 75 monstruos](../../../crates/protocol/tests/npcs_appear_wire.rs) y [el aviso de suelo](../../../apps/mu-world/src/world_thread/delivery.rs) se prueban en su formato de cable. Los tamaños internos describen el servidor original. La prueba de Zen usa un registro construido para comprobar el tamaño. Generar y recoger el botín de una muerte corresponde a las tareas siguientes.

### 6. Hacerlos deambular

**Archivos.** `crates/game/src/monster/{behavior.rs,path.rs}`. `crates/content/src/profile.rs`.

**Interfaz.** `GameRules.monsters` lleva `decision_milliseconds = 500`, `path_step_milliseconds = 300`, `path_nodes = 14`, `path_retreats = 9`, `rest_milliseconds = 500`, `stuck_milliseconds = 1000`, `destination_attempts = 10` y `diagonal_percent = 130`. `World::advance` separa las decisiones de los monstruos vivos y observados del avance de los caminos activos. Para decidir cuenta la vista directa de los jugadores conectados, incluso la del observador 21 que quedó fuera de la lista inversa. El personaje sin conexión conserva su lugar y su vista. En el pulso de decisión, si ya pasó al menos el plazo de la acción más la demora, decide y vuelve a contar desde ese instante ([F07](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L194)). Los observadores reciben el `Moved` que ya existe.

**Destino ordinario.** Por eje se suma `r % (2 × radio + 1) − radio` a la posición actual y se toma el byte. La distancia se mide desde el origen del monstruo. Salvo en emoción 1, se exige `m_Dis > 0` y `trunc(√(dx² + dy²)) ≤ m_Dis`. El destino ordinario requiere terreno fijo `00`. El original también comprueba la reserva dinámica ([F04](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L191)).

**Camino.** `path::walk(terrain, from, to, limits) -> Option<Path>` busca en forma voraz entre celdas de atributo 0 o 1 que todavía no marcó. Si se traba, retrocede. Agotar el camino o llegar al décimo retroceso hace fallar el primer intento. Tras un fallo, vuelve a buscar sin retroceder. Puede entregar un camino parcial hasta donde se trabe, siempre que tenga más de un nodo ([F03](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L190)).

**Ocupación.** El caminante consulta el terreno, como en [OpenMU](../evidencia/etapa-4.md#openmu). No agrega ni borra marcas por la presencia, el destino o la salida de actores. Los índices de vista siguen distinguiendo cada objeto. Se conserva la regla de paso por zona segura intermedia de F03. El [bit compartido del 1.02i](../evidencia/etapa-4.md#nacimiento-y-reserva-de-celdas) solo sirve para comparar.

**Avance.** El monstruo reinicia `PathTime` al preparar el camino y en cada paso. En el pulso de avance, con camino activo, posición de camino menor que 14, estado 2 y sin inmovilización, el monstruo da un paso si el tiempo transcurrido es **mayor** que el intervalo ([F03](../evidencia/etapa-4.md#monstruos-tiempos-y-contribuciones) y [F129](../evidencia/etapa-4.md#caminata-del-personaje)).

**Contraste histórico.** En el 1.02i la orden del personaje actualiza `m_LastMoveTime` y deja intacto `PathTime`. Con el último paso en 0 ms y la orden a los 500 ms, el personaje podía avanzar a los 600 ms ([F129](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L260-L262)). Para el personaje se conserva la [regla del proyecto](../../differences.md#L29): el primer paso vence un intervalo del mapa después de la orden.

- [x] En reposo ordinario, con movimiento habilitado, `r % 2 = 0` da 500 ms de descanso. Con 1 intenta hasta 10 destinos. Si todos fallan queda quieto con plazo de 1000 ms. Si elige uno borra el blanco, desactiva el ataque, deja emoción 0 y fija 500 ms ([F04](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L191)).
- [x] Con el Bull Fighter de [D:300](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L191) en (183,127) y origen (180,127), el radio 3 permite sortear (185,129) y (186,127). En reposo y con terreno libre, el primero pasa por distancia truncada 5 y el segundo falla por 6.
- [x] Con `m_Dis = 0` ningún destino pasa en reposo. En emoción 1 pasa el control de distancia y sigue vigente el de terreno ([F04](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L191), [distancia en emoción 1](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L206)).
- [x] En un corredor recto libre, 13 pasos devuelven 14 nodos. Con 14 pasos se obtiene `None` aunque el último nodo sea el destino ([F03](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L190)).
- [x] Con una pared transversal sin desvío tras dos pasos, el segundo intento devuelve tres nodos. Si ya está bloqueado en el origen, devuelve `None` ([F03](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L190)).
- [x] Rodear un obstáculo de una celda por el único desvío libre dentro del límite. Una celda intermedia de zona segura (atributo 1) permite el paso aunque se rechace como destino ordinario. Con bit 2, 4 u 8 el camino no la cruza ([F03–F04](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L190-L191)).
- [x] Forzar las 15 altas de D:300 en (180,127). Antes de la primera salida, tras la primera y tras la última, otro monstruo puede elegir esa celda como destino o cruzarla. Dos pueden elegir el mismo destino. Repetir con un jugador o NPC presente y comprobar que una pared y una celda de terreno fijo `02` siguen bloqueadas.
- [x] Sin efectos, a 400 ms exactos en recta (dirección impar) y a 520 en diagonal (par) el monstruo ordinario todavía no avanza. Da el paso en el primer pulso que supera el plazo. Si dio el último paso en 0 ms y preparó un camino nuevo a los 500 ms, en el pulso de 600 ms no avanza: pasaron solo 100 ms desde que preparó el camino ([F129](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L260-L262)).
- [x] Repetir la vuelta del mundo con el mismo dado guionado, reloj y órdenes. Las dos veces se elige (185,129) en el caso de [F04](https://github.com/GenmuOnline/mu-server/blob/81c8c78424922f812f38e1468f1b59c5f0a1f8e9/docs/specs/evidencia/etapa-4.md#L191) y se producen los mismos hechos.
- [x] Sin observadores ni camino activo durante 60 s, no hay movimiento ni sorteos. Con dos jugadores, retirar uno y comprobar que el monstruo sigue decidiendo. Repetir con el jugador 21 como único observador directo. Al volver el primero tras una pausa, decidir una sola vez en el primer pulso habilitado por F07.
- [x] Si se pierde el último observador a mitad de un camino, completar los pasos pendientes a su ritmo salvo impedimento. No elegir otro destino. Al volver, el jugador recibe la posición alcanzada. Registrar las diferencias con sus pruebas en [differences.md](../../differences.md).

**Comprobado.** Las casillas marcadas tienen prueba en `game` (`monster_paths.rs`, `monster_wandering.rs`), `content` (`monster_rules.rs`) y `mu-world`. Una usa el cable. Las pruebas de esta tarea cubren el reposo, los intentos de destino, los plazos y el control de distancia en emoción 1. La tarea 10 añade la persecución. Sus [pruebas de combate](../../../crates/game/tests/monster_combat.rs#L463) comprueban que el monstruo persigue y golpea al entrar en alcance, incluso si el jugador está en el período de gracia.

**Precisiones de la implementación, contrastadas con el fuente.** Al preparar un camino el monstruo gira hacia la dirección del último paso y después sigue la de cada paso. El caminante no mantiene el rumbo anterior: la condición del original compara el largo de un paso (1 o 2) con 25 y nunca se cumple. La búsqueda admite 14 celdas previas antes de retroceder y la ruta final sigue limitada a 14 nodos. Una especie de atributo 0 no sortea ni decide. Con atributo 100 el sorteo de descanso se consume y, sin dueño, queda quieto sin sortear destino; seguir al dueño queda para la tarea 25. Con radio de movimiento 0 no busca destino y conserva el plazo anterior.

**Límites en el perfil.** Los descansos, los intentos de destino, los retrocesos y el factor de la diagonal salen de `[monsters]` y cada mundo puede reemplazarlos. El plazo previo a devolver el daño de equipo Excelente a un monstruo sale de `[monsters].reflect_delay_milliseconds`. El perfil inicial usa 10 ms (F123). El mensaje se despacha cuando el turno supera el plazo (F115).

`[monsters.engagement]` toma los contadores de F05–F07 para aviso, reacción, bloqueo y huida (30, 10, 10 y 2), y los divisores de F04 y F06 para descansar (2) y para que un monstruo sin dueño que golpea dentro del alcance del receptor se convierta en su blanco (3, con cara cero). Un atacante invocado en ese alcance pasa a ser el blanco sin sorteo. La interrupción conserva el criterio anterior del servidor: daño de al menos 5, una posibilidad en 26 y contador 1. El contador se comprueba antes de decrementarlo. Cada campo se puede reemplazar al arrancar y debe ser positivo.

`[monsters].birth_attempts = 100` acota los pares sorteados al nacer y reaparecer en un área (F128). Un nacimiento de punto conserva un solo intento. `[monsters].pending_messages = 10` acota los mensajes demorados de cada monstruo (F115). La cola llena conserva su política de rechazar el mensaje nuevo. Los puntos de desgaste periódico por paso salen de `[wear].periodic_points` en `content/wear.toml` y valen 1 según F110.

La configuración de `mu-world` expone `[presence].receipt_retention_floor_seconds` y `[presence].receipt_resend_seconds`. Son plazos del servidor actual para reconciliar operaciones con PostgreSQL. El piso, como máximo 86.400 segundos, debe ser mayor que `[database].acquire_seconds`. El valor predeterminado coincide con el máximo que garantiza `mu-login`. El plazo de reenvío más ese tiempo de escritura deben caber en la mitad del piso. Con el piso predeterminado, al omitir el plazo de reenvío se reservan los segundos de la escritura dentro del presupuesto de 43.200 segundos. Con un piso menor se debe declarar un plazo que entre en él. `[limits].saved_skill_diagnostic_rows` conserva 20 como tope al informar incompatibilidades al arrancar. La presencia de al menos una incompatibilidad sigue impidiendo el arranque.

**Vista y tiempos.** Los pasos de jugadores anteriores al pulso de avance actualizan la vista antes que los monstruos, y los posteriores después. Los que vencen junto con el pulso se comparan con los de los monstruos como un solo cambio, con las bajas antes que las altas; en modo secuencial cada paso cuenta por separado. Los pasos se miden desde la vuelta que los ejecutó. Los plazos de decisión también se miden desde la vuelta que decidió, y el pulso siguiente vence un período entero después de ella: un descanso nunca se acorta, y una vuelta tardía solo atrasa la cadencia lo que tardó (diferencia registrada en [differences.md](../../differences.md)). La decisión corre después de todos los pasos vencidos y usa las vistas del instante en que se ejecuta.

**Desconexión.** `World::set_connected(player, false)` saca la pantalla del conteo para deambular sin tocar la vista, las listas inversas, la posición ni la vulnerabilidad. Si no queda ninguna pantalla conectada, las marchas activas terminan y no hay sorteos nuevos. La tarea 10 elige blancos sobre las vistas y listas inversas retenidas, así que sus decisiones de combate no pueden recorrer solo los monstruos con pantalla conectada.

## C. Pelear

### 7. Calcular los atributos de combate del personaje

**Archivos.** `crates/game/src/attributes.rs`. `crates/content/src/classes.rs` y `generations/season-1/content/classes.toml`.

**Interfaz.** `CombatAttributes::of(class, stats, equipment, durability) -> Result<CombatAttributes, CatalogError>` devuelve daño mínimo y máximo por mano, daño mágico, puntería, defensa, esquive, velocidad de ataque, y vida, maná y AG máximos. Los coeficientes por clase son datos de `classes.toml`.

- [x] Un Dark Knight recién creado (fuerza 28, agilidad 20) sin arma tiene daño 4 a 7 y puntería 42 a nivel 1. Un Dark Wizard (fuerza 18, energía 30) tiene daño 2 a 4 y daño mágico 3 a 7. Una elfa (fuerza 22, agilidad 25) con arco parte de 3 a 6. Con Short Bow +0 y flechas sin bono da 6 a 11 (F22).
- [x] Equipar o sacar un arma o una armadura cambia los atributos en el mismo paso, con los valores de la evidencia para la Kris y el Small Axe.
- [x] La vida, el maná y el AG máximos que ve el cliente al entrar coinciden con los calculados.

**Comprobado.** Las pruebas de atributos y de catálogo separan la base de cada clase del aporte de cada pieza. La Kris y el Small Axe se comparan con los atributos de F23. Las pruebas de `mu-world` verifican los máximos en el paquete de entrada, el cambio al mover un escudo Excelente, la reentrada durante la gracia y la recarga de los dos equipos cuando se rechaza un intercambio. Después de una recarga se vuelven a calcular los valores con las piezas que efectivamente quedaron guardadas.

**Límites.** Las palabras del cliente admiten hasta 65.535 puntos. El mundo aplica ese límite al máximo antes de tomar su mitad para el AG inicial. La suma de los aportes al AG se trunca al final y supone precisión de 53 bits. La precisión efectiva del proceso original sigue sin medir. El porcentaje por mano al llevar dos armas se valida entre 1 y 100.

### 8. Pegarle a un monstruo

**Archivos.** `crates/game/src/combat/{hit.rs,damage.rs}`. `protocols/custom-1.02.09/game/{attack.toml,attack-result.toml}`. `apps/mu-world/src/world_thread/attack.rs` y `playing.rs`.

**Interfaz.** `World::attack(order, attacker, judges, facts) -> Result<AttackOutcome, AttackRefusal>`. `Hit` es `Missed` o `Damaged { amount, critical, excellent }`. `AttackRefusal` distingue fuera de alcance, fuera de la vista, blanco muerto, atacante muerto, zona segura y demasiado pronto. `Fact::Attacked` lleva la acción a los observadores con el `ActionShown` que ya existe, y el resultado al atacante.

- [x] Los bytes del golpe y de su resultado salen de la captura. El fallo viaja como daño 0 con su marca.
- [x] Contra el Bull Fighter (esquive 6) con puntería 42, el dado bruto 2 falla y el 3 acierta. Los restos son 4 y 6, porque primero se duplica el dado (F21 y F22). Con los porcentajes distribuidos y puntería menor que el esquive, el dado 2 acierta con el 20 % del daño y el 3 falla.
- [x] El daño nunca baja del mínimo de la evidencia. Crítico y Excelente usan el daño máximo. Con los porcentajes distribuidos, el golpe Excelente de un jugador suma un 20 % a ese máximo.
- [x] Se rechazan sin daño un blanco a dos celdas con alcance 1, un blanco fuera de la vista, un monstruo muerto y un golpe desde o hacia zona segura. Hasta la tarea 29, un jugador no puede dañar a otro jugador.

**Decisión del dueño sobre la cadencia.** Seguir el enfoque de OpenMU. Cada personaje conserva hasta dos golpes disponibles. Se mide el tiempo de llegada a la sesión y se conserva el saldo al reingresar durante la gracia. Con `observe`, el mundo registra los excesos y procesa el golpe. Con `limit`, descarta el golpe sin crédito sin mostrarlo ni dejarlo en espera. El perfil inicial usa `observe`. Las sanciones corresponden a la tarea 35.

**Alcance.** Se usa la distancia en línea recta del cliente, de 1,8 celdas en general, 2,2 con lanza y 6 con arco o ballesta. Es una decisión de implementación. El servidor original carecía de este control. Falta identificar la condición del alcance 7 y medir el ritmo del puño antes de recomendar el modo estricto.

**Arma y munición.** El ataque básico en cola fija la clase que tenía al entrar: mano, lanza, arco o ballesta. El mundo exige esa clase al resolverlo. Alcance y consumo clasifican las armas por el mismo grupo, número y mano, también si el catálogo declara los arcos 4,20 y 4,21 o las ballestas 4,22 en adelante. Antes de reservar la flecha o la saeta, la sesión vuelve a comprobar la clase y el montón bajo el bloqueo del inventario. Un tiro básico a un monstruo conserva el grado pagado, incluido +0. Al resolverlo usa los atributos vigentes y desgasta esa misma instancia de arco o ballesta. Si cambió la instancia, el golpe se descarta. Un tiro básico a un jugador comprueba la clase otra vez al liberarse. Una unidad ya confirmada conserva su gasto y el aviso de inventario aun si se descarta el golpe. En las habilidades con lista, el grado de la munición pagada, incluido +0, pertenece a la ventana que abre el lanzamiento. Al liberar y al resolver las listas se usan los atributos vigentes de la misma instancia de arco o ballesta. Cambiar de arma invalida el pago anterior. Un lanzamiento sin lista conserva el pago de una ventana que siga abierta.

**Tabla `[combat]`.** La generación distribuida declara `lucky_hit_percent = 3` y `lucky_damage_percent = 20` según F21, y `excellent_extra_percent = 20` según F25. Se aceptan porcentajes enteros entre 0 y 100 y se pueden reemplazar por separado en el perfil o en los ajustes del mundo. Las tres claves deben quedar definidas al combinar las capas. Al arrancar, el mundo carga las tres para los golpes de jugadores. Los monstruos y las invocaciones usan solo los dos porcentajes del golpe afortunado. La proporción de daño afortunado se aplica después de restar la defensa.

### 9. Matar al monstruo y hacerlo reaparecer

**Archivos.** `crates/game/src/monster/{life.rs,contributions.rs}` y `world.rs`. `apps/mu-world/src/simulation.rs`. `protocols/custom-1.02.09/game/object-died.toml`.

**Interfaz.** El perfil inicial guarda hasta 40 atacantes por monstruo con su daño acumulado. Al llegar la vida a cero, `World` emite una sola vez `Fact::MonsterKilled(Kill)`. `Kill` fija `KillId`, monstruo, mapa, celda, instante, quién dio el último golpe, el que más daño hizo y las contribuciones. Al confirmar guarda por separado el modo de reparto (individual o en grupo) y la identidad y el nivel del rematador efectivo (el dueño si remató su invocación, F45), aunque falte en ambas listas.

En ese instante `World` copia en `Kill.rates` las tasas vigentes de tipo `game::KillRates`, con tres números `f64` finitos y no negativos (`monster_experience_multiplier`, `common_chance_multiplier` y `zen_amount_multiplier`). `mu-world` los obtiene con `RewardRate::get` de `generation.game_rules().rewards` y se los pasa a `World` al arrancar. La muerte libera el lugar en la vista y el monstruo deja de ser blanco. El cliente conserva el modelo hasta que [termina la animación](../evidencia/animacion-de-muerte.md). Cuando vence su tiempo, el monstruo reaparece en su zona con la vida llena y la lista vacía. El plazo efectivo se obtiene con `spawn.respawn(kind)` y la vida máxima con `spawn.life(kind)`.

- [x] Dos golpes que llegan en la misma vuelta sobre un monstruo con 1 de vida producen un solo `Kill`. El segundo golpe se rechaza como blanco muerto. Las tareas 14, 15 y 18 calculan y entregan la XP y el Zen que correspondan.
- [x] Un Bull Fighter reaparece pasados los 11 s y no antes, incluso sin observadores. Si agota los intentos, sigue muerto y espera otro período completo antes de volver a probar en la misma fila. Tras reaparecer, una muerte nueva produce otro `KillId`.
- [x] Con 41 atacantes, la lista conserva 40. Si la limpieza no libera un lugar, el 41 queda fuera aunque remate ([F11–F12](https://github.com/GenmuOnline/mu-server/blob/f645581777c87306873d6d95ca9264f92c1c5e99/docs/specs/evidencia/etapa-4.md#L169-L170)). `Kill` conserva su identidad, nivel y modo de reparto. Un atacante que sale del mapa deja de contar según esa misma regla.
- [x] Cada observador recibe la muerte (`17`) una sola vez. El servidor omite el retiro (`14`) de ese muerto, incluso si otro monstruo ocupa el lugar que dejó libre en la vista.

**Identidad y tiempos.** `monster_at` identifica la vida que el jugador tiene en vista. `strike_monster` rechaza una orden de otra vida aunque vuelva a usarse el mismo índice. El perfil declara el pulso, la demora adicional, el plazo de los aportes, la capacidad de la lista y su alcance. El pulso coloca primero todos los nacimientos vencidos y después actualiza cada vista una vez. Así, en una pantalla casi llena los índices conservan su prioridad. El bit alto del índice anuncia la reaparición solo a quienes la ven en ese instante.

### 10. Hacer que el monstruo persiga y ataque

**Archivos.** `crates/game/src/engagement.rs` y `world/hunting.rs`. `apps/mu-world/src/world_thread/monster_strikes.rs`.

**Interfaz.** El monstruo en reposo busca al jugador vivo más cercano dentro de su vista. Lo persigue con el caminante, lo ataca cuando está en alcance y sin pared en medio, y lo abandona si sale de la vista, muere o entra a zona segura. Al recibir daño puede cambiar de blanco con la regla de la evidencia. Los observadores reciben la animación por `Fact::MonsterAttacked`. La víctima recibe el daño por `Fact::PlayerDamaged`.

- [x] Con vista 5, un Bull Fighter detecta al jugador a 4 celdas y lo excluye a 5. F05 usa distancia truncada estrictamente menor que la vista. La evidencia del 1.02i saltea a quien se está teletransportando. El servidor saltea a los GM escondidos y, con `monsters.hunt_game_masters = false`, también a los GM visibles al elegir presa, como en 1.02i.
- [x] En el primer ataque tras una marcha, cada observador recibe [la posición y la orientación del golpe](../evidencia/giro-al-atacar.md). Al girar quieto, en Chaos Castle y en los modelos con efectos de posición especiales se conserva el aviso de ataque solo.
- [x] El monstruo pega con el ritmo que fije la tarea 1 para un ataque de 1600 ms y hace entre 19 y 26 menos la defensa del jugador, con la misma cuenta de acierto que la tarea 8.
- [x] Si el blanco pasa a zona segura, el monstruo lo suelta en el siguiente pulso y corta la persecución. Si ya estaba a salvo cuando lo vio por primera vez, puede acercarse hasta tenerlo a tiro (F05). Nunca lo golpea ahí. La persecución evita las celdas seguras.
- [x] A un personaje sin conexión le pegan igual. No ataca ni se mueve.

**Comportamiento observado en las pruebas.** Con pulsos regulares de 500 ms, un intervalo de 1600 ms da un golpe cada 2000 ms (F08). Los testigos reciben la animación y la víctima recibe el daño y el cambio de vida. La gracia de reconexión conserva al personaje como blanco aunque se haya desconectado su único observador. El monstruo pierde el blanco cuando el personaje cae. Un impacto de 5 o más puede interrumpir dos decisiones con probabilidad 1 en 26 si queda lugar en la cola de reacciones. Una ruta en curso puede continuar.

**Límites.** Al entrar y al reconectar se lee el nivel del personaje. Si la consulta falla se usa el trato ordinario. GM y administrador cuentan para la regla de caza. Aunque la caza de GM esté apagada, un golpe a distancia de un GM visible puede provocar la reacción del monstruo. Un GM escondido no provoca esa reacción. El traslado actual es instantáneo. El estado intermedio de la habilidad de teletransporte queda para esa habilidad.

### 11. Recuperar vida y maná, y usar pociones

**Archivos.** `crates/game/src/recovery.rs`. `protocols/custom-1.02.09/game/{mana.toml,use-item.toml}`. `crates/storage/src/items/consume.rs` y `.sqlx/`. `generations/season-1/content/{npcs.toml,shops.toml}`.

**Interfaz.** `GameRules.recovery` lleva los porcentajes e intervalos de vida, maná y AG de la evidencia. El mundo valida el uso y espera que se confirme el consumo antes de aplicar el efecto. La última unidad se destruye con `InventoryOperation::spend_last_unit`. El equipo en uso aporta la recuperación de pie de F32. La baja directa programa la vida del nivel del monstruo y los aportes Excellent de vida y maná (F33 y F122). El perfil `repack-1.02i` declara `kill_delay_milliseconds = 2000`, `kill_bonus_divisor = 8` y `kill_queue_capacity = 10` bajo `[recovery]`. Las tres claves son obligatorias y positivas. Cada personaje tiene una cola de recuperación por bajas. Si se llena, pierde el mensaje nuevo (F115). La caída y el inicio de la salida definitiva descartan las recuperaciones pendientes. El guardado final ya se hace sin esa cola. La reconexión dentro de la gracia conserva las recuperaciones de la misma sesión.

**Pociones con el recurso lleno.** Emanuel decidió el 26 de diciembre de 2026 que `[recovery].refuse_full` sea un booleano. Cada capa puede fijarlo: primero la generación, después el perfil y al final los ajustes de contenido del mundo. Cuando se configura la recuperación, al menos una capa debe declarar la clave. El perfil `repack-1.02i` lo declara apagado.

Con `true`, el mundo rechaza una poción de vida si la vida ya alcanzó su máximo total, y una de maná si el maná ya alcanzó el suyo. El pedido no inicia una operación de inventario ni gasta una unidad. La respuesta `26 FD` repite la vida de la lectura usada para decidir. Un golpe posterior a un rechazo puede obligar a pulsar otra vez. Si el recurso se llena después de la lectura, el pedido aceptado todavía puede gastar la unidad. El cliente puede reproducir el sonido al pulsar la tecla. Si se agrega una poción que restaura varios recursos, solo se rechazará cuando estén llenos todos los que restaure.

- [x] Con un reloj controlado, la vida, el maná y el AG suben en los instantes y cantidades de la evidencia, dentro y fuera de zona segura, y nunca pasan el máximo.
- [x] Una poción de vida cura lo que dice la evidencia para su tipo y el nivel del jugador. La última unidad destruye el ítem en el momento y queda en el historial. El consumo de cada unidad se guarda antes de curar.
- [x] Usar una casilla vacía, un ítem que no se usa o una poción estando muerto se rechaza sin cambios. Un corte entre el uso y la confirmación no cura dos veces ni destruye dos pociones.
- [x] La elfa gasta una flecha por disparo. Sin flechas, el disparo se rechaza.
- [x] Las vendedoras de pociones de Lorencia y Noria entran como datos, con la tienda de la etapa 3. Los guardias llegan con la pelea entre jugadores.

**Tiendas.** Los datos de `MuServer-1.7z` aportan las ofertas de la tabernera de Lorencia, la vendedora de pociones de Lorencia y Eo en Noria. La tabernera ocupa (123, 133). La celda (123, 135) del archivo está bloqueada en el terreno de esta generación.

**Flechas.** Hay que ver al monstruo vivo antes de gastar la unidad. Si muere mientras se confirma el gasto, la flecha ya consumida no puede dañar al que reaparezca con el mismo índice.

### 12. Morir y reaparecer

**Archivos.** `crates/game/src/death.rs`. `protocols/custom-1.02.09/game/respawn.toml`. `crates/storage/src/characters/death.rs` y `.sqlx/`. `apps/mu-world/src/world_thread/death.rs`.

**Interfaz.** `GameRules.death` lleva el tiempo de reaparición, los tramos de pérdida de XP y de Zen, la pérdida opcional del baúl principal y la probabilidad de tirar un ítem, todo por reputación. El perfil del repack carga para el personaje común los números de héroe, porque la VM usa `ApplyHeroSystem = 1`. Al morir, el personaje deja de ser blanco y se cierran sus ventanas. Reaparece con vida y maná completos en la zona segura que la evidencia asigna a su mapa. Puede volver desde el primer pulso posterior a los 5 s, siempre que se haya resuelto el cobro de Zen. `Database::apply_death_penalty` descuenta el Zen de la mochila y de los baúles que correspondan y guarda la XP con su nivel y el estado de reaparición en una transacción.

Si se cargan especies de monstruos, `world.pvp` está activo o se configura `[death_zen_module]`, el conjunto resuelto debe contener `[death]`. Cualquiera de las tres capas (generación, perfil o ajustes del mundo) puede aportarlo. Si falta, el arranque indica el archivo y la línea que declaran `world.game_profile`, la ruta del perfil elegido y la clave `[death]`. Si el módulo exige la sección, el diagnóstico también identifica su declaración y su archivo. Un mundo sin especies, con `world.pvp = false` y sin módulo de Zen por muerte puede omitir esa sección.

- [x] Un personaje de nivel 50 con la mitad del tramo de XP pierde el 2 % del tramo. Uno de nivel 5 no pierde. Uno con menos XP que la pérdida queda en el mínimo de su nivel y no baja.
- [x] Con 10.000 de Zen en la mochila, el perfil inicial cobra 100 a nivel 50, 200 a nivel 150, nada a nivel 200 y 300 a nivel 250. Ningún baúl pierde Zen por defecto. Si el operador configura los mismos tramos en `main_vault_zen`, sobre 50.000 del principal se cobran 500, 1.000, 0 y 1.500 respectivamente.
- [x] Una [regla de MUna](../perdida-de-zen.md) recibe todos los baúles disponibles de la cuenta y permite cobrar combinaciones distintas, incluso eximirlos a todos. Si falla, se registra el error y se aplica el TOML completo. La decisión se toma una vez por muerte y el cobro se confirma en una sola transacción.
- [x] Con el dado en 0 sobre 32, el ítem de la casilla sorteada pasa al piso con la transferencia de la etapa 3. Con cualquier otro valor no cae nada.
- [x] Con cada número del perfil en cero no hay penalidad. Morir con una tienda, el baúl o un comercio abiertos los cierra sin perder ni duplicar. Un personaje sin conexión muere igual y su guardado de salida lo refleja.

**Confirmación del cobro.** El plazo de reaparición es un mínimo. El mundo espera a que se resuelva el cobro de Zen y conserva el mismo recibo al reintentar. Mientras se deba Zen, el guardado periódico conserva la XP y el nivel anteriores. Si el rechazo es definitivo o vence el plazo de conciliación, se registra el incidente y se descarta ese guardado final.

**Salida y corte.** La [decisión del 27 de diciembre](../perdida-de-zen.md#salida-y-caída-del-proceso) sigue la salida de OpenMU. La salida definitiva, el vencimiento de la gracia y el guardado periódico escriben el destino de reaparición y los recursos completos si el personaje está muerto. La reconexión dentro de la gracia conserva la muerte viva en el mundo. La entrada después de un corte carga el último estado confirmado.

- [x] Salir durante la muerte y volver a entrar, tanto por selección de personaje como después de vencer la gracia. Comprobar destino, recursos completos y un solo cobro. Reconectar dentro de la gracia y comprobar la celda y el aviso de muerte.
- [x] Cortar el proceso después de guardar un personaje caído sin cargo de Zen. Cortarlo también después de confirmar el cobro y antes de recibir su respuesta. En ambos casos verificar la posición, los recursos y la XP al volver. En el segundo, verificar nivel y un solo recibo.

**Caída de ítems.** Se reserva en memoria el ID de la pieza sorteada durante el intento y sus reintentos. El Zen puede liquidarse mientras una caída manual demora la elección de la pieza. La elección reserva el ID bajo el mismo bloqueo que protege el inventario y la caída manual coteja los ítems sin depender del saldo de Zen. La salida definitiva puede terminar con el Zen liquidado aunque el intento de caída siga pendiente. Una transferencia confirmada se publica con el resultado de la escritura. Si vence una transferencia de resultado incierto, se descarta la copia del inventario y el guardado final de XP y posición continúa si la sesión sigue siendo válida. También continúa cuando la caída ya se confirmó y falla la instalación de la copia del inventario. Si el proceso se corta antes de que confirme la transferencia al piso, el ítem sigue en el inventario. Si se corta después, la salida queda registrada y la limpieza habitual retira el piso de la ejecución anterior. Se conservan los débitos de Zen y las pérdidas de XP ya confirmados.

### 13. Desgastar y reparar el equipo

**Archivos.** `crates/game/src/durability.rs`. `protocols/custom-1.02.09/game/{repair-item.toml,repair-result.toml,item-durability.toml}`. `crates/storage/src/items/repair.rs` y `.sqlx/`.

**Interfaz.** El desgaste del arma exige daño físico base positivo antes del mínimo y las reducciones. El de una pieza de armadura al azar exige daño recibido positivo. Con durabilidad 0 se pierden los aportes sujetos al deterioro, como el daño y la velocidad de un arma. El golpe aplica el desgaste y recalcula el equipo antes de resolver el siguiente, incluso dentro de una habilidad de área (F38–F40). Si una operación de inventario o un intercambio tiene las filas reservadas, el golpe acumula el desgaste por ítem. Las unidades que superan el umbral se descuentan en el primer turno que vuelve a disponer del inventario o en el guardado final al salir. Si una operación sigue incierta al salir, el desgaste queda pendiente y la espera por una deuda de muerte usa su plazo habitual. Si vence el plazo, la salida comprueba la titularidad y los recibos antes de abandonar una deuda impaga. El tipo de la pieza sigue contando para reglas como la elección de mano o el conjunto de armadura. `plan_repairs` calcula el precio de la evidencia y `Database::repair_item` lo confirma con el Zen en una transacción.

- [x] Con el dado guionado, la pieza elegida pierde la durabilidad esperada. Al llegar a 0 se recalculan los atributos afectados. Un arma rota pierde su daño y velocidad, pero conserva su tipo para la elección de mano.
- [x] Reparar cobra el precio de la evidencia para un ítem de ejemplo, en el NPC y desde la mochila. Sin Zen suficiente se rechaza sin cambios.
- [x] La durabilidad viaja con el guardado periódico. La reparación se guarda en el momento. Un corte no cobra dos veces.

## D. Progreso

### 14. Evaluar la fórmula de XP en MUna y medirla

**Archivos.** Un PR previo en el repositorio de MUna con el contrato. `apps/mu-world/Cargo.toml` con la revisión nueva. `generations/season-1/scripts/monster_experience.luau`. `apps/mu-world/src/{monster_experience.rs,config/limits.rs}` y `config/mu-world.example.toml`. `apps/mu-world/benches/monster_experience.rs`. `docs/specs/evidencia/etapa-4.md`.

**Interfaz.** El PR de MUna fija la forma de `MUna.on_monster_experience(function(kill) … end)`. Recibe nivel y vida máxima del monstruo, contribuciones con nivel, clase y daño, miembros que cuentan y los sorteos de Rust entre 0 y 32.767: uno por aportante individual o uno común en grupo cuando corresponda ([F45–F51](https://github.com/GenmuOnline/mu-server/blob/f645581777c87306873d6d95ca9264f92c1c5e99/docs/specs/evidencia/etapa-4.md#L229-L235)). Siempre recibe el modo de reparto y el nivel del rematador efectivo fijados al confirmar. Inferirlos de los aportantes o de los miembros elegibles falla cuando el rematador queda fuera de ambos.

El trabajador devuelve `ExperienceProposal { kill: KillId, shares, party_total }` o avisa el fallo. `shares` trae una parte de XP base por destinatario. Solo en grupo es obligatorio `party_total`, el total común **antes** de porcentajes, reparto, topes, tasas y bonos. En individual debe faltar. Nunca se reconstruye sumando partes.

**Contrato numérico.** Al recibir el resultado de Luau, antes de construir la propuesta, el adaptador comprueba por separado cada parte y, en grupo, `party_total`. El dato devuelto debe ser un número finito, entero, `0 ≤ n < 2^64`, convertible exactamente a `u64`. La comparación superior se hace contra `2^64` y antes de convertir. Para un número en precisión binaria de 64 bits se valida el valor recibido: por encima de `2^53` solo entran los enteros representables exactamente; `2^62` lo es. Exigir que la conversión de ida y vuelta conserve el valor. No convertir texto, truncar fracciones ni saturar. Un solo fallo invalida toda la propuesta. En esta frontera no se suman las partes ni se aplica el tope de XP.

Al confirmar, el hilo de `mu-world` guarda por `KillId` el `Kill`, la revisión de MUna que entrega al trabajador y el vencimiento. En `[limits.monster_experience]` se configuran topes positivos de cola, bytes de fuente (`source_bytes`), memoria por máquina (`memory_bytes`), tiempo por ejecución (`execution_milliseconds`) y espera de propuesta (`proposal_milliseconds`, desde la confirmación, incluida la cola). La espera termina en la primera vuelta con `now ≥ vencimiento`, antes de aceptar respuestas de esa vuelta. Una cola llena, un error comunicado o una propuesta inválida cierran antes. Al cerrar sin propuesta se cuenta una muerte sin XP. Una respuesta para una muerte cerrada se descarta. Contar el primer descarte tardío o repetido por pedido, sin volver a contar la pérdida de XP ni de Zen.

- [x] La regla del repositorio da, para un Bull Fighter de nivel 6 muerto por un jugador de nivel 1 que hizo todo el daño, 24 con el sorteo en 0 y 35 con el sorteo en 11. Con el sorteo en 0 da 12 a un jugador de nivel 30, 12 a uno de nivel 1 que hizo la mitad del daño y 6 por una araña de nivel 2.
- [x] En grupo, monstruo de nivel 65, dos elegibles de nivel 10 y dado 0. El atacante 41 remata a 10 celdas y queda fuera de ambas listas. Cambiar solo su nivel de 10 a 20 cambia `party_total` de 1.416 a 1.414: a la base 1.218 se suma `200 − 0,2 × nivel del rematador` ([F50](https://github.com/GenmuOnline/mu-server/blob/ad53f689710dce161f12ca40f1af9a1cc8ebc342/docs/specs/evidencia/etapa-4.md#L271)). Es un caso sintético.
- [x] Probar en una parte y en `party_total` por separado: aceptar 0 y `2^62`; rechazar `−1`, `0,5`, `"3"`, `NaN`, infinito y `2^64` aunque el resto sea válido. Un rechazo cuenta una muerte sin XP, sin abonos parciales.
- [x] Medir con `criterion` una evaluación individual y una de grupo de cinco, y anotar el resultado con la máquina. Medir 1.500 muertes por segundo durante un minuto y anotar la espera de la cola y el tiempo de vuelta.
- [x] Con una regla que no termina, una que falla y la cola llena, la vuelta del mundo no se alarga, esa muerte queda sin propuesta y sube el contador.
- [x] Con espera de ensayo de 200 ms, perder al trabajador después de que reciba la muerte. A 199 ms sigue pendiente; a 200 ms se cierra una vez. Devolver la respuesta dos veces: un descarte contado, ninguna entrega.
- [x] Escribir en la evidencia si la medición sostiene el trabajador o conviene evaluar dentro del hilo, antes de empezar la tarea 15.

**Excepción al orden, 23/12.** La lógica pura de la 15 se adelantó en una rama propia, en paralelo y por pedido del dueño, antes de terminar esta medición. La decisión sí quedó escrita antes de conectar esa lógica al hilo del mundo, que se hace sobre la rama final de la 14.

### 15. Entregar XP y subir de nivel

**Archivos.** `crates/game/src/experience.rs`. `protocols/custom-1.02.09/game/{experience-gained.toml,level-up.toml}`. `crates/game/src/world/experience.rs`. `crates/storage/src/sessions/position.rs` y `.sqlx/`. `apps/mu-world/src/world_thread/experience.rs` y `apps/mu-world/src/presence/saves.rs`.

**Interfaz.** El hilo del mundo acepta la primera respuesta en plazo con el `Kill` y la revisión guardados para ese pedido. Tras la conversión de la tarea 14, `experience::grant(kill, party, proposal, recipients)` exige exactamente una parte por destinatario elegible al confirmar, aun si vale cero: en individual los aportantes válidos con daño positivo; en grupo los de la tarea 27. El último golpe por sí solo no habilita. Omitir al rematador es correcto solo si quedó fuera. Un duplicado, una ausencia indebida, un destinatario ajeno o un total común que falta o sobra según el modo invalidan toda la propuesta antes de abonar.

Para otorgar XP, limita cada parte en `u64` al tope del nivel antes de reducir su representación, aplica una vez `kill.rates.monster_experience_multiplier` con el bono de VIP sumado a esa tasa, y trunca. Verifica todos los abonos y saldos acumulados antes de entregar nada. Un desborde de XP invalida toda la propuesta. Solo después de validar la XP, la tarea 18 puede sumar las partes base originales o usar `party_total`. Un desborde al calcular el Zen conserva la XP válida.

La tabla de progresión indica cuántos puntos libres da cada subida según la clase y el nivel alcanzado. El nivel máximo inicial es 400. La [tarea 15a](#15a-preparar-y-validar-las-reglas-del-mundo) permite ajustar los puntos con una regla opcional de MUna.

| Clase | Base, según el GameServer original | Perfil `repack-1.02i` |
|---|---:|---|
| Dark Knight, Dark Wizard y elfa | 5 | 5 hasta alcanzar 220 y 6 desde 221 |
| Magic Gladiator | 7 | 7 |
| Dark Lord | 5 | 7 |

La casilla de subida usa el tramo anterior a 221.

`World::apply_experience(kill, answer, now, facts)` suma, sube un nivel como máximo y emite `Fact::ExperienceGained` y `Fact::LeveledUp`. Un reintento conserva la misma resolución. El hilo suelta la muerte y su revisión al resolver XP y botín o al cerrar sin propuesta válida. El guardado periódico lleva la XP, la vida y el maná reales. Una subida adelanta el guardado. [`Database::save_character`](../../../crates/storage/src/sessions/position.rs) graba nivel, XP y puntos en la misma revisión. Si una deuda de Zen impide guardar la subida, se vuelve a intentar al resolverla. Para [aprender una habilidad](../habilidades.md#aprender) cuenta el nivel ya guardado.

- [x] Las comprobaciones de «Entregar XP por monstruos» del plan de recompensas cubren `3 × 1.5 → 4`, `100 × 2500 → 250000`, tasa `0.0`, XP acumulada y desbordes intermedios.
- [x] Un personaje de nivel 1 que recibe 15.000 de XP sube a nivel 2 y queda con 100, con los puntos que la tabla de progresión da a su clase al nivel alcanzado (5 en ese tramo) y vida y maná completos. Un Magic Gladiator recibe 7. A nivel 400 no sube.
- [x] Con el perfil `repack-1.02i`, un Dark Knight recibe 5 al alcanzar 220 y 6 al alcanzar 221. Un Dark Lord recibe 7 con ese perfil y 5 con la base.
- [x] Una propuesta con un destinatario que no está en la muerte, con una parte negativa o con una parte que no es un número se descarta entera y se cuenta. Una propuesta repetida para el mismo `KillId` no entrega dos veces.
- [x] Aceptar las partes de los 40 aportantes sin el atacante 41 que remató y quedó fuera. Si el rematador era elegible y falta o aparece dos veces, nadie recibe XP. Un segundo envío tras una entrega válida cuenta un descarte y conserva el primer abono.
- [x] Los [casos de revisión](#casos-para-la-revisión) de la XP tardía y de la caída entre el nivel y el hito.
- [x] La XP que ve el cliente sigue la representación que fijó la tarea 1 y no cambia la XP guardada.

Las pruebas de [reparto](../../../crates/game/tests/experience.rs), [subida](../../../crates/game/tests/level_up.rs) y [puntos por clase](../../../crates/content/tests/progression.rs) cubren los cálculos. Las de [respuesta de MUna](../../../apps/mu-world/src/monster_experience/tests.rs), [entrega y salida](../../../apps/mu-world/src/world_thread/experience/tests.rs) y [vuelta al mundo](../../../apps/mu-world/tests/behavior/experience.rs) cubren respuestas tardías y guardado. La [prueba de recuperación](../../../crates/storage/src/sessions/tests/position/condition.rs) compara la revisión completa. La [prueba de caída](../../../apps/mu-world/tests/behavior/experience.rs) interrumpe el mundo cuando el cliente ya recibió la subida y PostgreSQL aún espera para guardarla. Al volver se recuperan juntos el nivel, la XP y los puntos anteriores.

### 15a. Preparar y validar las reglas del mundo

**Archivos.** `apps/mu-world/src/{program.rs,config.rs,config/generation.rs,config/moves.rs,config/vaults.rs,config/startup_tests.rs,session.rs,muna.rs,monster_experience.rs,move_command/rules.rs,move_command/execute.rs,vault_fee.rs}`. `crates/content/src/{generation.rs,profile.rs,muna.rs}`. `generations/season-1/scripts/monster_experience.luau`.

**Interfaz.** Requiere [S2](2026-12-18-muna.md#s2--cargar-muna-en-el-mundo-que-lo-elija). Al arrancar, `Program` usa `config::load`, `Config::load_generation` y la preparación común de `GameServices` antes de anunciar el mundo. Valida cada capa de la tarea 3, aun los valores reemplazados. Entrega a la simulación y los servicios un solo conjunto tipado con las tres tasas resueltas, los módulos y sus resultados preparados. Un error impide abrir el mundo. Esta tarea no agrega órdenes.

Usar el cargador acotado de S2. Leer cada fuente una vez por preparación, compilarla y ejecutar el registro y las comprobaciones siguientes sobre esos mismos bytes, sin jugadores reales, escrituras ni sorteos del mundo. El adaptador aporta las entradas de ensayo y valida el contrato de salida. Los valores de paridad de la fórmula del repositorio se prueban aparte en la tarea 14.

**Tabla de puntos por nivel.** Con un módulo de `MUna.on_stat_points` configurado, la preparación lo evalúa para todas las filas, por clase activa y nivel alcanzado de 2 a `maximum_level`, y publica una tabla inmutable. Recibe `class`, `level` (el alcanzado) y `default_points` (el valor del TOML resuelto) y retorna exactamente un entero entre 0 y el máximo configurado. Sin módulo se usa el TOML. Un error rechaza el conjunto completo. El módulo tiene sus propios presupuestos de fuente, memoria, tiempo por llamada y tiempo de toda la preparación. La subida solo consulta la tabla.

| Origen | Comprobación mínima | Presupuesto |
|---|---|---|
| Fórmula obligatoria del perfil, `scripts/monster_experience.luau` de la generación, aun sin `[muna]` o con `modules = []` | Invocar con el Bull Fighter de nivel 6 y 120 de vida, daño completo, dado 0: un jugador de nivel 1 y, por separado, dos de nivel 10 en grupo. Validar partes y total con las tareas 14 y 15. Se admite otra fórmula válida | `[limits.monster_experience]` de 14: bytes de fuente, memoria por máquina, tiempo para compilación y registro y otro plazo igual por invocación |
| Módulo opcional de `MUna.on_stat_points` | Validar el registro y evaluar cada clase activa en cada nivel de 2 a `maximum_level`. Exigir un entero dentro del rango | Los presupuestos propios del módulo |
| `muna.modules` de `world.content_settings` | S2 compila la lista, ejecuta en orden por clase y reconstruye los kits desde la base. Comprueba catálogo, lugares, equipo, `inventory_bytes` y `creation_equipment` | `muna.limits`: cantidad de módulos, bytes totales, memoria por máquina, copias acumuladas por clase y `timeout_ms` para toda la preparación de kits |
| `commands.move.module` si se habilitó viaje o traslado de personal | Validar registro, [alias efectivos](../muna.md#alias-por-comando) y filtro de `/move`. Invocar por modalidad habilitada con la primera clase, nivel 1, sin Zen y primer destino en orden de clave. Sin llegadas configuradas, usar una celda transitable de ensayo. Para personal usar un blanco de ensayo con permiso y modo GM en el actor. Admitir una denegación válida. No ejecutar el traslado | `commands.move.memory_bytes` para fuente y máquina, `execution_milliseconds` para compilar y registrar y de nuevo por llamada |
| `vaults.fee_module.path` si la comisión es por regla | Validar el registro y cotizar por separado retiros de ítem y Zen, nivel 1 y sin PIN, como al arrancar. Exigir importes válidos, incluido cero | `vaults.fee_module.memory_bytes` para fuente y máquina, `execution_milliseconds` para compilar y registrar y de nuevo por cotización |

En el arranque se usan los límites y datos recién validados. En 15b se valida también la configuración leída, pero se prepara lo que se va a publicar con **los límites del arranque** y contra el perfil, catálogo, clases, kits TOML, destinos y permisos en uso. Ni los límites nuevos ni un catálogo pendiente de reinicio pueden habilitar un módulo. Controlar el plazo antes y después de cada fase. Si falla la lectura, compilación, ejecución, representación o un límite, descartar el conjunto entero.

Para `/move`, `commands.move.aliases` del TOML en uso reemplaza la lista de la fuente, incluso con `[]`. Solo si se omitió se heredan los alias del módulo. Validar tanto la lista declarada en el TOML leído como la efectiva, sin distinguir mayúsculas ASCII. Además de `gm`, `post` y `reset`, reservar `vault` y `wh`: la sesión procesa ambos comandos de baúl antes del movimiento. Un cambio válido de la lista TOML pide reinicio (`commands`); la fuente nueva se prueba con la lista vigente.

**Diagnóstico.** Conservar el error de arranque, con archivo, motivo, campo y posición cuando existan. Para cada módulo configurado, conservar además archivo TOML, clave y línea de su declaración. Mostrar la ruta de la fuente y la línea de Luau si existe; si falta, agregar la ubicación de la declaración. Para la fórmula obligatoria sin declaración, dar perfil, ruta y fase sin inventar una línea. Identificar el módulo, la clase si corresponde y el nombre y valor del límite agotado.

- [x] Sin módulo de puntos, la tabla preparada es la del TOML: con `repack-1.02i`, un Dark Knight tiene 5 en el nivel 220 y 6 en el 221.
- [x] Con un módulo que suma 1 a `default_points` del Dark Knight desde el nivel 221, esa fila queda en 7 y la de 220 en 5. Un error que solo aparece en el nivel 400 impide arrancar.
- [x] Sin módulos de kits y con XP ×1, el Bull Fighter individual da 24 al arrancar con la fórmula del repositorio y 30 al arrancar con la modificada.
- [x] Una tasa negativa, infinita o `NaN` en cualquier capa impide arrancar aunque otra la reemplace. `zen_amount_multipler` en la línea 2 de `world-settings.toml` da la ruta, `:2:` y la clave desconocida.
- [x] Un perfil ausente señala archivo del mundo, `world.game_profile`, nombre y ruta ausente. Una tasa sin definir señala perfil y campo. Un `world.id` negativo o un archivo ilegible conservan su diagnóstico sin exigir línea.
- [x] Un error de sintaxis en la línea 3 de `monster_experience.luau` señala esa ruta, `:3:` y la causa. Una fórmula que compila y falla al invocar el caso individual también impide arrancar.
- [x] Agotar el tiempo durante la llamada individual y la memoria durante la llamada de grupo, por separado. El error nombra `monster_experience.luau`, la fase y el límite vigente de `execution_milliseconds` o `memory_bytes` con su valor.
- [x] Un kit con una clave desconocida identifica módulo, clase y origen. Con los [dos anillos](../muna.md#cómo-se-configura) válidos, el Dark Lord nace con ambos.
- [ ] Un filtro que falla solo al viajar y una comisión que falla solo al cotizar Zen impiden arrancar. Sin posición de Luau se ve la declaración TOML de cada módulo.
- [x] Con `/move` activo, probar `vault`, `VaUlT`, `wh` y `WH` por separado como alias efectivos, tanto heredados del módulo como definidos en TOML. El arranque falla e identifica el alias y su origen.
- [x] Con alias `viaje` en el módulo y `aliases = ["viajar"]` en TOML, solo `/viajar` acompaña a `/move`. Con `[]` solo funciona `/move`. `/vault` y `/wh` siguen seleccionando el baúl.

### 15b. Publicar las tasas y las reglas en caliente

**Archivos.** `apps/mu-world/src/{command.rs,program.rs,program/reload.rs,program/muna.rs,config/generation.rs,muna.rs,session.rs,characters.rs,playing.rs,playing/vault_transfer.rs,simulation.rs,world_thread.rs,world_thread/reload.rs,monster_experience.rs,move_command.rs,move_command/execute.rs,move_command/rules.rs,move_command/roles.rs,vault_fee.rs}` y `apps/mu-world/tests/{world_thread.rs,behavior/admission.rs,behavior/characters.rs}`. `crates/runtime/src/{console.rs,console/terminal.rs}`. `crates/content/src/{lib.rs,generation.rs,profile.rs,muna.rs,maps.rs,npcs.rs,classes.rs,items.rs,shops.rs,monsters.rs,spawns.rs}`. `crates/game/src/world.rs`. `docs/specs/registro.md` y `docs/differences.md`.

**Interfaz.** Una orden local `reload` en `mu-world`. En `help` figura `Read the configuration and the MUna modules again; apply the reward rates and the rules.` Con argumentos responde `usage: reload` sin leer archivos ni registrar un evento. Al aceptar la orden, `Program` lanza la [preparación de 15a](#15a-preparar-y-validar-las-reglas-del-mundo) fuera del hilo del mundo y del ciclo de admisión y apagado. La lectura no tiene plazo adicional porque no los frena. Si la tarea termina sin resultado, liberar el pedido y contestar `reload refused: the reload task stopped without replying`.

**Una operación por mundo.** `reload`, `muna check` y `muna apply <revision>` de [S3](2026-12-18-muna.md#s3--revisar-y-activar-una-versión-de-kits) comparten una reserva desde la aceptación hasta la respuesta, incluido el tiempo entre envío y publicación. Ante otra orden, responder `<orden> refused: <reason>` con `reload`, `muna check` o `muna apply` y el motivo de la operación en curso: `a reload is already pending`, `a MUna check is already pending` o `a MUna apply is already pending`. El rechazo deja intacta la operación.

Por tubería, mientras haya una recarga pendiente se lee la orden siguiente aunque se haya intercalado un trabajo VIP. Otro `reload` recibe el rechazo enseguida. Se conserva el límite de un trabajo VIP y el orden de los pedidos VIP consecutivos antes de `quit`. En la terminal interactiva se respeta la espera del editor por la respuesta.

Aceptar una nueva preparación (`check` o `reload`) invalida la vista previa anterior, aunque luego falle. `check` prepara los kits con S2. Compara los ajustes fijos con el arranque y las tasas resueltas con las vigentes. `apply` consume la vista revisada sin leer ni ejecutar otra vez y conserva las tasas y demás reglas.

**Tasas heredadas.** `Program` guarda aparte de la revisión de juego las capas de tasas de generación y perfil de la última lectura válida admitida para la selección en uso. Empiezan con las del arranque. Antes de liberar la reserva, actualizarlas al confirmar la publicación de `reload` o su resultado sin cambio por igualdad, incluso si un reemplazo del mundo ocultaba la edición. En el segundo caso la revisión de juego no avanza. Una lectura rechazada, cancelada, de otra selección o retenida íntegra para reinicio deja las capas intactas. `check` resuelve los ajustes del mundo sobre esas capas. Ni `check` ni `apply` las sustituyen.

La primera tarea en integrarse, S3 o 15b, incorpora el publicador, la reserva y el cierre para sus órdenes. La segunda los amplía y ejecuta las pruebas cruzadas. Hasta que exista S3, 15b prueba la activación de kits mediante `reload`; hasta que exista 15b, S3 usa las capas del arranque y pide reinicio si las tasas difieren.

**Tabla de puntos.** Cada `reload` vuelve a preparar la tabla completa de [15a](#15a-preparar-y-validar-las-reglas-del-mundo). El código válido de `MUna.on_stat_points` se publica con las demás reglas, en la misma revisión, y retirar el módulo vuelve al TOML del arranque. Una edición TOML de la progresión pide reinicio (`generation`). Si el módulo falla, se rechaza todo. Agregar por primera vez `[stat_points_module]` con sus presupuestos retiene **todo** para reinicio, incluidas las tasas, avisa `stat_points_module` y no ejecuta el módulo. Retirarlo y volver a agregarlo usa los presupuestos del arranque. `muna apply` conserva la tabla publicada.

**Qué pide reinicio.** En cada lectura válida comparar con el arranque y enumerar una vez cada nombre que corresponda, en este orden. Un aviso sigue mientras persista el cambio.

- `world.game_profile`, `world.generation` y la ruta de `world.content_settings`. Si cambia alguna, retener todo para el reinicio. Una selección distinta no agrega por sí sola `world` ni `generation`. Comparar igualmente los archivos compartidos por ambas selecciones: otro perfil y una tienda editada de la misma generación dan `world.game_profile, generation`.
- `world` para los demás campos de esa sección, `client`, `registry`, `shutdown`, `supervision`, `limits`, `login`, `presence`, `vaults`, `death_zen_module`, `stat_points_module`, `commands`, `log`, `console` y `database`. `death_zen_module` avisa cambios en su sección o en su fuente; `stat_points_module`, cambios de presupuestos o su primera alta. Comparar los ajustes tipados, excluidas las rutas de módulos recargables. Con personal habilitado, leer y validar también el archivo efectivo de `commands.move.staff.roles`. Si cambió su ruta o su contenido, indicar `commands` y conservar los permisos del arranque, incluso al publicar otro filtro.
- `generation` para los demás cambios en los archivos que carga `content`, incluidas tiendas, catálogo, ajustes de kits y plazos. Siguen en uso los datos del arranque.

`content` entrega **un resumen por ruta** de los bytes leídos, incluidos los terrenos. En archivos mixtos resumir solo lo que queda al excluir las tres declaraciones de tasas y `muna.modules`: quitar las asignaciones completas, sus separadores y las cabeceras y líneas en blanco que solo las acompañan, incluso al agregar o quitar un reemplazo heredado. Conservar el resto, incluidos `muna.api` y `muna.limits`. Para roles, `mu-world` resume todo el archivo. Guardar los resúmenes al arrancar. Comparar por ruta y detectar altas, bajas y cambios, excepto las rutas sustituidas por la propia selección.

Se pueden cambiar la lista y el código con los límites vigentes, incluidas las rutas configuradas de `/move` y comisión. Cambiar la modalidad de cobro, incluso pasar de tarifa fija a módulo, exige `vaults`; agregar o quitar `[muna]` con sus límites, `generation`. Para `/move`, comparar por separado `commands.move.travel.enabled` y `commands.move.staff.enabled`. Agregar o quitar `/move`, cambiar cualquiera de los dos modos o intercambiarlos exige `commands`, aunque el servicio siga activo. Activar por primera vez `[stat_points_module]`, sin presupuestos vigentes, exige `stat_points_module`.

En todos esos casos validar la configuración y retener **todo** para reinicio, incluidas las tasas. Hasta entonces siguen los modos, permisos, límites y reglas anteriores. No ejecutar módulos con permisos o presupuestos nuevos. Con `[muna]` ya presente se vacía la lista con `modules = []`.

**Publicación.** La preparación compara tasas resueltas, lista ordenada, rutas y código con la [revisión en uso](../muna.md#cómo-se-publica-una-revisión). Si el conjunto debe esperar íntegro al reinicio, responder sin cambio y conservar las capas. Si se admite y coincide con la revisión, responder sin cambio y actualizar las capas. Ninguno de estos resultados publica ni cuenta una aplicación. Si falla cualquier comprobación, rechazar el conjunto entero con el diagnóstico de 15a. Por ejemplo, habilitar PvP sin reglas efectivas de `[death]` rechaza la recarga, conserva la tasa de XP vigente e indica el origen de `world.game_profile`. Al reiniciar solo rigen los archivos.

Cuando corresponde publicar con `reload` o `apply`, `Program` envía un pedido tipado con mundo, arranque, base, candidato y resultado compartido. Solo el hilo del mundo publica, en `world_thread/reload.rs`, al empezar la primera vuelta tras recibirlo y antes del combate. Una base vencida descarta el candidato con `<orden> refused: the base revision has changed`. Un identificador ajeno, usado o vencido de S3 tampoco se aplica. La tarea de preparación nunca puede publicar.

En un solo paso indivisible frente a la cancelación, el hilo valida la base, sustituye la referencia compartida al conjunto completo, fija los tres números de `World` y deja guardado el resultado con la vuelta y el instante. El canal solo avisa. `Program` consume el resultado una vez, aun si se cerró el canal o terminó el ciclo de órdenes. Si ganó la cancelación, ya no se puede publicar; si ganó la publicación, solo se puede informar la aplicación real. El hilo no espera a la consola.

En sesiones nuevas y existentes, `CharacterService` al crear, `GameServices` al tramitar `/move` y `PlayingService` al retirar Zen o un ítem toman esa misma referencia antes de la primera espera, incluso antes de reservar el baúl. La conservan hasta terminar, también al cotizar o reintentar. Los cupos de `concurrent_evaluations` son del mundo y se comparten entre revisiones. La [muerte](stage-4-monster-rewards.md#recarga-de-tasas) toma su revisión y tasas al confirmarse.

**Apagado.** Al aceptar la parada, antes de esperar, cerrar la admisión de las tres órdenes, invalidar toda vista previa y cancelar las operaciones aún pendientes en el mismo paso que decide frente a la publicación. Ningún resultado tardío puede crear una vista previa, cambiar las capas ni publicar. Cada resultado ya confirmado se informa una vez, incluso si se pierde el canal. Una revisión ya mostrada pierde su validez para `apply`.

| Situación | `reload` | `muna check` | `muna apply <revision>` |
|---|---|---|---|
| Se acepta `shutdown N`, incluido `shutdown 0` | Cancelar lectura o publicación pendiente | Cancelar preparación e invalidar la vista previa | Cancelar la activación aún sin publicar, incluso si llegó al hilo |
| Durante la cuenta | Rechazar cualquier recarga | Rechazar toda revisión nueva | Rechazar incluso con el identificador anterior |
| Cuenta rechazada por exceder el máximo o confirmación interactiva cancelada | La recarga puede terminar | La revisión pendiente puede terminar. Si ya había terminado, su vista previa sigue disponible | La activación pendiente puede terminar |
| `quit`, `shutdown` sin segundos, señal, reemplazo, rechazo o falla del registro del mundo, caída de una tarea de base de datos, error al escuchar o hilo trabado | Cancelar en silencio | Cancelar en silencio e invalidar la vista previa | Cancelar en silencio si aún no se publicó |
| El hilo terminó e interrumpió la operación | Rechazar una vez | Descartar la preparación interrumpida y rechazar una vez | Rechazar una vez si aún no se publicó |

Para las dos primeras filas, cada orden cancelada o rechazada responde `<orden> refused: the world is shutting down`. Durante la cuenta este motivo precede a la reserva y a la validez del identificador. Para la última fila, `<orden> refused: the world thread stopped without replying` requiere confirmar la terminación: por sí solos, el envío fallido o el canal cerrado no prueban la causa. `<orden>` es `reload`, `muna check` o `muna apply`.

**Qué ve el operador.** Cada aplicación, lectura sin cambio o rechazo de `reload` tiene una respuesta por la salida estándar y un solo evento del [registro](../registro.md#qué-se-registra) con los mismos datos. Una recarga interrumpida sin respuesta no deja un evento de recarga.

Para las tres órdenes, `Program` entrega cada respuesta una sola vez por `Reply::Answer`. En terminal, encolar la respuesta todavía no garantiza que se haya impreso. Al salir, entregar también los resultados confirmados que faltan, imprimir todas las respuestas pendientes y vaciar la salida antes de cerrar el editor en `lines.close()`. No volver a pedir entrada ni reimprimir lo ya entregado. Por tubería se imprime directamente.

| Resultado | Salida estándar | Registro |
|---|---|---|
| Solo cambian las tasas | `reward rates applied` y los valores | `info!` con `reward rates applied` y los valores |
| Solo cambian los módulos | `MUna rules applied` y los valores | `info!` con `MUna rules applied` y los valores |
| Cambian ambos | `reward rates and MUna rules applied` y los valores | `info!` con `reward rates and MUna rules applied` y los valores |
| No se publica ningún cambio | `the file is good; the reward rates did not change` | `info!` con `the file is good; the reward rates did not change` sin datos de aplicación |
| Rechazo | `reload refused: <reason>` | `warn!` con `reload refused` y el motivo en `reason` |

Las tres respuestas de aplicación llevan los mismos campos. Estos son **datos de ensayo**, independientes del perfil incluido. Solo cambian las tasas. El mundo 3 toma la XP de sus ajustes, la probabilidad de botín común del perfil y el importe de Zen de la generación.

`reward rates applied previous_xp=1.5 previous_common_chance=1.0 previous_zen=1.0 applied_xp=5.0 applied_common_chance=1.5 applied_zen=2500.0 world=3 turn=42 now_ms=2100`

Solo si hay cambios que piden reinicio, la respuesta de aplicación o sin cambio agrega una segunda línea, por ejemplo `restart to apply: limits, generation`. El mismo `info!` lleva `restart_to_apply = "limits, generation"`. Los nombres se separan con coma y espacio.

En `applied_zen` y en los demás multiplicadores, la consola muestra el [decimal canónico](stage-4-monster-rewards.md#decimal-canónico) con punto decimal y agrega `.0` a los valores enteros. Los otros tres números son enteros. `world` identifica al mundo en uso, `turn` es la vuelta que empieza (`turns + 1` antes de contarla) y `now_ms` es el `now` monotónico de esa vuelta en milisegundos desde que arrancó el reloj del mundo.

**Comprobaciones.** Salvo indicación contraria, usar los datos de ensayo del ejemplo sin VIP. Termina la preparación, se confirma la muerte A, se aplican las tasas al empezar la vuelta 42 y en su primer combate se confirma la muerte B. Recién entonces, todavía en plazo, llega la propuesta de MUna para A. La misma secuencia se prueba con [botín y Zen en 18](#18-sortear-el-botín-ordinario-y-el-zen), [plazos en 19](#19-aplicar-prioridad-vida-y-recogida-única) y [grupos en 27](#27-compartir-la-vida-y-la-xp-del-grupo).

**Consola y continuidad**

- [ ] Editar tasas y fórmula sin dar la orden deja vigentes las tres tasas y la fórmula anterior. Tras una recarga correcta, editar otra vez sin dar la orden y reiniciar: rigen los últimos archivos.
- [x] `help` muestra el texto previsto. `reload ahora` responde `usage: reload` sin invocar la lectura ni dejar un evento.
- [ ] Por tubería, enviar `reload`, `vip status account` y `reload`. Con VIP pendiente, tanto durante la lectura como después del envío al hilo, el segundo `reload` recibe enseguida `reload refused: a reload is already pending` y un único `warn!` con ese motivo. Las primeras dos órdenes terminan normalmente. Conservar `piped_vip_commands_finish_in_order_before_quit`.
- [ ] Con 41 vueltas terminadas y reloj en 2100 ms, la respuesta y el único `info!` coinciden con el ejemplo después de publicar. Con parte 3, A da 4 de XP y B da 15.
- [x] Los jugadores conectados siguen jugando en la misma sesión.
- [ ] Con el guardado periódico fuera del intervalo de prueba y sin hitos, la recarga no fuerza un guardado.
- [x] Ningún jugador recibe un anuncio de la recarga.

**Aplicación y reinicio**

- [x] Repetir sin diferencias ni reinicios pendientes da la respuesta sin cambio, sin otra aplicación ni lista. Agregar y quitar una tasa heredada con su mismo valor y cabecera tampoco pide reinicio.
- [x] Subir `limits.connections_per_address` de 2 a 3 junto con XP a 5. Se aplica XP y se rechaza la tercera conexión desde la misma dirección. Repetir da la respuesta sin cambio. Ambas veces figuran `restart to apply: limits` y `restart_to_apply = "limits"`.
- [ ] Cambiar por separado perfil, generación o ruta de ajustes con tasas y fórmula distintas. Se mantienen ambas y se indica solo la clave de selección. Cambiar además una tienda de la misma generación da `restart to apply: world.game_profile, generation` al cambiar de perfil.
- [x] Quitar `small_axe` del puesto 1 de Lorencia o subir de 20 a 21 la durabilidad base de `kris`. Cada edición sola avisa `generation` sin aplicación. Siguen a la venta el hacha y la Kris de durabilidad 20. Restaurar los archivos quita el aviso. Una prueba adicional sube la durabilidad del hacha de 18 a 19 y verifica ambos valores antes y después de reiniciar.
- [x] Con jugadores en línea, cambiar a la vez esos dos archivos, la fórmula de 24 a 30 y la tasa de XP de 1 a 2. Una sola vez se ve `reward rates and MUna rules applied` y `restart to apply: generation`. La prueba de proceso entrega la XP de A antes de recargar. A da 24, B da 60 y la tienda y la Kris siguen iguales. La [prueba unitaria](https://github.com/GenmuOnline/mu-server/blob/cc1ae8e1c041c1bd5af6be016aa4fc727af42ca8/apps/mu-world/src/world_thread/experience/tests.rs#L751) entrega la propuesta de A después de la publicación y de la muerte B. Registrar la [diferencia](stage-4-monster-rewards.md#recarga-de-tasas) y esta prueba en [differences.md](../../differences.md).
- [x] Con la misma edición de fórmula y XP ×1 sin otros cambios, `MUna rules applied` deja 24 de XP para A y 30 para B. La prueba de proceso entrega la XP de A antes de recargar. La [prueba unitaria de publicación](https://github.com/GenmuOnline/mu-server/blob/cc1ae8e1c041c1bd5af6be016aa4fc727af42ca8/apps/mu-world/src/world_thread/experience/tests.rs#L751) cubre la entrega tardía de A con cambio de tasa.
- [ ] Con los presupuestos ya declarados, cambiar el módulo de puntos publica la tabla nueva y retirarlo vuelve al TOML. Un módulo que falla rechaza el conjunto y sigue la tabla anterior. Después, `muna apply` conserva la tabla publicada.
- [ ] Editar solo los puntos por nivel del TOML avisa `restart to apply: generation` y la tabla no cambia.
- [ ] Partir de XP ×1 y fórmula de 24. Repetir los errores de 15a junto con una fórmula válida de 30 si falla la configuración, o XP ×2 si falla un módulo. Aun subiendo los límites en disco, cada rechazo conserva el diagnóstico de 15a con el límite vigente cuando corresponda. El Bull Fighter sigue dando 24 de XP.
- [ ] Agregar al catálogo un ítem y pedirlo en `welcome` junto con XP ×2. Se rechaza todo: se identifica la clave ausente del catálogo activo, el alta conserva su kit y la XP sigue en 24.
- [ ] Quitar `player.move` del archivo de roles sin cambiar la ruta y publicar un filtro compatible. Se avisa `commands` y el personal autorizado conserva el traslado.
- [ ] Con personal activo, cambiar solo `travel.enabled` en ambos sentidos. Con viaje activo, cambiar solo `staff.enabled` en ambos sentidos con roles válidos. Repetir cada caso agregando XP ×2 y un filtro nuevo. `restart to apply: commands` deja XP ×1, el filtro y los dos modos anteriores hasta reiniciar. Después rigen los nuevos.
- [ ] Intercambiar «solo viaje» y «solo personal» en ambos sentidos con XP ×2. Se avisa `commands` y se conserva XP ×1. Probar viaje y traslado con un actor autorizado: hasta el reinicio solo funciona el modo original.
- [ ] Sin lista TOML, recargar el módulo con cada alias `vault`, `VaUlT`, `wh` y `WH` junto con XP ×2. Repetir con módulo válido y los nombres en el TOML leído. Cada colisión identifica el origen y rechaza todo: siguen XP ×1, el filtro anterior y ambos comandos de baúl.
- [ ] Con `aliases = ["viajar"]` en uso, cambiar el alias de la fuente a `salto` y el filtro a una denegación. Con la recarga, `/viajar` usa el filtro nuevo y `/salto` no se habilita. Repetir con `[]`: solo queda `/move`. Cambiar además la lista en disco a `["otro"]` avisa `commands` y tampoco habilita `/otro` hasta reiniciar.
- [ ] Sustituir la comisión fija de 1 Zen por un módulo gratuito o agregar `[muna]` por primera vez con límites y `welcome`. Con XP ×2 en ambos casos, se mantiene XP ×1. El primero avisa `vaults` y cobra 1; el segundo avisa `generation` y no entrega anillos.

**Operaciones en curso y S3**

- [x] En la misma sesión, probar un viaje permitido, volver al origen y publicar un filtro que lo deniega. Repetir el viaje ya no mueve ni cobra.
- [ ] En la misma sesión, cambiar la comisión programada de 1 Zen a 0. Un retiro iniciado antes y detenido antes de cotizar paga 1; el siguiente paga 0. Probar con Zen y con ítems.
- [ ] Con un solo cupo ocupado por una evaluación anterior, la nueva revisión rechaza otra cotización hasta que se libere el cupo.
- [ ] Retirar `welcome` con `reload`. El alta de Dark Lord ya iniciada conserva sus dos anillos y la siguiente nace sin ellos.
- [ ] Tras aplicar XP de 1,5 a 5, revisar dos anillos con `muna check`, editar la fuente a uno y aplicar la revisión. El alta recibe dos sin releer ni ejecutar el módulo y una parte de 3 sigue dando 15 de XP.
- [ ] Arrancar con XP ×1,5 en el perfil y ×5 en el mundo. Subir el perfil a 5 y dar `reload`: sin cambio ni nueva revisión. Quitar el reemplazo del mundo y revisar dos anillos con `muna check`. `muna apply` entrega ambos en el alta siguiente y conserva XP ×5. Repetir intercambiando 1,5 y 5.
- [ ] A la inversa, arrancar con perfil y mundo en 5, bajar el perfil a 1,5 y dar `reload`: sin cambio. Quitar el reemplazo. `muna check` detecta 1,5 frente a 5 y pide `reload` sin preparar una activación. La recarga aplica 1,5 y permite revisar los kits.
- [ ] Repetir la bajada del perfil con una fórmula inválida. Tras el rechazo, quitar el reemplazo y revisar los kits: se hereda 5 de la última lectura admitida. `apply` conserva 5. Corregir la fórmula y recargar sí aplica 1,5.
- [ ] Durante `check` o `apply`, `reload` recibe el rechazo correspondiente y el kit revisado puede activarse una vez. Durante `reload`, `check` y `apply` se rechazan sin interrumpirlo. Una base vencida no publica ni restaura tasas anteriores.

**Interrupciones**

- [x] Si la preparación entra en pánico, `reload refused: the reload task stopped without replying` libera la reserva para la orden siguiente.
- [ ] Preparar dos anillos con `muna check`, aceptar `shutdown 30` y pedir `muna apply` con ese identificador. Se invalida la vista previa. Esa orden, un nuevo `muna check` y `reload` reciben cada una el rechazo por apagado. Ninguna inicia trabajo.
- [ ] Hacer ganar la cancelación con `shutdown 30`, `shutdown 0` y cada salida inmediata de la tabla. Interrumpir `check` y `reload` durante la lectura y, por separado, `reload` y `apply` ya enviados al hilo. Verificar la respuesta o el silencio previstos. Al liberar el trabajo tardío no reaparece la vista previa ni cambian kits, tasas o capas.
- [ ] Por tubería, enviar `shutdown N` con `N` mayor que `shutdown.longest_countdown_seconds` mientras está pendiente `reload`, `muna check` o `muna apply`, en ensayos separados. Se rechaza la cuenta y cada operación termina normalmente.
- [ ] En terminal interactiva, esperar la respuesta de `muna check` y guardar el identificador de la vista previa. Sin otra operación pendiente, provocar la confirmación de apagado y responder `no`. Tras `shutdown cancelled`, la misma revisión se puede aplicar una sola vez.
- [ ] Probar directamente el estado de `Program`. Rechazar una cuenta excesiva con la vista previa lista: sigue activable una vez. En ensayos separados, cancelar la confirmación con `reload`, `muna check` o `muna apply` pendiente: la operación termina normalmente. Nunca se recupera una vista previa invalidada al aceptar `reload` o `muna check`.
- [ ] Hacer ganar la publicación de `reload` y, por separado, la de `muna apply`. Cerrar el canal antes de contestar y aceptar la parada. Cada aplicación conserva su resultado real y se informa una sola vez, aunque termine el ciclo.
- [ ] Para cada orden, detener el editor después de encolar `Turn::Answer` y antes de imprimir. Enviar una señal de parada y liberar el editor. La respuesta sale exactamente una vez antes del cierre, sin otro pedido de entrada. Repetir con la respuesta ya impresa y comprobar que no se duplica.
- [ ] Provocar el pánico de `WorldHandle::reattach` como en `a_world_that_panics_ends_as_world_panicked`. Interrumpir `check` y probar con `reload` y `apply` el envío al hilo terminado y la pérdida de respuesta antes de publicar, con aviso del supervisor antes y después del cierre del canal. Un solo rechazo por hilo terminado, sin otro pedido de entrada.

### 16. Repartir puntos

**Archivos.** `crates/game/src/world/stats.rs` y `apps/mu-world/src/{world_thread,presence}/stats.rs`. `protocols/custom-1.02.09/game/{add-stat-point.toml,add-stat-point-result.toml}`. `crates/storage/src/sessions/position.rs` y `.sqlx/`.

**Interfaz.** `World::add_stat_point(player, stat) -> Result<StatAdded, StatRefusal>`. Cada gasto pide un guardado inmediato con `Database::save_character`. El campo `CharacterSave.stat_points` reúne nivel, atributos y puntos libres. Si el nivel subió, se guarda con su XP. Si el cobro de Zen retiene la XP, el nivel y sus puntos también esperan. Los atributos de combate se recalculan en el mismo paso. Los puntos libres salen de la tabla de progresión de la [tarea 15](#15-entregar-xp-y-subir-de-nivel). Un tipo desconocido se rechaza sin gastar: es una diferencia con el 1.02i ([F54](../evidencia/etapa-4.md#experiencia-nivel-y-puntos)) y se registra con su prueba en [differences.md](../../differences.md). El tipo 4 suma mando al Dark Lord, por decisión del dueño del 24 de diciembre. A las demás clases se les rechaza sin gastar.

- [x] Con 5 puntos libres, sumar uno a fuerza deja 4 y sube el daño según la tarea 7. Sumar a vitalidad o a energía sube la vida o el maná máximos con el coeficiente de la clase.
- [x] Sin puntos libres, con un atributo desconocido o al pasar el tope de la generación, se rechaza sin cambios y sin gastar.
- [x] Un Dark Lord que pide el tipo 4 (mando) lo sube en uno y gasta el punto. Otra clase recibe un rechazo y no lo gasta.
- [x] Tras un reinicio del mundo, los puntos repartidos y los libres son los del último hito confirmado.

## E. Botín

### 17. Completar el catálogo de ítems que caen

**Integración.** El [plan del catálogo](2026-12-24-catalogo-de-datos.md) reemplaza esta tarea y reparte sus comprobaciones entre E4, P1 y E9. La rama [`feat/droppable-item-catalog`](https://github.com/GenmuOnline/mu-server/tree/3d60d370e2036910604f8a6e1f327887f9a8fdf1) queda publicada como respaldo, con dos paquetes de 348 y 363 ítems. El catálogo [reutiliza los datos, lectores y pruebas seleccionados](2026-12-24-catalogo-de-datos.md#qué-se-rescata-de-la-tarea-17). E10 activa la caída de ítems y toma las comprobaciones de las tareas 18 y 19 que requieren esa caída.

**Quién toma cada comprobación.** Las unidades están en el [catálogo de datos](2026-12-24-catalogo-de-datos.md#las-unidades).

- [ ] El catálogo sigue cargando los ítems actuales con los mismos valores. Las tiendas y los kits de inicio no cambian. **Lo toman E4 y P1.**
- [ ] Cada ítem nuevo valida tamaño, clases, requisitos y durabilidad con las reglas de la etapa 3. Se rechaza una clave repetida, y también un par de grupo y número repetido sin un nivel fijo que lo distinga. **Lo toma E9.**
- [ ] La cantidad de ítems por familia coincide con la de la tabla del cliente, menos lo que quedó afuera con su motivo. **Lo toma E9.**

### 18. Sortear el botín ordinario y el Zen

**Estado del botín.** El [sorteo](../../../crates/game/src/loot.rs) y la [colocación de Zen](../../../apps/mu-world/src/world_thread/loot.rs) se hacen en dos momentos de la misma baja. La muerte fija las tasas, los sorteos y las celdas. La propuesta válida aporta la base, antes del tope o del multiplicador de XP. Los [ensayos del mundo](../../../apps/mu-world/src/world_thread/experience/tests/zen.rs) cubren la entrega y las pérdidas. El [plan del catálogo](2026-12-24-catalogo-de-datos.md#las-ramas-en-curso) separa la caída de equipo.

- **Esta tarea** entrega Zen con el perfil del repack y las listas de ítems vacías. Las comprobaciones con ítem usan listas de ensayo.
- **La unidad [E10](2026-12-24-catalogo-de-datos.md#e10-la-caída-de-ítems)** llena las listas y activa la caída, cuando ese equipo ya se puede usar.

**Qué cambia mientras tanto.** Ningún monstruo deja ítems. El Zen ordinario se intenta en todas las muertes, porque depende de que no haya salido un ítem. Con las listas llenas, unas 30 de cada 130 muertes de un Bull Fighter dejarían un ítem y no ese montón. La [diferencia](../../differences.md) rige hasta E10.

**Archivos.** `crates/game/src/loot.rs`. `crates/content/src/{loot.rs,profile/loot.rs}`. `generations/season-1/profiles/repack-1.02i.toml`. `apps/mu-world/src/world_thread/loot.rs`. `docs/differences.md`.

**Interfaz.** Al confirmar la muerte, en esa vuelta y sin esperar a MUna, `loot::roll` sortea una vez todo lo que puede dejar y devuelve `LootRoll { item: Option<DropItem>, zen: ZenRoll }`, con `ZenRoll { ordinary: bool, extra_offsets: Option<[CellOffset; 4]> }` y `CellOffset { x: i8, y: i8 }`. El ítem usa `kill.rates.common_chance_multiplier` para la probabilidad común. Las listas por nivel se arman al cargar, con los [pesos](../items.md#qué-dejan-los-monstruos) que trae E10. Un ítem da `Drop::Item { definition, level, options, excellent }`. El dueño es quien más daño hizo. La baja conserva también el bono de botín de VIP vigente al confirmarse la muerte; se suma a `common_chance_multiplier` igual que el bono de XP se suma a la tasa de XP, y el umbral efectivo se topa en el 100 %. Hoy V1 está en +0.

Hay dos compuertas de Zen, las dos solo con tasa de Zen positiva:

- **Ordinario.** Solo sin ítem válido, si `dado % max(1, money_rate) < 10` en el perfil del repack. El divisor ya viene con el mínimo de 1 de la tarea 4.
- **Extra.** También con ítem, si `dado % 400 == 1`. `None` es que la compuerta falló o se omitió. `Some` conserva cuatro intentos, con dos dados módulo 3 por ubicación, en el orden X, Y. Cada eje vale `celda de la baja − 2 + resto`. Dos montones pueden coincidir.

El divisor, el resto ganador y la geometría se declaran en las reglas de botín del perfil. Los valores 400, 1, cuatro y los desplazamientos de −2 a 0 salen de F83. Con la ruta Excelente y la reserva vacía la muerte cuenta como «sin ítem válido» y se sigue con el sorteo del Zen, en las dos compuertas. Es una diferencia deliberada con el ejecutable histórico, que cortaba sin nada ([F79](../evidencia/etapa-4.md#ítems-y-zen-de-monstruos)), y se registra en [differences.md](../../differences.md) con su prueba.

**Rematador y titular.** Cada pieza defensiva Excelente con el bit `01` y durabilidad positiva aporta 40 puntos de porcentaje a `P`. Se recorre el mismo conjunto de hasta ocho piezas que en el cálculo de defensa. Entre los escudos solo cuentan los números 0 a 15 ([F20](../evidencia/etapa-4.md#atributos-y-golpe) y [F123](../evidencia/etapa-4.md#del-catálogo-a-los-atributos)). El golpe mortal fija el bono del rematador. Cambiarse el equipo mientras se resuelve la XP no modifica el importe. Una invocación aporta cero. El titular de la caída sigue siendo quien más daño hizo (`top_damager`).

**Grupo sin elegibles.** La lista vacía con `party_total = 0` es una propuesta válida: no cae Zen y no cuenta como pérdida. El equipo conserva su titular.

Con alguna compuerta de Zen favorable, el hilo conserva el resultado hasta resolver ese `KillId`. Los dados y las ubicaciones quedan fijados en la vuelta de la muerte y solo el importe espera. Con propuesta válida, `loot::zen_amount` toma la [base y los adicionales](stage-4-monster-rewards.md#importe-del-zen-ordinario) de esa muerte: suma en `u64` de las partes base positivas de `shares` antes de la tasa y del bono de XP en individual, o `party_total` en grupo. Con `M` igual a la base por la tasa de Zen, truncada, el ordinario vale `trunc(M + M × P / 100 + E)` y cada extra vale `M`, sin `P` ni `E`.

Usar el [decimal canónico](stage-4-monster-rewards.md#decimal-canónico) de cada factor como fracción exacta: el del multiplicador de Zen es el mismo que muestra la consola en `applied_zen`. Multiplicar la base una vez por `kill.rates.zen_amount_multiplier` y truncar a `u64`. Si da cero, no hay montones. Si es positivo, para el ordinario sumar el porcentaje de dinero y el extra fijo antes de truncar el total, en el orden de F83–F84. En ambos truncamientos dividir enteros hacia cero. Cada importe debe caber en `MAX_CARRIED_ZEN` (2.000.000.000). Una base o un `M` que desbordan descartan todo el Zen de la muerte. Si solo desborda el ordinario por su adicional, los extras de importe válido conservan su oportunidad. Se intenta en orden el ítem, el ordinario y los cuatro extras, y cada montón creado tiene identidad propia.

Sin propuesta válida se pierde el Zen sorteado y se cuenta una sola pérdida por muerte, sean uno o varios montones y también si solo era la oportunidad extra, incluso ante vencimiento. Las fallas de colocación se cuentan por cada objeto que debía caer. Un ítem válido queda en el piso. Ni una respuesta tardía ni un reintento vuelven a sortear. El PR registra en [differences.md](../../differences.md) la independencia de las tasas, la precisión del importe, la pérdida sin propuesta, la base individual sin tope ni tasa también para los extras, el sorteo anticipado y la política de colocación donde cambie frente al 1.02i, con sus pruebas.

- [x] Las comprobaciones de «Sortear el botín ordinario» del plan de recompensas: con umbral 70 y `item_rate` 100 pasa 69 y falla 70. `1/7 × 1.5 = 3/14` sin redondeo intermedio. Tope de 100 %.
- [x] Con el dado guionado: la ruta Excelente entra con 1 sobre 60. En un ítem común se sortea primero la habilidad, que sale si el dado da menos de 6 sobre 100, y después la suerte, que sale si da menos de 4.
- [x] Con las listas vacías ninguna muerte deja un ítem, y el Zen ordinario y los extras siguen saliendo según sus compuertas.
- [x] Sin candidato válido y con `money_rate` de ensayo 20, el resto 9 permite Zen y 10 lo impide. Que un monstruo de nivel 6 solo deje ítems de su lista se comprueba en E10.
- [x] Cargar `money_rate = 0` como en la tarea 4. Sin ítem, con base 3, Zen ×1 y sin bono, el resto con divisor 1 siempre es 0 y caen 10 de Zen.
- [x] Con el mismo catálogo y `zen_amount_multiplier = 0.0`, no cae Zen y no se consume el dado de ninguna de las dos compuertas. Comprobar con el dado guionado que la tirada siguiente sigue disponible.
- [ ] Con ítem válido, parte o total 24, Zen ×1, dado del extra 1 y los pares `(0,0)`, `(0,1)`, `(1,2)`, `(2,2)` desde `(100,100)`, caen el ítem y cuatro montones de 24 en `(98,98)`, `(98,99)`, `(99,100)` y `(100,100)`.
- [x] Con los mismos datos, sin ítem y con el ordinario favorable, caen 31 y cuatro de 24: 127 en total. Con resto extra 0 o 2 queda solo el ordinario.
- [ ] Forzar los extras con ítem, vencer la espera de XP y devolver dos respuestas: un ítem, ningún montón, una muerte sin XP, una pérdida de Zen y un descarte. **Lo toma [E10](2026-12-24-catalogo-de-datos.md#e10-la-caída-de-ítems).**
- [x] Con A y B de la tarea 15b, umbral común 40 sobre 100 y candidato válido, 39 pasa y 40 falla para A. El mismo 50 falla para A y pasa para B. Para B pasa 59 y falla 60.
- [x] Forzar en ambas muertes la ruta sin ítem y el sorteo favorable de Zen. Con parte individual 3 y sin bonos, los abonos de XP son 4 y 15. Aunque A se resuelva después del cambio, deja `3 × 1 + 7 = 10` de Zen y B deja `3 × 2500 + 7 = 7.507`.
- [ ] Repetir con la tasa de Zen fija en 2500. Subir solo la tasa de XP de 1,5 a 5 con `reload`: la XP pasa de 4 a 15 y ambas muertes dejan 7.507 de Zen. Agregar solo un bono de XP también conserva los 7.507.
- [x] Con partes base individuales de 3 y 5, tasa de Zen 1 y sin bono de dinero, el ordinario es de 15 aunque haya rematado quien aportó 3. Una base de 3 a tasa 2 deja 13. Con tasa 1,5 y bono de dinero del 40 % deja 12.
- [x] Dos partes individuales de 1 a tasa de Zen 0,5, sin bono, dejan `trunc((1 + 1) × 0,5) + 7 = 8`. Truncar cada parte por separado perdería el montón.
- [x] Con base 100 y Zen ×0,29, sin bono, el producto truncado es 29 y caen 36. Con base 20.000.000 y Zen ×1 caen exactamente 20.000.007.
- [ ] En dos ensayos desde Zen ×1, aplicar con `reload` las tasas `2.9802322387695312e-8` y `2.9802322387695313e-8`, una por ensayo. Ambas recuperan `2⁻²⁵` con 17 cifras significativas y están a igual distancia. En ambos casos la consola muestra `applied_zen=2.9802322387695312e-8` por la última cifra par. Con Zen sorteado, `B = 33.554.432`, `P = 0` y `E = 7`, la misma tasa da `M = trunc(0,999999999999999983222784) = 0` y no aparece ningún montón. Elegir la otra daría 8 de Zen.
- [ ] Con `M = 60.000` y `E = 7`, una pieza con el bit `01` solo en el rematador deja un ordinario de 84.007. La misma pieza solo en el mayor aportante deja 60.007.
- [x] Con la reserva Excelente vacía, tasa de Zen positiva y las dos compuertas ganadoras, no sale ítem y caen el ordinario y los cuatro extras.
- [ ] Un grupo sin elegibles, con `top_damager` presente, da lista vacía y `party_total = 0`: el equipo conserva su titular, no cae Zen y no se cuenta una pérdida. **Lo toma [E10](2026-12-24-catalogo-de-datos.md#e10-la-caída-de-ítems).**
- [x] Con `M = 1`, `P = 50` y `E = 7,5`, caen `trunc(1 + 0,5 + 7,5) = 9` de Zen. Truncar el bono antes de sumar el extra daría 8.
- [x] Ni base cero, ni tasa `0.0`, ni producto truncado a cero generan un montón, aun con el extra de 7.
- [ ] Con solo el ordinario sorteado, usar propuestas individuales de ensayo para jugadores de nivel 1 con XP inicial 0, XP ×1, sin bonos y extra 7. Probar por separado cuatro partes de `2^62` y Zen ×1 (suma `2^64`), una de `2^62` y Zen ×4 (producto `2^64`) y una de 1.999.999.994 y Zen ×1 (importe 2.000.000.001). En cada caso registrar la operación y los valores con `KillId`, perder un solo montón y conservar 100 de XP por destinatario tras el tope.
- [x] Con el ordinario y los extras sorteados, `M = 1.999.999.994`, `P = 0` y `E = 7`: el ordinario de 2.000.000.001 se descarta y cuenta una caída perdida, y los cuatro extras de 1.999.999.994 se conservan.
- [ ] Con Zen sorteado, probar cola llena, propuesta inválida, error de la regla y vencimiento sin respuesta. En cada caso hay una muerte sin XP y una pérdida de Zen. Dos respuestas posteriores cuentan un solo descarte y dejan el piso vacío.
- [ ] Con ítem válido en el piso y sin extras, dejar vencer la espera del trabajador de XP. El ítem sigue disponible, se cuenta una muerte sin XP y ninguna pérdida de Zen. **Lo toma [E10](2026-12-24-catalogo-de-datos.md#e10-la-caída-de-ítems).**
- [ ] Cada `KillId` sortea una vez, aunque no haya salido nada. Con el piso del mapa lleno, la caída se descarta y se cuenta.

- [ ] Con un paquete de ensayo con bono de botín de +0,2, umbral común 40 sobre 100 y multiplicador 1, pasa 47 y falla 48. Con V1, que está en +0, el umbral efectivo no cambia y sigue la regla del umbral del plan de recompensas.

### 19. Aplicar prioridad, vida y recogida única

**Archivos.** `crates/game/src/ground.rs`. `crates/content/src/profile/loot.rs` y `generations/season-1/profiles/repack-1.02i.toml`. `apps/mu-world/src/presence/ground.rs`. `crates/storage/src/items/` y `.sqlx/`. `docs/differences.md`.

**Interfaz.** La caída fija al aparecer su identidad, opciones y dos vencimientos. El perfil del repack da al equipo 30 s de prioridad y 60 s de vida total. Para Zen, `[loot.zen]` resuelve por separado `priority_seconds` y `lifetime_seconds` por generación, perfil y mundo: 0 y 30 s en el repack. Rigen las mismas validaciones de plazos y acceso que para equipo. El hilo del mundo retira y avisa en un paso al atender el vencimiento, antes de un pedido nuevo de la misma vuelta. Una reserva previa puede terminar. Si el titular sale del mundo, la caída conserva sus plazos hasta vencer. Si nació sin titular, el acceso es inmediato para todos. Con un grupo sin elegibles (`party_total = 0`) el equipo conserva su titular y la falta de Zen no cuenta como pérdida. Registrar con su prueba la diferencia con los dos barridos de F85. La recogida usa la reserva única de la etapa 3 y crea el ejemplar en la misma transacción que registra el resultado.

El Zen levantado se suma al saldo con su propia operación. Si el saldo resultante superaría `MAX_CARRIED_ZEN` (2.000.000.000), rechazar la recogida completa, liberar la reserva y respetar los vencimientos originales. El rechazo no cuenta como caída perdida.

- [x] Para equipo, las comprobaciones de «Aplicar los dos plazos» del plan de botín a 29,999 s, 30 s, 59,999 s y 60 s, para el dueño y para un tercero, en los modos individual y público.
- [ ] Con espera de propuesta de ensayo de 3 s, hacer aparecer Zen 2 s después de la muerte. Un tercero puede recogerlo desde que aparece. Con reloj controlado, sigue disponible a los 29,999 s **de aparecer** y a los 30 s se retira y se avisa una sola vez. Probar aparte la reserva previa y un pedido nuevo simultáneo al vencimiento.
- [x] Bajar solo la vida del Zen a 20 s en otro mundo deja al equipo en 30/60 s. Rechazar vida cero, prioridad mayor que la vida y prioridad positiva con acceso público.
- [x] En los ajustes del mundo, subir la XP de 1,5 a 5 y bajar la prioridad del equipo de 30 a 20 s. Tras `reload`, una parte de 3 da 15 de XP y se ve `restart to apply: generation`. Un tercero ajeno al grupo aún no puede recoger el equipo a los 25 s.
- [ ] Las comprobaciones de «Confirmar una sola recogida» del plan de botín, con sus dos cortes.
- [x] El titular se reconecta antes de vencer: la caída conserva sus plazos. Aparte, el titular sale del mundo: la caída tampoco cambia de plazos y vence a su hora.
- [x] Una caída que nace sin titular la puede recoger cualquiera desde que aparece.
- [ ] Con un grupo sin elegibles, el equipo conserva su titular y sus plazos y no se cuenta ninguna pérdida de Zen. **Lo toma [E10](2026-12-24-catalogo-de-datos.md#e10-la-caída-de-ítems).**
- [ ] Levantar Zen suma el importe una vez. Con la mochila llena, el ítem sigue en el piso y conserva sus plazos.
- [x] Con saldo 1.999.999.999, intentar recoger un montón de 10. El saldo queda igual y el mismo montón de 10 sigue en el piso con sus dos plazos intactos. Otro jugador habilitado con saldo 1.999.999.990 puede recogerlo y llega a 2.000.000.000.

## F. Habilidades

**El formato y los números están en [Habilidades](../habilidades.md), y mandan sobre lo que diga este bloque.** Cambian cuatro cosas: la migración es la 0011 y guarda `skill_key`. El número del cliente queda en el adaptador. Los requisitos se escriben una sola vez, en la habilidad, y Fire Ball pide 40 de energía y ningún nivel. Los costos, el alcance y las clases salen de la tabla del cliente. Qué ajusta cada rama está en [E1 a E3](2026-12-24-catalogo-de-datos.md#habilidades-e1-a-e3).

### 20. Cargar las habilidades y la lista del personaje

**Archivos.** `crates/content/src/skills.rs`. `generations/season-1/content/skills.toml`. `crates/game/src/skills.rs`. Migración `0011_character_skills.sql` con su SHA-384. `crates/storage/src/characters/skills.rs` y `.sqlx/`. `protocols/custom-1.02.09/game/skill-list.toml`.

**Interfaz.** `game::skills::SkillKind` lleva la clave, los datos del cliente, los requisitos, los costos, el alcance, el blanco y el efecto. `Database::load_skills` lee las habilidades guardadas por `skill_key`. Al entrar, primero se envían las altas `F3 11` de las habilidades que da el equipo si las hay. Después salen la entrada, el inventario y la lista completa `F3 11`, incluso si está vacía.

- [x] Los bytes de `skill-list` salen de la captura, en su forma corta. Un personaje sin habilidades recibe la lista vacía.
- [x] El catálogo trae Energy Ball con daño 3 y maná 1, y Fire Ball con 40 de energía y sin requisito de nivel, daño 8 y maná 3. Una habilidad repetida o con una clase desconocida se rechaza.
- [x] Un personaje nuevo nace con las habilidades iniciales de su clase que dice la evidencia.

### 21. Aprender una habilidad con su ítem

**Archivos.** `crates/game/src/skills.rs`. `crates/storage/src/characters/skills.rs` y `.sqlx/`. `apps/mu-world/src/presence/learn.rs`. `protocols/custom-1.02.09/game/skill-list.toml`.

**Interfaz.** Ante el uso de un orbe o pergamino, el servidor confirma el nivel y los puntos guardados y prepara la lección con `plan_learning`. `InventoryOperation::learn_from_item` consume el ítem y guarda la habilidad y el historial en la misma transacción. Tras confirmar, el mundo incorpora la habilidad y envía el alta `F3 11 FE` junto con el retiro del ítem. La habilidad figura en la lista completa `F3 11` al entrar de nuevo.

- [x] Un Dark Wizard con la energía requerida aprende Fire Ball: el pergamino desaparece, la habilidad queda en su lista y el hito está guardado.
- [x] Se rechaza sin consumir el ítem si la clase no puede, si falta nivel o energía, o si ya la conoce.
- [x] Un corte después de confirmar deja la habilidad y no deja el ítem. Un corte antes deja el ítem y no la habilidad. El reintento devuelve el resultado original.

### 22. Usar habilidades con un blanco

**Archivos.** `crates/game/src/combat/{magic.rs,effects.rs}`. `protocols/custom-1.02.09/game/{skill-attack.toml,skill-shown.toml}`.

**Interfaz.** `World::cast(cast: Cast, now, dice) -> Result<Hit, CastRefusal>`, donde `Cast` reúne jugador, habilidad y blanco. `CastRefusal` suma habilidad desconocida, maná o AG insuficiente y fuera de alcance. Los efectos de veneno, hielo y empuje son datos del catálogo con su duración.

- [x] Energy Ball de un Dark Wizard con energía 30 hace entre 6 (3 + 3) y 11 (4 + 7) antes de descontar la defensa del blanco, y gasta 1 de maná.
- [x] Sin maná, a 7 celdas con alcance 6, con una habilidad que no conoce o con un blanco muerto, se rechaza sin gastar maná ni AG.
- [ ] El veneno hace daño cada intervalo hasta vencer. El hielo baja la velocidad de paso del monstruo y vence a su tiempo. El empuje mueve al blanco una celda si está libre.

### 23. Usar habilidades de área

**Archivos.** `crates/game/src/world/area.rs`, `crates/game/tests/area.rs` y `protocols/custom-1.02.09/game/{area-skill.toml,area-skill-shown.toml,area-skill-hits.toml}`.

**En juego.** La sesión recibe los anuncios y las listas en la misma cola que los ataques. Al aceptar el anuncio, el lanzador recibe los recursos restantes (`27`) y tanto él como los observadores reciben la animación (`1E`). El alcance limita la distancia del lanzador a la celda anunciada. Desde esa celda se mide el radio de daño. La ventana para las listas empieza al resolver el último lanzamiento aceptado de ese jugador. Si usa munición, la ventana se abre una vez confirmado el gasto. La velocidad se mide desde la llegada de la orden. Una lista con hora anterior se descarta sin consumir cupo. Cada entrada válida cuenta incluso si repite al mismo monstruo o jugador. El daño y el desgaste de una entrada se aplican antes de calcular la siguiente contra un jugador. Una entrada letal descarta las siguientes contra esa misma vida, sin tirada ni desgaste. Cambiar de mapa o morir cierra la ventana. Un teletransporte en el mismo mapa la conserva.

**Pendiente.** Falta comprobar si la clave del anuncio (`magic_key`) y la tanda de la lista (`batch`) identifican el mismo lanzamiento. [F93](../evidencia/etapa-4.md#habilidades) solo documenta el uso del serial para la velocidad de Triple Shot. Por ahora una lista vieja que llega después de otro anuncio de la misma habilidad puede contar para el nuevo. El cliente arma la lista [P23](../evidencia/etapa-4.md#paquetes) con tres bytes por blanco. Falta confirmar el largo cifrado con una captura. La prueba de sesión cubre listas de cero a cinco blancos. Si el largo es inválido, la sesión [cierra la conexión](../../differences.md) como en los demás mensajes de combate.

**Interfaz.** El cliente anuncia la habilidad. Hay dos mecánicas, como en el 1.02i ([F91](../evidencia/etapa-4.md#habilidades)):

- **El servidor elige** en las habilidades 38 a 42, 56 y 65. Al recibir el anuncio toma una vez los monstruos vivos del mismo mapa y en la vista. Con `monsters_and_players` también puede elegir jugadores elegibles. Considera los blancos con `dx² + dy² ≤ radio²` desde la celda anunciada, y da un golpe a cada uno en esa vuelta. El radio es 4 para 38, 39, 41, 42 y 65, 5 para 56 y 10 para 40. No hay tope de blancos. El cliente no manda lista y una lista para estas habilidades se ignora.
- **El cliente lista** en las demás. Para `listed` manda primero el anuncio de área. Para `enemy_then_listed` empieza con un golpe dirigido a un monstruo o un jugador elegible. En ambos casos el servidor comprueba los blancos de las listas siguientes.

[`World::cast_area`](../../../crates/game/src/world/area.rs) cobra una vez. Para las habilidades con lista, el mundo recuerda la habilidad, la celda y el instante del lanzamiento. `World::area_hits` comprueba las listas de monstruos sin volver a cobrar. Si la lista incluye jugadores, `begin_area_hits` abre el recorrido y el mundo aplica los efectos de cada `next_area_hit` antes de resolver la entrada siguiente. Las dos mecánicas usan la cuenta de la tarea 22.

Las [pruebas de sesión](../../../apps/mu-world/tests/behavior/area_skills.rs) usan Twisting Slash y Evil Spirit ya aprendidas y Triple Shot otorgada por un arco. La incorporación de los orbes y pergaminos al catálogo corresponde a [E9](2026-12-24-catalogo-de-datos.md#e9-los-datos).

- [x] Los bytes del anuncio salen de la captura, que trae tres `A6` cuyo primer dato es `0x29`. La tarea 1 confirma que ese byte es el número de la habilidad, la 41.
- [x] Con solo el anuncio de Twisting Slash (41) y dos monstruos dentro del radio 4, los dos reciben un golpe y el costo se cobra una vez. Un monstruo en (4,1) desde la celda anunciada queda fuera y uno en (4,0), dentro.
- [x] En las que lista el cliente, cada blanco tiene que estar en la vista, vivo y dentro del alcance desde la celda anunciada. Los que no cumplen no reciben daño y los demás sí.
- [x] Sin tope por blanco: cada entrada válida es un golpe, aunque el blanco se repita. Se conservan el anuncio y los límites de tiempo, listas y entradas del perfil. Es una diferencia deliberada que se registra en [differences.md](../../differences.md) con su prueba.
- [x] Una lista sin anuncio previo o con una serie vencida se ignora.

### 24. Aplicar mejoras y curación

**Archivos.** `crates/game/src/combat/buffs.rs`, `crates/game/src/world/support.rs`, `apps/mu-world/src/world_thread/aid.rs`, `apps/mu-world/src/world_thread/combat.rs` y `protocols/custom-1.02.09/game/skill-cancelled.toml`.

**En juego.** El pedido con blanco admite las [siete habilidades de apoyo](../habilidades.md#lo-que-trae-la-tarea-24) que el personaje tenga en su lista. La curación es inmediata. Las mejoras duran hasta su vencimiento, muerte o salida del mundo. La sesión cobra maná y AG, informa el efecto y actualiza los atributos que usa el combate. El jugador que entra en vista ve las marcas activas. Al vencer se envía [P39](../evidencia/etapa-4.md#paquetes), salvo en la guardia del escudo.

Las [pruebas de sesión](../../../apps/mu-world/tests/behavior/aid.rs) parten de personajes que ya tienen las habilidades. La prueba de guardia equipa un escudo con su opción en una copia del catálogo. Los ítems de la generación se incorporan en [E9](2026-12-24-catalogo-de-datos.md#e9-los-datos). El orden de los avisos se verificó con clientes de prueba. Falta contrastarlo en Windows con el cliente original.

- [x] La curación sube la vida la cantidad de la evidencia para la energía de la elfa, sin pasar el máximo.
- [x] Una mejora de defensa cambia el daño recibido mientras dura y deja de contar al vencer, con el reloj controlado. Repetirla renueva el plazo y no se acumula.
- [x] Las mejoras no sobreviven a la muerte ni a la salida del mundo.

### 25. Teletransportarse e invocar

**Archivos.** `crates/game/src/world/teleport.rs`, `crates/game/src/world/summons.rs`. `protocols/custom-1.02.09/game/teleport.toml`.

**Interfaz.** `World::teleport` permite saltar desde fuera de una zona segura hasta 8 celdas por eje. La celda de destino debe tener atributo de terreno cero ([F97](../evidencia/etapa-4.md#habilidades)). El salto conserva la vista y avisa de los cambios. Una invocación es un monstruo del catálogo con dueño: lo sigue y busca monstruos por su cuenta. Solo cuando no tiene blanco toma el que el dueño ataca; si el dueño cambia de blanco, conserva el suyo ([F102](../evidencia/etapa-4.md#habilidades)). Si queda a más de 14 celdas aparece a su lado, como en `gObjMonster.cpp:1624-1640`. Desaparece cuando el dueño muere o sale del mundo.

**Invocaciones en juego.** La elfa usa una habilidad de invocación de su lista. Al aparecer la criatura, quienes la ven reciben `1F` con el nombre de la dueña. Solo ella recibe su porcentaje de vida en `F3 20`. Con cero se oculta la barra. La criatura se retira al perder la conexión aunque la elfa vuelva antes de la vuelta siguiente. Si el monstruo invocado mata a otro, la baja se atribuye a la elfa y sigue el mismo recorrido de XP y Zen que las demás bajas.

Las [pruebas de sesión](../../../apps/mu-world/tests/behavior/summons.rs) parten de una elfa que ya conoce la habilidad. Los orbes que enseñan las [siete invocaciones](../habilidades.md#elfa) corresponden a [E9](2026-12-24-catalogo-de-datos.md#e9-los-datos). La longitud del registro de aparición se dedujo del lector del cliente. Falta contrastar [P41](../evidencia/etapa-4.md#paquetes) con una captura.

- [x] Si la celda está bloqueada o queda fuera del alcance, el [cliente recibe la celda de origen](../../../apps/mu-world/tests/behavior/teleport.rs#L251-L262). Al intentar el salto con el [personaje muerto](../../../apps/mu-world/src/world_thread/death/tests/teleport.rs#L34-L49) recibe la misma corrección. En `a7950599` pasaron las 11 pruebas de `game`, las 4 del módulo de muerte y las 16 de sesión dedicadas a Teleport. El salto usa la puerta 0. La [sesión](../../../apps/mu-world/src/session.rs#L620-L632) todavía ignora los viajes por otras puertas. E8a aporta la tabla `gates.toml`.
- [x] Una elfa invoca el monstruo que corresponde a su habilidad. Fuera de Icarus y con recursos suficientes, repetir una invocación cancela la que está, sin cargo ni reemplazo ([F102](../evidencia/etapa-4.md#habilidades)). La XP de lo que mata la invocación va al dueño con la regla de la evidencia.
- [x] Los monstruos tratan a una invocación como blanco. Hasta la tarea 29, una invocación no ataca a jugadores.

## G. Grupos

### 26. Formar y deshacer un grupo

**Archivos.** [Reglas de grupo](../../../crates/game/src/party.rs), [perfil](../../../crates/content/src/profile/party.rs), [mensajes P29–P36](../../../docs/protocols/custom-1.02.09/game/party-list.md), [sesión](../../../apps/mu-world/src/session/party.rs) e [hilo del mundo](../../../apps/mu-world/src/world_thread/party.rs).

**Interfaz.** `Parties` vive en memoria del mundo. `invite`, `answer`, `leave` y `expel` devuelven hechos para cada miembro. Los topes salen del perfil: 5 miembros, 130 niveles de diferencia y 5 s de invitación.

- [x] Dos jugadores que se ven forman un grupo. El cupo se comprueba al aceptar. Con el perfil del repack se rechaza al sexto. Una diferencia de 131 niveles se rechaza y una de 130 se admite ([pruebas de invitación](../../../apps/mu-world/tests/behavior/party/invitations.rs)).
- [x] El [reloj de la invitación](../../../apps/mu-world/src/world_thread/party/tests.rs) admite la respuesta a los 4.999 ms y la rechaza a los 5.000 ms. Invitar a alguien que ya tiene grupo da 4. Para uno mismo o un jugador fuera de la vista mutua se eligió 3. Falta observar esos dos casos en el original ([F72](../evidencia/etapa-4.md#grupo) y [diferencias](../../differences.md#party-membership)).
- [x] El grupo se disuelve si sale el líder o si eran dos. La tarea 26 conservaba los números de F73. Desde la tarea 27, los que quedan conservan el orden y se renumeran desde cero. Un corte reserva la pertenencia al grupo durante 60 s en el ejemplo. El número puede cambiar si sale otro antes de la reconexión. Volver a la selección de personajes libera el lugar. Las [pruebas de salida](../../../apps/mu-world/tests/behavior/party/membership.rs) acortan la reserva para probar el vencimiento.

**Pendiente del bloque de grupos.** La pertenencia permite identificar compañeros. Queda aplicarles las [mejoras de grupo](../habilidades.md#lo-que-trae-la-tarea-24) de Soul Barrier, Greater Fortitude e Increase Critical Damage y resolver Teleport Ally y Summon Party. La vida periódica, la XP y el botín tienen sus propias comprobaciones en las tareas 27 y 28.

### 27. Compartir la vida y la XP del grupo

**Archivos.** [Reglas de grupo](../../../crates/game/src/party.rs), [perfil](../../../crates/content/src/profile/party.rs), [aviso de vida P37](../../../docs/protocols/custom-1.02.09/game/party-life.md), [miembros al confirmar la baja](../../../apps/mu-world/src/world_thread/experience/capture.rs) y [reparto en Luau](../../../generations/season-1/scripts/monster_experience.luau).

**Límite de la orden de expulsión.** [P35](../../../docs/protocols/custom-1.02.09/game/party-leave.md) solo lleva el número de fila. El [hilo del mundo](../../../apps/mu-world/src/world_thread/party.rs) lo interpreta al procesar el pedido. Si se cruzan una salida y una expulsión, otro miembro puede estar ya en esa fila. No hay nombre ni versión de la lista en la orden para distinguirlo. Falta observar ese cruce en el cliente.

**Al confirmar la muerte.** `ConfirmedDeath` guarda la baja, los participantes y los destinatarios antes de que se resuelva el siguiente movimiento. Cuenta el grupo del rematador o del dueño de la invocación que remató. El modo y el nivel del rematador quedan en `Kill`, aunque él quede fuera del reparto. Con un monstruo de nivel 65 o más y varios miembros elegibles, F50 usa el nivel del rematador al impactar. Mientras esperaba la munición puede haber subido de nivel o haber cambiado su bono de Zen. Ambos se toman al impactar. Una invocación aporta cero de bono de Zen.

**Quién está en línea.** El hilo del mundo procesa los cortes al comienzo de la vuelta y los pedidos de salida y reconexión entre vueltas. Al confirmar la baja consulta ese estado. Si se cierra la conexión mientras se resuelve un ataque, el cierre no cambia retroactivamente a quién le corresponde la XP. En la próxima vuelta se procesa el corte antes de los golpes nuevos. En un ataque de área se calcula la distancia a cada monstruo por separado.

**Al recibir la propuesta de Luau.** La revisión de esa baja entrega el total común y las partes. `experience::grant` aplica a cada parte la tasa de XP guardada al morir el monstruo. El Zen se calcula a partir de `party_total` con su propia tasa, aunque el rematador esté fuera del reparto. Si nadie cumple las condiciones, se exige una lista vacía y total cero.

**Configuración.** El [perfil del repack](../../../generations/season-1/profiles/repack-1.02i.toml) fija `party.experience_range = 10` y `party.life_interval_milliseconds = 1000`. Para habilitar los grupos hay que definir las cinco claves entre el mundo, el perfil y la generación. Si falta alguna, el arranque indica cuál. Las [diferencias](../../differences.md#party-membership) explican el tratamiento de desconexiones, el bono de clases y los envíos repetidos de F74.

- [x] Si sale el segundo de tres, el tercero pasa al lugar 1. La lista P34, las órdenes P35 y la vida P37 siguen el nuevo orden. El siguiente invitado entra al final. Las [pruebas de grupo](../../../crates/game/tests/party.rs) y las [pruebas por TCP](../../../apps/mu-world/tests/behavior/party/life.rs) cubren salida, expulsión e ingreso, incluso si se mueve un miembro que espera reconectarse.
- [x] Cada miembro conectado recibe una actualización de vida de todo el grupo por intervalo, incluido su propio personaje. Si el mundo se atrasa, evita repetir rondas vencidas. Se probó el [reloj, el redondeo y la reconexión](../../../apps/mu-world/src/world_thread/party/tests/life.rs) y se leyeron los [paquetes por TCP](../../../apps/mu-world/tests/behavior/party/life.rs).
- [x] Las comprobaciones de grupo de «Entregar XP por monstruos» del [plan de recompensas](stage-4-monster-rewards.md#tareas-de-etapa-4).
- [x] Dos miembros de nivel 10 que matan un Bull Fighter reciben cada uno la mitad del 120 % de la XP de grupo. Tres miembros de las tres clases reciben el 200 % repartido por nivel.
- [x] Un miembro a 10 celdas o más del monstruo, en otro mapa o sin conexión al confirmar no recibe XP y no cuenta para el porcentaje. Un miembro muerto, conectado y a 9 celdas en el mismo mapa sí cuenta. Un corte posterior conserva la XP de la misma sesión.
- [x] Con dos partes de ensayo de 3 por muerte en la secuencia de 15b, cada miembro recibe 4 de XP por A y 15 por B.
- [x] Con dos miembros de nivel 10 y el Bull Fighter de F51, dado 0, tasas 1 y sin otros bonos, el total común es 24 y cada parte 14. Sin ítem y con Zen sorteado caen 31. Si el rematador es un tercero a 10 celdas, omitirlo y conservar los 31. Repetir un destinatario o quitar el total invalida toda la propuesta: cero XP y cero Zen.
- [x] Repetir el caso sintético de nivel 65 de la tarea 14 desde la confirmación hasta el reparto. Al rematador excluido no se le da parte; los dos elegibles reciben las suyas sobre 1.416 o 1.414 según el nivel guardado.
- [x] En A y B de 15b, con `party_total = 24` en ambas, sin ítem, sin bono de dinero y con Zen sorteado, resolver B antes que A, ambas en plazo. A deja 31 a tasa 1 y B deja 60.007 a tasa 2500.

**Pruebas de reparto.** Los [casos de combate](../../../apps/mu-world/src/world_thread/experience/tests/party.rs) comprueban el bono de clases y las invocaciones. Cubren también la [distancia y el atacante 41](../../../apps/mu-world/src/world_thread/experience/tests/party/eligibility.rs), el [disparo retenido](../../../apps/mu-world/src/world_thread/experience/tests/party/held.rs), las [dos bajas de un mismo ataque de área](../../../apps/mu-world/src/world_thread/experience/tests/party/area.rs), los [cambios entre la baja y el pago](../../../apps/mu-world/src/world_thread/experience/tests/party/after_death.rs) y el [rechazo de propuestas incompletas](../../../apps/mu-world/src/world_thread/experience/tests/party/rejection.rs). Un [ensayo por TCP](../../../apps/mu-world/tests/behavior/party/experience.rs) comprueba que cobra el compañero que nunca golpeó.

### 28. Compartir el botín del grupo

**Archivos.** `crates/game/src/ground.rs` y `apps/mu-world/src/world_thread/ground.rs`.

**Interfaz.** El acceso y los plazos se fijan al aparecer. Con acceso de grupo, el hilo
del mundo lee la lista actual del grupo del dueño al reservar la recogida. Una reserva
aceptada conserva su derecho a terminar la operación.

- [x] A los 29,999 s el dueño y su compañero pueden recoger el equipo y un tercero tiene que esperar. A los 30 s puede cualquiera, a los 59,999 s sigue disponible y a los 60 s vence. El Zen del repack es público desde que aparece. [Pruebas de los plazos](../../../crates/game/tests/loot_ground.rs).
- [x] Quien entró después de la caída obtiene prioridad y quien salió antes de pedirla la pierde. Se comprobó por TCP con dos personajes y equipo inyectado en el piso. [Prueba de recogida](../../../apps/mu-world/src/server/tests/entry/loot.rs).
- [x] Si el dueño está sin grupo, la prioridad es individual. [Prueba sin grupo](../../../crates/game/tests/loot_ground.rs).

Las pruebas inyectan equipo para cubrir la recogida. El sorteo de equipo con el catálogo
del mundo jugable se habilita con [E10](2026-12-24-catalogo-de-datos.md#e10-la-caída-de-ítems).

## H. Pelea entre jugadores

Emanuel sumó este bloque el 2026-12-22. El GameServer reconstruido no muestra un duelo. La [evidencia del repack](../evidencia/etapa-4.md#correcciones-al-plan) identifica una extensión de MyDLL y del cliente que queda para otra etapa. Los intercambios de PvP de este bloque se conocen por la fuente. Los paquetes `Attack` y `ObjectDied` registran `inferred` por su uso entre jugadores. Sus formatos con monstruos están capturados. Cada mundo declara si tiene PvP. En un mundo sin PvP, los asesinos juegan normalmente contra los monstruos según lo decidido en [subservidores](../subservidores.md).

### 29. Pegarle a otro jugador

**Archivos.** `crates/game/src/combat/versus.rs` y `crates/game/src/world/{area.rs,cast.rs,combat.rs,held.rs,hunting.rs,summons.rs,versus.rs}`. El hilo del mundo liga los blancos y aplica los golpes y las bajas en `apps/mu-world/src/world_thread/{area.rs,attack.rs,cast.rs,death.rs,summons.rs,versus.rs}`. `apps/mu-world/src/config.rs`, `config/mu-world.example.toml` y `crates/content/src/profile/versus.rs` configuran las reglas.

**Interfaz.** `[world] pvp` es obligatorio y no tiene valor por defecto. El blanco de `World::attack`, de `Cast` y de cada entrada de `AreaList` pasa a ser `Target::Monster(MonsterTarget)` o `Target::Player(PlayerCombatTarget)`. Ambos identifican una vida. El vínculo del jugador vence al morir y sigue vigente durante un corte de conexión. Al resolver se vuelven a comprobar mapa y alcance. `AttackRefusal` suma `PvpDisabled`, `LevelTooLow` y `SameParty`. `[versus]` se exige y se valida en todos los mundos y se resuelve aplicando generación, perfil y ajustes del mundo en ese orden. Fija el nivel mínimo en 6 en el perfil inicial. Con `automatic_area_targets = "monsters_only"`, el servidor apunta las áreas a monstruos. Con `"monsters_and_players"` incluye jugadores elegibles. Las listas del cliente pueden nombrar jugadores.

- [x] Las filas de mapa común de la tabla de [`openmu-pvp-apagado.md`](../evidencia/openmu-pvp-apagado.md#qué-se-hace-acá): sin PvP no hay daño entre jugadores ni de una invocación a un jugador, los monstruos pegan igual, y con PvP sí hay daño. Las filas de Blood Castle, Chaos Castle y asedio llegan con esos mapas.
- [x] Un personaje de nivel 5 no puede atacar a otro ni ser atacado. Uno de nivel 6 sí. No hay golpe desde una zona segura ni hacia ella.
- [x] El acierto y el daño entre dos jugadores usan la cuenta de la evidencia, con golpe básico, habilidad con blanco y habilidad de área.
- [x] Una invocación sigue la regla de su dueño. A un personaje sin conexión se le puede pegar durante sus 60 s.

Si el PvP está apagado, falta nivel o el blanco es del mismo grupo, se muestra el intento de golpe básico o habilidad dirigida y se conservan las flechas, el maná y el AG. Una invocación suelta al jugador antes del golpe si pasa al mismo grupo que el dueño o si empieza a salir del mundo. También lo suelta si entra a una zona segura, sale de la vista del dueño o el golpe se rechaza al resolverlo. Una muerte por otro jugador conserva la identidad del matador y no cobra experiencia ni Zen. La [tirada de reacción del jugador](../evidencia/etapa-4.md#muerte-reputación-y-defensa-propia) sigue pendiente de interpretación.

### 29b. Atacar una invocación ajena

**Archivos.** `crates/game/src/world/{versus,combat,cast,area,held,hunting,kills,summons}.rs` y el nuevo `summon_target.rs`, con la comprobación del blanco y la aplicación del golpe. El hilo del mundo liga los blancos en ataque, habilidad, área y consumo, y aplica la recuperación al procesar la baja. El disparo usa la admisión antes del gasto de `presence/ammunition.rs`. Las pruebas de la criatura están en `crates/game/tests/summon_tests/foreign.rs`. Las de envío y consumo pasan por `world_thread/death/tests/summons.rs` y `tests/behavior/ammunition.rs`. En la implementación se amplían los textos de `protocols/custom-1.02.09/game/{attack,object-died}.toml` y se registra la diferencia en `docs/differences.md`. Esta tarea se implementa después de integrar los cambios que tocan los mismos archivos.

**Interfaz.** `target_at` liga la clave visible a `Target::Summon(SummonTarget { life: MonsterTarget, owner: PlayerId })`. El vínculo guarda la vida de la criatura y la identidad del dueño. Lo usan el golpe básico, la habilidad dirigida, cada blanco de área y el disparo retenido. Al admitir el ataque se comprueba lo siguiente, en este orden.

1. Sigue siendo la vida ligada y conserva su vínculo con el dueño (`TargetDead`).
2. El atacante es ajeno a la invocación (`Untargetable` para la propia).
3. Está en el mismo mapa y en su vista (`OutOfView`).
4. Las celdas del atacante y de la criatura permiten combatir (`SafeZone`).
5. Contra el dueño efectivo hay PvP habilitado, ambos alcanzan el mínimo configurado y pertenecen a grupos distintos o no comparten grupo (`PvpDisabled`, `LevelTooLow`, `SameParty`, en ese orden).
6. La criatura está al alcance (`OutOfRange`).

Se reutilizan esos rechazos. Cada entrada de una lista de área pasa por esas comprobaciones al resolverla. Como en la tarea 29, la admisión del disparo retenido fija la elegibilidad de PvP, nivel y grupo. Ante cualquiera de esas tres negativas se muestra el intento básico o dirigido y se conservan flechas, maná y AG. Al liberar un disparo retenido se repiten las comprobaciones de vida y dueño, invocación propia, mapa y vista, zona segura y alcance. La pertenencia al grupo, los niveles y la opción de PvP que admitieron el disparo siguen vigentes para ese disparo. Una negativa al liberarlo conserva el gasto de la flecha ya comprometida. El disparo conserva el grado de la flecha pagada. Solo se libera si sigue equipada la misma pieza que pagó la flecha. Usa sus atributos actuales y aplica el desgaste antes del siguiente golpe o entrada de área, como en #236 y #239.

El acierto y el daño usan los atributos defensivos de la criatura y la fórmula contra monstruos. La armadura del dueño no interviene ni se desgasta. Reusar la baja de invocación sin activar XP ni botín. [Se omite el registro de contribución](../../differences.md), que U:5738 sí hace antes del retorno. La baja deja el punto de enganche de F68 para la tarea 33. La recuperación de F33 usa la cola, demora y bonos de equipo de #240. La baja de un monstruo común conserva su nivel registrado. La de una invocación consulta el último nivel registrado para su índice al vencer el plazo, aun si la criatura ya se retiró. Un nuevo ocupante reemplaza ese nivel. Una caída o la salida definitiva limpia ambas recuperaciones y la gracia de reconexión las conserva. El ataque de un jugador a una invocación ajena tampoco ordena a su propia invocación que la golpee.

**Decisiones del 27 de diciembre de 2026.** Véanse [F130–F135 y P48](../evidencia/etapa-4.md#atacar-una-invocación-ajena).

- **D1.** La criatura golpeada reacciona según F06. Se encola con demora de 100 ms y el atacante queda ligado como `Quarry::Opponent`. Se conserva la regla de la tarea 29 para soltar el blanco.
- **D2.** La zona segura se evalúa en las celdas del atacante y de la invocación. Un dueño refugiado no protege a su criatura si está afuera.
- **D3.** La invocación del personal oculto sigue visible y atacable. Conserva el nombre del dueño vacío para los demás, según [#233](https://github.com/GenmuOnline/mu-server/pull/233). Se comprueba la vista de la criatura.
- **D4.** `monsters_only` excluye estas criaturas de las áreas automáticas. `monsters_and_players` incluye las elegibles. Las listas explícitas del cliente pueden nombrarlas.
- **D5.** La invocación propia es inmune. La baja no da XP, Zen ni ítems. Tampoco cuenta como asesinato ni como muerte del dueño. Sigue prohibido que una invocación golpee a otra, una diferencia con el 1.02i. Se conservan las capas de configuración y no se agrega una clave.
- **D6.** Un golpe con daño sobre la criatura cuenta como agresión al dueño según F132 y F65. Esta tarea deja el punto de enganche. La tarea 31 aplica el registro y los avisos de defensa propia.

**Alcance de la reacción.** Se usa la demora configurada, de 100 ms en el perfil inicial. Se implementa la rama de F06 sin ataque ni camino activo. A alcance, el golpe de un jugador no cambia el blanco. Fuera de alcance, una criatura sin blanco puede adquirir al atacante vivo si hay paso, el atacante está fuera de zona segura y al despachar la reacción siguen permitiéndolo PvP, los niveles y el grupo. Una interrupción ya sorteada se despacha sin tirar de nuevo. El cambio de blanco con un ataque pendiente queda fuera, como en la [diferencia existente de F06](../../differences.md).

**Paquetes.** Se usan los mensajes existentes. La tabla supone que cada observador tiene a la vista al emisor del eco o a la criatura cuando se anuncia su muerte. Los paquetes de acción y resultado quedan como `inferred` para este caso.

| Resultado | Atacante | Dueño | Testigo |
|---|---|---|---|
| Golpe básico o habilidad dirigida | Eco de habilidad `19` cuando corresponde | Eco `18` o `19` | Eco `18` o `19` |
| Fallo | `AttackResult` con clave de la criatura, daño 0 y tipo 4 antes del `19` si es dirigido | Solo el eco que corresponda | Solo el eco que corresponda |
| Acierto normal con daño 0 | `AttackResult` (`D7`) de tipo 0 | Solo el eco que corresponda | Solo el eco que corresponda |
| Daño positivo no mortal | `AttackResult` con la clave de la criatura | `SummonLife` con porcentaje entero | Solo el eco que corresponda |
| Muerte | `ObjectDied` | `SummonLife` en cero antes de `ObjectDied` | `ObjectDied` |

Un acierto normal con daño cero envía D7 de tipo 0 al atacante, sin porcentaje ni agresión, con reacción. En un fallo dirigido, D7 precede a 19 (R `ObjAttack.cpp:367–384,677–689,753–781`).

La muerte informa la clave de la criatura, sin clave del matador, `AttackResult` mortal ni mensaje de XP. Como en la [decisión de animación](../evidencia/animacion-de-muerte.md#regla-para-la-tarea-9), se omite el retiro `14` de una criatura muerta. El dueño recibe el porcentaje aunque no esté en la lista inversa de observadores; su `ObjectDied` queda sujeto a la vista.

- [ ] La clave de una criatura visible liga su vida y a su dueño. Un golpe encolado contra una criatura muerta, despedida o retirada al desconectar o morir su dueño falla con `TargetDead`, incluso si otra aparición reutiliza el número. El cambio de mapa de la misma criatura rechaza con `OutOfView` si deja la vista. Repetir con un disparo retenido.
- [ ] Probar por separado la invocación propia, otro mapa o falta de vista, ambas celdas seguras y el alcance. El dueño en zona segura con criatura afuera no concede inmunidad. La criatura visible del GM oculto puede recibir el golpe sin revelar el nombre del dueño.
- [ ] Con el perfil inicial, probar PvP apagado, atacante o dueño de nivel 5, ambos de nivel 6 y pertenencia al mismo grupo. Comprobar el eco y los recursos intactos cuando se rechaza un golpe básico o dirigido. El disparo permitido consume la munición y aplica el desgaste habitual del arma. Si el atacante y el dueño se agrupan mientras el disparo está retenido, el disparo todavía alcanza a la criatura. Si sale de alcance antes de liberar el disparo, la flecha sigue gastada.
- [ ] Contra Goblin de vida 60, el dado bruto 0 falla y 1 acierta para el DK nivel 6. Con extremos de daño 2 y 5 llegan al dueño 96 % y 91 %. Energy Ball con energía 30 causa 4–9; Evil Spirit con energía 220 causa 67–120 por entrada válida. Se mantienen los valores y la durabilidad de la armadura del dueño.
- [x] El área automática excluye la criatura con `monsters_only` y la admite con `monsters_and_players` si es elegible. Una lista explícita admite su clave en ambos casos y vuelve a comprobar cada vida al resolverla. La automática retenida conserva la elegibilidad de la vida que admitió. Una lista nombrada después del anuncio comprueba la elegibilidad al resolverla.
- [x] Una invocación en reposo y a alcance no toma al jugador por el golpe recibido. Fuera de alcance y sin blanco puede tomarlo una vez cumplida la demora si F06 permite el paso. Un golpe con ataque en curso no activa la rama de cambio de blanco pendiente. La respuesta se resuelve como ataque de invocación contra jugador. Suelta al atacante si dejan de cumplirse las reglas de la tarea 29. Si se agrupan antes del vencimiento, no lo persigue. Si el golpe provocó una interrupción, se despacha sin otro sorteo.
- [ ] Con atacante, dueño y testigo, comprobar el eco y los destinatarios de cada fila, incluido el orden del porcentaje cero y el `17` para el dueño. Cada observador recibe una muerte por criatura, sin retiro tardío ni reaparición. Comprobar que un acierto normal con daño cero deja la vida intacta, encola la reacción y responde solo al atacante con D7 de tipo 0 además del eco que corresponda. La baja no registra contribución, no da XP, Zen ni ítems, no cuenta como asesinato ni mata al dueño.
- [x] Al matar un Goblin invocado de nivel 3, comprobar el punto de enganche con ese nivel y F33 con vida por debajo del máximo y un reloj controlado. Hasta +2000 ms inclusive no llega recuperación. En el primer turno posterior, si el último nivel del índice es 3, se suman 3 de vida sin bonos, con el tope habitual, y llega `26 FF` al matador. Se acepta un nivel de 0 a 255. Un índice desconocido no aplica recuperación. Con `MonsterDieGetLife` se suma un octavo del máximo por unidad. Con `MonsterDieGetMana` se recupera también un octavo del máximo de maná por unidad, hasta su tope, y llega `27 FF` después de `26 FF` (U:5695–5717). Comprobar reuso del índice, caída, salida y reconexión en gracia.
- [ ] La tarea 33 probará que F68 suma 3 al progreso salvo en grado 3.
- [ ] La invocación del atacante no recibe una orden para golpear a la ajena. Un fallo no entra en el punto de enganche de la agresión; el daño positivo, incluso mortal, lo hace contra el dueño. El comportamiento efectivo de defensa propia se verifica en la tarea 31.

### 30. Morir a manos de otro jugador

**Archivos.** `crates/game/src/death.rs`, `crates/content/src/profile/death.rs`, `apps/mu-world/src/{death.rs,world_thread/death.rs,presence/death.rs}`.

**Interfaz.** `Fact::PlayerBlow` llega a `DeathCause::Player` con el matador efectivo, incluido el dueño si el golpe fue de su invocación. Se usa el grado efectivo ya cargado. `DeathRules` reutiliza la tabla de caída por grado de la víctima. El perfil del repack declara `[death.pvp_item_drop]` con `pk_item_drop = false`, equivalente a `PKItemDrop = 0`, y los mapas comunes 0 y 3. La tabla habilita esta ruta en esos mapas cuando el mundo tiene PvP. Si falta, el perfil conserva el comportamiento anterior. Con `true` se levanta el veto por grado del matador.

- [x] Quien muere por otro jugador conserva XP y Zen de mochila y baúl. Reaparece como en la tarea 12, aunque siga pendiente la caída del ítem.
- [x] El dado inicial exige cero sobre 64, 32, 16, 8, 4 y 2 para grados efectivos 1 a 6. El común que carga con `hero_system = true` usa 32. El común de grado efectivo 3 usa 16.
- [x] Con `pk_item_drop = false`, el grado 4 o mayor del matador al caer la víctima veta la caída después del dado inicial y antes del sorteo de casilla.
- [x] Desde advertido se prueba primero el equipo, con hasta 24 intentos sobre las 12 casillas. Si ninguno sirve se prueba la mochila, con hasta 64 intentos. La baja fija la regla, la celda y las identidades presentes. Si una escritura demora la elección de casilla, solo pueden salir ítems de ese conjunto que sigan disponibles.
- [x] Reutilizar la reserva por identidad y el reintento de #232. Si la transferencia se confirma, el mismo ítem pasa una vez al piso con la transferencia de la etapa 3.

### 31. Defenderse sin quedar como asesino

**Archivos.** `crates/game/src/combat/self_defense.rs`. Los avisos usan el `Notice` que ya existe.

**Interfaz.** Si A inflige daño directo positivo a B o a su invocación, A registra a B. Una baja de A a manos de B queda amparada mientras B figure en esa lista. Los golpes salientes de una invocación conservan la atribución de la baja al dueño. El reflejo, la guerra, un blanco efectivo de grado 5 o 6 y una marca inversa impiden registrar o renovar.

**Decisión para el borrador del 2026-12-30, sujeta a revisión.** El perfil fija 30.000 ms desde el último golpe elegible, un barrido de 1.000 ms y cinco marcas por agresor en `[versus.self_defense]`. El barrido retira solo si `ahora > vencimiento`. A los 30.000 ms exactos la marca sigue vigente. La baja consulta la lista antes de que se limpie.

- [ ] Un golpe elegible renueva la marca sin aviso, aun con el cupo lleno. Una sexta marca no desplaza ninguna.
- [ ] El alta y el retiro envían un `Notice` propio a cada participante con conexión activa, incluida la conexión retenida durante el guardado de salida. El aviso omite la identidad de la contraparte si está oculta al enviarlo o si lo estuvo en el alta o en algún golpe elegible que renovó esa marca. Ese contexto dura hasta el retiro. Una marca nueva toma su propio contexto. Al volver a la selección, los avisos preceden a la respuesta de salida.
- [ ] Reaparecer elimina la lista del personaje que reaparece. Durante la gracia de reconexión se conserva la identidad y sigue corriendo el reloj. La salida definitiva quita las referencias en ambos sentidos.
- [ ] La baja deja registrado si fue en defensa propia. La caída conserva sus reglas. La tarea 32 clasifica y persiste la reputación y la 33 aplica el progreso.

**Para la tarea 32.** Consultar el grado en vivo del blanco efectivo al evaluar o renovar la marca. Hoy se lee el grado de `DeathHandle` cargado al entrar. Un perfil sin `[versus.self_defense]` no otorga marcas ni clasifica bajas como represalia. Revisar ese caso al conectar el cambio de reputación.

**Captura pendiente.** Si dos personajes dan un golpe mortal en la misma vuelta, comprobar el orden observable. Se conserva el recorrido de movimientos por jugador de esta etapa.

### 32. Contar asesinatos y mostrar la reputación

**Archivos.** `crates/game/src/death/reputation.rs`. `protocols/custom-1.02.09/game/reputation-changed.toml` y el campo de reputación de `players-appear.toml`. `crates/storage/src/characters/reputation.rs` y `.sqlx/`.

**Interfaz.** La baja ordinaria toma el grado confirmado y el nivel de la víctima. El matador de grado 1–3 fija la cuenta en 1 si mata a grado 1–4. El de grado 4–6 suma uno hasta 100. La baja de un forajido no cambia nada. Solo un matador de grado 1–3 resta uno al matar a un asesino de nivel superior a 20, con piso −3. Una cuenta de −1 o −2 conserva el grado y el progreso. Las cuentas −3, 0, 1, 2 y 3–100 fijan los grados 1, 3, 4, 5 y 6, respectivamente, y reinician el progreso. La carga aplica F58 cuando el perfil habilita el sistema de héroes. El aviso de cambio de grado usa F3 08. La aparición conserva la dirección en el nibble alto y lleva el grado en el bajo.

**Confirmación.** Cada personaje liquida sus bajas en el orden recibido. Cada escritura guarda grado, cuenta y progreso juntos. La sesión y el mundo publican el grado confirmado. Una baja `Retaliation` no entra al contador. Un perfil sin `[versus.self_defense]` clasifica sus bajas PvP como ordinarias porque no concede marcas. El progreso por tiempo o monstruos queda para la tarea 33.

La cola guarda solo transiciones efectivas calculadas sobre su último estado pendiente, con la cabecera estable hasta confirmar. F67 limita el recorrido incluso con un grado y contador iniciales incongruentes: hasta tres incrementos de −3 a 0 con grado 4–6, hasta tres decrementos de 0 a −3 con grado 1–3, y hasta cien incrementos desde la primera baja que fija la cuenta en 1. El combate, la defensa propia, la apariencia y la reentrada leen el grado confirmado que ya aplicó el mundo en su secuencia. Las deudas usan el grado capturado al morir. Ante un conflicto con la selección vigente se conserva el hito de la base y se registra el conflicto. El mundo conserva el último grado aplicado e ignora las bajas posteriores de esa estancia, también si el jugador vuelve durante la gracia. Al entrar desde selección carga el grado guardado y vuelve a contabilizar. Si la revisión queda obsoleta, tanto el guardado periódico como la salida final detienen nuevos intentos y resuelven la escritura incierta bajo el cerrojo de la cuenta. Si el hito intentado sigue vigente, el mundo aplica el grado confirmado antes de retirar al personaje. El aviso lleva el índice de la conexión para el propio jugador y el índice visible para los demás. Perder la selección impide seguir con las escrituras de salida del dueño anterior. Si el relevo conserva la selección y la estancia, un rechazo del token anterior conserva el intento que ya era incierto para que el token vigente lo pueda resolver. Esto también vale si la salida explícita intenta resolverlo después de que ya rotó el token SQL. Solo la selección vigente puede confirmar el intento. Si la revisión queda obsoleta mientras la salida espera la reputación, se registra la deuda pendiente por el camino de revisión obsoleta, sin cobrarla.

En el piso −3, el grado 3 sale antes de recalcular y el grado 2 todavía puede pasar a 1, como en F67. Los perfiles sin `[death]` conservan el grado que antes mostraban al entrar. Quedan pendientes la captura con el cliente y el texto adicional que F67 envía para el grado 4.

- [ ] Un común que mata a un común queda advertido con 1 asesinato. Con el segundo, forajido. Con el tercero, asesino. El contador no pasa de 100.
- [ ] Matar a un asesino de nivel mayor que 20 resta uno y con −3 se llega al grado más alto. Matar a un forajido no suma ni resta.
- [ ] Quienes lo ven reciben el cambio una vez. Quien entra a su vista después lo ve con su reputación actual.
- [ ] Tras un reinicio del mundo, la reputación y el contador son los del último hito confirmado.
- [ ] En un mundo sin PvP, un asesino y su invocación siguen peleando contra monstruos. Registrar la diferencia deliberada con F64 y su prueba.

### 33. Recuperar la reputación

**Perfil.** La tabla opcional `[versus.reputation_recovery]` habilita una mecánica original. `points_per_second` y `points_per_pve_kill` son enteros no negativos. Cero desactiva esa fuente. `step_cost` es un entero positivo que cabe en `reputation_progress`. La tabla requiere `[death]`, se combina por generación, perfil y mundo y se aplica al iniciar el mundo. Sin ella se mantiene el comportamiento de entrada y reputación de la tarea 32.

**Tiempo y bajas.** Se cuentan segundos completos entre turnos con el personaje conectado, en juego y con grado proyectado distinto de común. Entrar o volver establece una muestra nueva. En selección, durante la gracia y desde el cambio a `Leaving` después de la cuenta regresiva no se cuentan segundos. Las fracciones solo cuentan mientras sigue activa la misma estancia conectada. Cuando se liquida experiencia positiva por una baja PvE ordinaria, el autor del golpe final recibe una recompensa fija si sigue conectado y en juego. Una invocación que mata un monstruo elegible acredita a su dueño. Las bajas sin experiencia positiva y las invocaciones ajenas no añaden puntos. Compartir la experiencia en grupo no multiplica el premio de reputación.

**Escalones.** Cada coste completo mueve un grado hacia común. Se normaliza la cuenta al grado de destino: héroe −1, común 0, advertido 1, forajido 2. Se descuenta el coste y queda el saldo sobrante para el siguiente escalón. Al llegar a común se descarta el sobrante y ya no se gana saldo. Si un premio alcanza para varios escalones, se guardan en orden. Se gastan los costes con aritmética amplia. Cada hito intermedio representa como máximo 2.147.483.647 puntos en la columna existente, sin limitar el cálculo de escalones del premio que se está procesando. En un perfil con recuperación, entrar desde selección conserva el grado guardado, incluido común.

**Confirmación.** Las bajas PvP y la recuperación se proyectan en una sola cola por estancia. Se conservan las reglas existentes de baja PvP para restablecer el saldo. El guardado de grado, cuenta y saldo usa el mismo hito protegido de la tarea 32. La cabecera queda estable durante el intento y los cambios de grado se ven después de confirmarse. Solo se juntan incrementos de saldo contiguos que aún no se intentaron. Con 106 hitos pendientes se pausa la acreditación de recuperación hasta que baje la cola. Un premio aceptado puede añadir hasta tres hitos, y el tramo posterior de PvP sin recuperación tiene su propio límite de 106. PvP sigue su orden y la salida liquida todos los hitos ya aceptados. En perfiles con recuperación, si falla un intento, el escritor de fondo y la salida esperan el mismo plazo antes de repetir esa cabecera, aunque lleguen más puntos. El primer intento puede escribirse de inmediato.

- [ ] Con un coste de 11, 2 puntos por segundo y 7 por baja PvE en el fixture, dos segundos y una baja completan un escalón.
- [ ] Un héroe y un asesino avanzan hacia común, con el saldo sobrante y el grado de destino correctos. Común no gana puntos.
- [ ] La desconexión, selección y gracia no dan saldo. El saldo guardado se conserva al reconectar.
- [ ] Una baja PvP que llega con recuperación pendiente se aplica detrás de ella. Los avisos siguen el orden de guardado.

### 34. Poner guardias y límites a forajidos y asesinos

**Perfil.** `[versus.reputation_enforcement]` define por separado las claves de especie (`guard_species`), los grados de presa (`guard_targets`) y los grados rechazados por tienda (`deny_shop`), baúl (`deny_vault`) y traslado por comando (`deny_travel`). Cada lista se hereda del nivel anterior y una lista vacía desactiva esa regla. La distribución conserva la población y los accesos vigentes. El fixture agrega un centinela con datos propios y verifica su anuncio al entrar en vista. Quedan pendientes los valores de jugabilidad y las ubicaciones de la distribución.

**Interfaz.** Un guardia nace en su puesto y no vaga en reposo. Elige la presa elegible más cercana a su vista. Suelta al perseguido cuando entra en zona segura, cambia a un grado permitido o deja de ser visible. Al perderlo de vista, detiene la ruta aunque la presa vuelva antes del siguiente pulso. Los golpes recibidos no amplían los grados elegibles. En un mundo sin PvP queda pasivo y los grados no restringen los servicios. El traslado ordinario, incluso gratuito, consulta el grado al guardar el destino bajo el bloqueo de la fila. Mientras un guardado de reputación siga incierto, el traslado se rechaza sin debitar ni guardar el destino. El baúl vuelve a comprobar el grado al publicar la apertura y, si la deniega, suelta solo esa reserva. El traslado de un jugador por el comando de un miembro del personal conserva sus permisos propios.

- [ ] El centinela del fixture persigue a forajidos y asesinos, pasa por alto a comunes y advertidos, y abandona una ruta cuando la presa entra en zona segura.
- [ ] La tienda, el baúl y el traslado por comando rechazan los grados fijados en el perfil con avisos propios. Cada servicio usa su lista.
- [ ] En un mundo sin PvP el centinela no persigue a nadie y los servicios siguen disponibles.

## I. Cierre

### 35. Controlar velocidad y alcance

**Reglas vigentes.** `[attack_speed]` conserva dos créditos y repone uno cada 800 ms menos 5,33 por punto de velocidad, con un mínimo de 200 ms. El perfil distribuido usa `observe` y registra los excesos. Con `limit`, un pedido prematuro se descarta sin expulsión ni reintento automático. El alcance sigue en `[attack_reach]`. En modo límite, ni un golpe ni una habilidad rechazada por alcance o por las reglas de PvP anuncia la acción. Esos rechazos no gastan crédito. Las habilidades que usan el reloj compartido conservan su cadencia y las listas de área conservan sus topes de tiempo, listas y entradas de `[skills.area]`.

- [ ] Agotados los créditos, un golpe prematuro no hace daño ni se anuncia con `limit`. Con `observe` se registra y se aplica. Los pedidos inválidos no gastan crédito.
- [ ] Una secuencia sintética de cinco minutos con variación de latencia, a la cadencia permitida, no agota los créditos.
- [ ] Una caminata desde un origen adelantado por más de lo que permite el tiempo del paso se corrige a la celda del servidor. Los rechazos del recorrido cuentan y se registran sin sanción automática. La primera corrección conserva la tolerancia de origen vigente. Para cambiar de ruta, se toma la hora de recepción. Se admite el siguiente paso ya programado con un margen de un turno (50 ms en la configuración de ejemplo), acotado a un tercio del paso para distinguir un adelanto de medio paso. Se mantienen su fecha y sentido de avance. La ruta nueva fija la postura final. Si el servidor ejecuta el último paso primero, la aparición muestra la celda, el destino y la postura vigentes. El aviso siguiente publica el destino y la postura nuevos si se aplica el reemplazo. Si la muerte u otro flujo retira el pedido de la cola, su destino no se anuncia. Si el origen es la celda previa dentro del mismo margen, el recorrido parte de la celda actual y omite el primer paso si ya se dio. Se comprueba el terreno del recorrido efectivo. La tolerancia geométrica y el tramo de acceso se comprueban al adoptar un origen ajeno a la ruta.
- [ ] Las habilidades con reloj de ataque conservan el presupuesto existente. Una invocación rechazada por mapa, especie o número libre no consume un crédito. La ventana de un anuncio de área no admite más listas ni entradas que las configuradas.

**Pendiente.** Medir cinco minutos con un cliente real y revisar la tolerancia a la latencia y al retraso de los turnos con clientes de más de 30 FPS y, si se eligen, fijar intervalos propios por habilidad o sanciones de caminata.

### 36. Medir la carga con monstruos

**Archivos.** `docs/specs/evidencia/prueba-de-carga/` y `docs/specs/evidencia/etapa-4.md`.

- [ ] Repetir los casos de la etapa 3 con todos peleando contra monstruos: 800 en un mapa, 3.000 en los dos mapas y 3.000 en uno. Sumar 800 jugadores peleando entre sí en un mapa con PvP. Anotar el tiempo de vuelta, el uso del hilo, la cola de la fórmula y las desconexiones, con la máquina.
- [ ] Medir un mapa lleno de monstruos sin jugadores y con un solo jugador, para confirmar el costo de la regla de observadores.
- [ ] Escribir si un solo hilo alcanza o si hay que retomar la [decisión de hilos](../decisiones-abiertas.md). El tiempo buscado no está fijado: es una pregunta para Emanuel si el resultado queda cerca del límite.

### 37. Comprobar la paridad con el 1.02i y cerrar

**Archivos.** `docs/specs/evidencia/etapa-4-windows.md`, `docs/differences.md`, `docs/specs/README.md` y este plan.

- [ ] Un banco de casos compara función por función contra el C++ reconstruido: acierto, daño, XP individual y de grupo, pérdida al morir, sorteo de botín y Zen, y reputación.
- [ ] La misma conversación de la captura de combate, contra el servidor nuevo, da los mismos paquetes salvo lo que depende del azar.
- [ ] Escribir la guía para probar con dos clientes originales: matar, morir, subir de nivel, repartir puntos, levantar botín, usar una habilidad de cada clase, armar un grupo y pelear entre los dos en un mundo con PvP.
- [ ] Revisar que cada diferencia deliberada tenga su entrada y su prueba, y marcar en este plan las casillas con su PR.

## Cuándo está terminada

- Las 38 tareas que quedan en este plan, incluidas la 15a y la 15b en PR separados, están mergeadas, cada una con sus controles de `AGENTS.md` en verde.
- El [plan del catálogo](2026-12-24-catalogo-de-datos.md) reemplaza la tarea 17, con sus comprobaciones repartidas entre E4, P1 y E9. E10 activa la caída de ítems. Sus comprobaciones incluyen las que toma de las tareas 18 y 19. El editor del panel, P4 y P5, no frena el cierre.
- Arranque y recarga validan las mismas reglas. Con jugadores en línea se comprueban la publicación conjunta, la continuidad de las operaciones y los avisos de reinicio.
- Las siete revisiones de tramo y el cierre de etapa están publicados en GitHub.
- El banco de paridad pasa y la prueba de carga está anotada con su conclusión.
- La guía de Windows está escrita. Si Emanuel todavía no hace pruebas con Windows, queda pendiente como en las etapas 2 y 3 y no frena la etapa 5.

## Lo que queda para después

- **Recarga de contenido:** el catálogo y las tiendas. En esta etapa se validan y se informa el reinicio pendiente.
- **Antes de la etapa 5, con plan propio:** las mascotas del Dark Lord.
- **Etapa 5:** ventanas de tasas y condiciones de MUna, monstruos dorados, premios de evento y de misión, cajas, clanes y su guerra, Devil Square, Blood Castle, los mapas donde siempre se pelea y mezclas.
- **Otras generaciones:** el duelo, que llega en versiones posteriores al 1.02i.
- **PR de datos:** los demás mapas con sus monstruos y trampas. El terreno de otros 16 mapas ya está entre los archivos de tu servidor que guarda MuRet.
