# MUna · Reglas en Luau para MU Server

**Estado al 25 de diciembre de 2026.** El motor Luau y sus contratos en Rust viven en [GenmuOnline/MUna](https://github.com/GenmuOnline/MUna/tree/17d5128eaf8303051735faf5cca20b0cc322f78b). `mu-world` exige en cada mundo la [fórmula de experiencia por baja](planes/2026-12-22-etapa-4-combate.md#14-evaluar-la-fórmula-de-xp-en-muna-y-medirla) en Luau. Además admite, según lo que active cada mundo, reglas para [viajes](https://github.com/GenmuOnline/mu-server/pull/123), [comisiones de retiro](comision-de-baul.md), [pérdida de Zen por muerte](perdida-de-zen.md), [puntos por nivel](#puntos-por-nivel) y [kits](#cómo-se-configura), que se preparan al arrancar. Los contratos de [kits](planes/2026-12-18-muna.md#m1--ejecutar-un-módulo-con-un-único-contrato), [comandos y reset](#listeners-por-ámbito) tienen pruebas en la biblioteca. La [recarga de tasas y reglas](planes/2026-12-22-etapa-4-combate.md#15b-publicar-las-tasas-y-las-reglas-en-caliente) ya está integrada. Sigue pendiente conectar el reset al servidor.

El diseño de kits permite que el administrador elija el equipo de los personajes nuevos según clase y mundo. El mundo calcula los kits al arrancar y los usa en cada alta. La [recarga de módulos](../../apps/mu-world/tests/behavior/reload.rs#L271) afecta a las altas posteriores. La vista previa de cada mochila antes de activar un cambio sigue pendiente.

[Decisiones y estado](#decisiones-y-estado) · [Uso y alcance](#cómo-se-configura) · [Modelo de objetos](#modelo-de-objetos-de-muna) · [Objetos disponibles](#qué-puede-hacer-el-script) · [Recarga](#cómo-se-publica-una-revisión) · [Propiedades y retiro](#cómo-crece-el-catálogo) · [Eventos y premios](#eventos-y-premios-en-muna) · [Cajas por servidor](#probabilidades-de-las-cajas-por-servidor) · [Listeners](#listeners-por-ámbito) · [Comandos](#comandos-de-jugador) · [Alias](#alias-por-comando) · [Chat](#colores-del-chat-por-generación) · [Precio de /post](#nivel-y-costo-de-post) · [Plan de implementación](planes/2026-12-18-muna.md)

## Decisiones y estado

Actualización del 23 de diciembre de 2026. La columna central reúne las elecciones de diseño. La última distingue el trabajo comprobado de las entregas y decisiones pendientes. Los valores de ejemplo pertenecen a cada mundo.

| Tema | Qué se acordó | Estado y referencia |
|---|---|---|
| Proyecto | `GenmuOnline/MUna` público, sin licencia pública y con `publish = false`. Rust con Luau mediante `mlua 0.12.3`. Dependencia requerida por `mu-world`, fijada por revisión de Git. Los módulos se activan por mundo. | [M1 · PR #1](https://github.com/GenmuOnline/MUna/pull/1) pasó 19 pruebas locales y [M2 · PR #2](https://github.com/GenmuOnline/MUna/pull/2) pasó 32 en total. S1 está en [#119](https://github.com/GenmuOnline/mu-server/pull/119). S2 carga los módulos de kits de cada mundo al arrancar. La recarga S3 sigue en el [plan](planes/2026-12-18-muna.md). |
| Reglas disponibles en el mundo | Cada mundo activa sus módulos. En una muerte, Luau puede asignar pérdidas a la mochila y a los baúles disponibles de la cuenta. | [MUna #18](https://github.com/GenmuOnline/MUna/pull/18) y [mu-server #182](https://github.com/GenmuOnline/mu-server/pull/182). Si falla la evaluación, el mundo registra el error y usa los importes de TOML. El perfil incluido protege los baúles por defecto. |
| Objetos y acceso | Objetos con nombres del juego, propiedades para leer y métodos para pedir acciones. Referencias prestadas como en Eluna, sin punteros ni FFI para el autor de scripts. | El primer contrato ofrece clase, definición y kit. [Jugador, ganador y otros objetos](#modelo-de-objetos-de-muna) se incorporan con cada sistema. |
| Catálogo y kits | Catálogo por generación. Equipo y mochila por mundo y clase. Los dos anillos son opcionales y quedan apagados por defecto. El Dark Lord usa Short Sword y Small Shield en el ejemplo. | [Base TOML de #115](https://github.com/GenmuOnline/mu-server/pull/115). MUna propone entregas al preparar la revisión. [Nuevos tipos y propiedades](#cómo-crece-el-catálogo) requieren soporte de las reglas y del cliente cuando corresponda. |
| Configuración | TOML para datos, Luau para condiciones y fórmulas. Módulos pequeños, nombres semánticos, declaraciones de editor por generación y recarga revisada por mundo. | Generación de tipos probada aisladamente. Faltan el editor real y [la activación en el servidor](#cómo-se-publica-una-revisión). |
| Listeners | Un registro por evento y ámbito. Funciones locales o anónimas. Los comandos y el NPC comparten `on_reset`. | [Entregas por etapas](#listeners-por-ámbito). Los módulos de kits conservan su API. |
| Funciones | Admitir funciones locales con nombre y funciones anónimas con el mismo registro. Reutilizar una función en eventos compatibles. | [Ambos estilos](#funciones-y-comandos-de-jugador) funcionan en M1 con `on_starter`. Los módulos de kits, la experiencia, `/move`, la comisión del baúl y la pérdida de Zen se leen solo desde `scripts/` de la generación. |
| Eventos y cajas | Reglas de premio editables. Rust valida y registra el resultado. Modelos A por apertura y B dentro del grupo, con B por defecto para cajas. | [Premios](#eventos-y-premios-en-muna) y [cajas](#probabilidades-de-las-cajas-por-servidor) en diseño. La combinación Ancient y Excellent depende del perfil. |
| Chat y GM | Cada canal elige su color desde Lua sobre la paleta disponible. Sin comando de color. Nombre y mundo provienen del servidor. La marca de GM exige el permiso del mundo y el modo activo. | [Reglas de presentación](#colores-del-chat-por-generación) probadas con objetos de ejemplo. Verificar estilos y encabezado en cada cliente. |
| `/post` | Nivel mínimo y precio por servidor, fijo o calculado mediante una fórmula editable. Ante rechazo, aviso privado azul donde aparece `Leaving in…`, con el motivo y sin cobro. | [Configuración y fórmula](#nivel-y-costo-de-post) probadas fuera del juego. Faltan difusión, confirmación económica y ensayo en el cliente. |
| Alias | Cada comando de jugador puede tener varios nombres. Todos comparten la función, los permisos y los límites del comando original. | [Sintaxis y configuración por mundo](#alias-por-comando) probadas con entradas tipadas. La lectura de TOML le corresponde al adaptador. |
| `/reset` | Registro por nombre con `MUna.on_command`. El comando y el NPC comparten la regla de Lua. La [regla principal](resets.md#regla-principal-en-lua-para-volver-a-repartir) restaura los atributos iniciales de la clase y entrega puntos para repartir sin salir del juego. Cada mundo decide si habilita las entradas del reset y elige su fórmula. Cobro y cambios se confirman juntos. | [Listener](#un-reset-con-una-sola-regla) probado en la biblioteca y [medición de PostgreSQL](evidencia/resets-mundos-rapidos.md) aislada. Quedan abiertas las reglas para puntos excedentes y equipo incompatible. |
| Beneficios y VIP | Cada mundo resuelve el acceso VIP y los valores de su catálogo a partir de las concesiones vigentes de `account_vip_grants`. El perfil Luau `on_benefits` podrá proponer efectos o ajustes permitidos. | [Operación de V1 y diseño de V2](entrada-y-vip.md#beneficios-por-mundo). El perfil `on_benefits` sigue en diseño. |
| Chaos Mix | Recetas y porcentajes en TOML. MUna puede ajustar la tasa mediante una regla por mundo. Rust sortea y confirma el resultado. | [Spec](chaos-mix.md) y [plan de etapa 5](planes/chaos-mix.md). |
| Clientes | Conservar los objetivos de ediciones originales de Webzen, mundos que mezclan temporadas y extensiones negociadas para un cliente propio dentro de su generación. | [Backlog de #117](https://github.com/GenmuOnline/mu-server/blob/4ea81b0a1ab79330e4c49ae728c83744f007cba2/docs/specs/backlog.md). Cada perfil documenta la disposición y los bytes reservados de sus mensajes. La compatibilidad se prueba por cliente. |

## Cómo se configura

El dueño quiere sumar dos anillos al Dark Lord en un mundo. El personaje conserva su espada y su escudo. En `generations/season-1/scripts/welcome.luau` escribiría lo siguiente.

```lua
MUna.on_starter(function(kit, items, classes)
    if kit.class == classes.dark_lord then
        kit:add(items.ring_of_warrior_40)
        kit:add(items.ring_of_warrior_80)
    end
end)
```

Para incluir también a la elfa, cambiá la condición por `kit.class == classes.dark_lord or kit.class == classes.fairy_elf`.

Para todas las clases se omite la condición. Un segundo archivo, `festival.luau`, podría sumar dos cajas a cada personaje.

```lua
MUna.on_starter(function(kit, items)
    kit:add(items.box_of_luck, { count = 2 })
end)
```

El administrador elige qué módulos usar en el archivo que ya indica `world.content_settings`. Los límites del ejemplo sirven para ensayar. Los valores de operación quedan sujetos a medición.

```toml
[muna]
api = 1
modules = ["welcome"]

[muna.limits]
modules = 8
source_bytes = 65536
memory_bytes = 4194304
timeout_ms = 500
additions_per_class = 64
```

Con los [kits de la generación](../../generations/season-1/content/classes.toml), sin otras entregas activas y con la primera versión de `welcome`, estos son los cambios esperados.

| Lista en el mundo | Dark Lord | Las otras cuatro clases |
|---|---|---|
| `[]` | Short Sword y Small Shield | Conservan su kit |
| `["welcome"]` | Suma los anillos en 12 y 13 | Conservan su kit |
| `["welcome", "festival"]` | Suma los anillos en 12 y 13 y las cajas en 14 y 15 | Suman las cajas en 12 y 13 |
| `["festival"]` | Suma las cajas en 12 y 13 | Suman las cajas en 12 y 13 |

Para terminar la bienvenida, quitá `"welcome"` de la lista y publicá la revisión. Para retirar solo el segundo anillo, quitá esa línea del módulo. En ambos casos, quienes ya lo recibieron conservan sus ejemplares. Borrar un archivo que sigue seleccionado provoca un error de carga.

### Dónde rige cada cambio

| Alcance | Cómo se elige | Qué comparte |
|---|---|---|
| Generación | `world.generation` | Definiciones, clases, reglas de cálculo, perfil y fuentes disponibles en `scripts/` |
| Mundo | `world.content_settings` | Ajustes y lista ordenada de módulos de ese mundo |
| Módulo | Una entrada como `"welcome"` | Una regla independiente que puede habilitarse o retirarse completa |
| Clase | `kit.class == classes.dark_lord` | Todas las altas de esa clase mientras rija la revisión |
| Ejemplar | Una llamada a `kit:add` con sus propiedades | Valores iniciales de las copias pedidas en esa llamada |

Dos mundos pueden apuntar a la misma generación y seleccionar módulos distintos. Editar una fuente compartida afecta a cada mundo que la vuelva a cargar o arranque con ella. Para mantener dos variantes simultáneas, dales nombres distintos y seleccioná una en cada mundo. La consola actúa únicamente sobre el proceso en el que se ejecuta.

En S2, omitir `[muna]` al arrancar conserva los kits de TOML. Con la sección presente, `modules = []` conserva esos mismos kits y permite activar módulos más adelante. El arranque valida la versión de la API, la lista de módulos y los límites. Una configuración inválida impide abrir el mundo e informa el motivo. Cada mundo elige qué módulos activa. MUna es una [dependencia requerida de `mu-world`](#dos-repositorios-y-un-solo-juego). El archivo de ajustes y la consola del mundo son las únicas entradas administrativas de esta primera entrega.

La generación declara los datos y capacidades que presta el servidor. El mundo elige qué sistemas habilita y qué módulos carga. MUna conoce los contratos tipados de MU y evalúa las reglas sobre las vistas que entrega el anfitrión. La declaración de disponibilidad se resuelve por capacidades del perfil y del mundo. Esto permite reutilizar un módulo entre generaciones compatibles y tener dos mundos de la misma generación con decisiones distintas. El [reset por mundo](resets.md#activación-por-mundo) usa ese mecanismo.

### Qué conviene escribir en cada lugar

Para dar siempre los mismos objetos ya existe [`[[starter_grant]]`](items.md#entregas-adicionales-al-crear-un-personaje) en el PR #115. Es la forma más corta para una entrega fija y también funciona con la lista de módulos vacía. El ejemplo de los anillos permite comprobar que ambos caminos dan el mismo resultado. Activarlos a la vez suma ambas entregas.

Luau permite expresar una regla una sola vez y reutilizarla en varios mundos. Este módulo alternativo personaliza una Kris y usa una consulta real al juego para verificar el requisito que espera el autor.

```lua
MUna.on_starter(function(kit, items, classes)
    if kit.class == classes.dark_knight then
        assert(items.kris:required_strength(3) == 35)
        kit:add(items.kris, {
            level = 3,
            durability = 9,
            options = { luck = 1 },
        })
    end
end)
```

El Dark Knight conserva su hacha y recibe la Kris en la mochila. El requisito de fuerza se aplica al equiparla. Si una generación cambia la fórmula y deja de cumplirse la expectativa, la aserción detiene la publicación. Omití esa comprobación si el regalo debe adaptarse a la fórmula de cada generación.

### Puntos por nivel

Sin configuración, los puntos libres de cada subida salen de `[progression]` en el TOML resuelto (generación, perfil y ajustes del mundo). Un mundo puede sumar una regla opcional en su archivo de `mu-world`, no en los ajustes de contenido. El repositorio no incluye un script y ningún mundo la activa por defecto.

```toml
[stat_points_module]
path = "../generations/season-1/scripts/stat_points.luau"
source_bytes = 65536
memory_bytes = 4194304
execution_milliseconds = 2000
preparation_milliseconds = 60000
max_points = 100
```

Con la sección presente, las seis claves son obligatorias y una clave desconocida se rechaza. Los números son de ensayo y falta medirlos.

| Clave | Qué fija |
|---|---|
| `path` | Archivo Luau. Una ruta relativa parte de la carpeta del archivo del mundo. El destino real tiene que estar dentro de `scripts/` de `world.generation` |
| `source_bytes` | Tamaño máximo de la fuente, mayor que cero. Se lee una sola vez |
| `memory_bytes` | Memoria de cada máquina virtual, mayor que cero |
| `execution_milliseconds` | Plazo, mayor que cero, para compilar y registrar. Cada evaluación recibe otro igual |
| `preparation_milliseconds` | Plazo total, mayor que cero, desde la lectura hasta la última fila. Recorta los plazos anteriores |
| `max_points` | Mayor resultado admitido, de 0 a 65535 |

La regla recibe `level_up` (`class`, `level` alcanzado y `default_points`, el valor del TOML) y `classes`. Devuelve exactamente un entero entre 0 y `max_points`. Este ejemplo suma un punto al Dark Knight desde el nivel 221.

```lua
MUna.on_stat_points(function(level_up, classes)
    if level_up.class == classes.dark_knight and level_up.level >= 221 then
        return level_up.default_points + 1
    end
    return level_up.default_points
end)
```

`max_points` también limita lo que la regla devuelve sin cambiar: tiene que cubrir el mayor valor del TOML que se conserve.

El arranque y cada recarga admitida evalúan cada clase activa en cada nivel alcanzado, de 2 a `maximum_level`, con una máquina nueva por fila. Con cinco clases y tope 400 son 1995 evaluaciones. La tabla se reemplaza solo si todas responden bien. La subida de nivel consulta esa tabla y no ejecuta Luau. Con `maximum_level = 1` no hay filas y queda la del TOML.

El mundo no abre si falta `[progression]`, la fuente no se puede usar, una evaluación falla o se agota un límite. El error nombra el mundo, la línea y la clave `stat_points_module.path` de su archivo, y la fuente. Según el fallo agrega la fase, la clase, el nivel, y el límite con su valor.

Con `[stat_points_module]` presente al arrancar, la [orden `reload`](planes/2026-12-22-etapa-4-combate.md#15b-publicar-las-tasas-y-las-reglas-en-caliente) publica la tabla nueva junto con las tasas y las demás reglas al comenzar una vuelta. Si falla una sola fila, se conserva toda la revisión anterior. Cada baja conserva la tabla con la que se confirmó, aunque su XP llegue después.

Retirar el módulo con `reload` recupera la tabla del TOML del arranque. Se puede volver a activarlo con los mismos límites. Cambiar esos límites o editar `[progression]` pide reiniciar. Si el mundo arrancó sin `[stat_points_module]`, agregar la sección retiene **toda** la recarga hasta reiniciar, incluidas las tasas. La consola indica `stat_points_module`.

### Cómo leer los nombres del juego

La **clase** agrupa personajes del mismo tipo. La **definición** describe un tipo de ítem. El **ejemplar** es la pieza concreta que conserva el jugador. Por ejemplo, dos anillos 80 comparten definición y tienen identidades distintas. Una **casilla** identifica dónde está hoy cada pieza. Al moverla conserva su identidad.

El **kit** incluye lo equipado y la mochila inicial. Una **entrega** propone qué agregar al kit. La **revisión** identifica el conjunto preparado para un mundo. Un **módulo** reúne reglas que el administrador puede activar o retirar de ese mundo por nombre.

## Modelo de objetos de MUna

Tomamos de [Eluna](evidencia/muna.md#objetos-y-eventos-en-trinitycore-con-eluna) la posibilidad de recibir un objeto del juego y trabajar con sus propiedades y métodos. En Rust componemos cada vista con los datos y las operaciones que necesita la llamada. El adaptador de `mu-world` elige qué presta. MUna publica el contrato, limita su duración y describe los tipos al editor.

### Una clase y dos momentos del juego

En `on_starter` se prepara un `StarterKit` por clase, antes de que exista el personaje. `kit.class == classes.dark_lord` selecciona al Dark Lord aunque mañana se creen cien. `items.kris` es una `ItemDefinition`. Dos pedidos de esa definición generan dos ejemplares distintos al confirmar el alta.

En un futuro evento que reciba un `Player`, la condición equivalente sería `player.class == classes.dark_lord`. `CharacterClass` representa la clase de esa generación. Agregar una clase al catálogo conserva el tipo `Player` y requiere que las reglas, el perfil y el cliente la admitan. Así evitamos una subclase Rust por cada combinación de clase y temporada.

### Qué objetos existen en cada ámbito

| Ámbito | Objetos del contrato | Identidad y alcance |
|---|---|---|
| Primer contrato de kits | `StarterKit`, `CharacterClass`, `ItemDefinition` | `kit` reúne la clase y el método `add`. `classes` e `items` son vistas de las definiciones de la generación seleccionada. El módulo solo propone entregas. |
| Cuenta y personaje | `Account`, `Character`, `Player` | Una cuenta puede tener varios personajes guardados. `Player` representa la presencia de uno de ellos en el mundo. Al salir termina esa presencia. Un ingreso nuevo requiere otra referencia. |
| Entidades del mundo | `WorldObject`, `Unit`, `Player`, `Monster`, `NPC`, `GroundItem` | `WorldObject` describe lo situado en un mapa. Las unidades comparten consultas del juego cuando corresponda. Una pieza en el suelo tiene posición, aunque carece de vida y de movimiento propio. |
| Pertenencias | `Inventory`, `Equipment`, `Item` | Las dos primeras vistas describen ubicaciones. La pieza conserva su identidad al cambiar de casilla. Dos piezas de la misma definición pueden tener durabilidad distinta. |
| Grupos y entorno | `Party`, `Guild`, `Map`, `World` | Cada evento delimita las consultas permitidas sobre participantes, mapa y mundo. Conocer al jugador no concede acceso a toda su cuenta o gremio. |
| Partida | `Event`, `Winner` | `Event` identifica una edición concreta de la actividad. `Winner` permite proponer un premio para el ganador confirmado de esa edición. |
| Catálogo futuro | `MonsterDefinition`, `SkillDefinition`, `MapDefinition` | Describen tipos de monstruo, habilidad y mapa. La definición de un monstruo puede corresponder a muchas apariciones independientes. |

Solo la primera fila forma parte de `MUna.on_starter`. Las demás orientan entregas futuras. Cada objeto se incorpora con su primer caso real y sus pruebas. El editor ofrece los mismos miembros que la llamada admite.

### Composición en Rust

Evitamos el nombre `User` porque deja abierta la distinción entre cuenta y personaje. La [identidad del jugador](../../crates/game/src/world.rs) dura hasta su salida. El [personaje](../../crates/storage/src/characters.rs) y la [cuenta](../../crates/storage/src/accounts.rs) tienen identificadores persistentes distintos. También se separan los [atributos de una pieza](../../crates/game/src/items.rs) de su [identidad guardada](../../crates/storage/src/items.rs). La vida de una referencia de Luau se limita a la función. Vence al terminar la llamada, incluso si la regla falla.

Un jugador y un monstruo pueden compartir una consulta de posición. Para compartirla en Rust se puede extraer un método común o un `trait` pequeño cuando existan ambos consumidores. Consultar la posición, recibir daño, moverse, equipar y poseer un inventario son capacidades independientes. Un monstruo que comparte la consulta de posición con el jugador no adquiere por ello métodos de equipo. `WorldObject` y `Unit` expresan esas coincidencias en el diseño. No obligan a crear una jerarquía de estructuras ni un registro global de objetos.

Una propiedad como `kit.class` lee un dato. Un método como `items.kris:required_strength(3)` expresa un cálculo. Una acción como `kit:add` produce un pedido que Rust valida. Se conserva una sola forma por operación para que los ejemplos, el autocompletado y los errores coincidan. El ámbito de la llamada limita tanto el objeto como los métodos que se extraigan de él.

## Qué puede hacer el script

`MUna.on_starter` registra una función que prepara el kit de una clase. Cada módulo de kits registra exactamente una durante su carga. Una función que termina sin llamar a `add` aporta cero objetos. Puede omitir argumentos finales que no use. El registro y la función terminan sin devolver valores. Registrar otra función durante la ejecución, registrar dos veces o devolver una decisión de otro contrato es un error.

| Nombre en el editor | Significado |
|---|---|
| `kit.class` | Clase cuyo kit se está preparando. Es el mismo objeto que la entrada correspondiente en `classes` |
| `classes.dark_lord` | Clase de la generación, comparable por igualdad. `.key` permite consultar su nombre estable |
| `items.kris` | Definición de la Kris en el catálogo de esa generación |
| `items.kris.key` | Nombre estable de la definición |
| `items.kris.durability` | Valor base de catálogo, previo a las bonificaciones del ejemplar |
| `items.kris:required_strength(3)` | Fuerza requerida por una Kris +3 sin opciones. Usa `ItemDefinition::requirements` de Rust |
| `kit:add(item)` | Pide un ejemplar con los valores normales de la definición |
| `kit:add(item, settings)` | Pide uno o más ejemplares con los valores de esta llamada |

`classes` e `items` tienen solo los nombres de la generación cargada. Al leer `classes.dark_lrod` o `items.kriss`, la revisión falla con el nombre desconocido y una sugerencia si existe. Comparar una clase con una cadena de texto puede dar falso en Luau sin producir un error. El editor debe poder advertirlo y la vista previa muestra los módulos que no aportaron nada. La comprobación al cargar cubre los accesos ejecutados, incluso los que ocurren solo con una clase.

Las definiciones, las clases, las vistas y la API se exponen en modo de solo lectura. Para `kit:add` se exige el kit de la llamada y una definición prestada por ese mismo catálogo. Una cadena, una tabla con el campo `key` o una referencia vencida son inválidas. El único efecto permitido es sumar pedidos a una lista temporal de Rust.

### Propiedades de la entrega

| Campo opcional | Al omitirlo | Validación |
|---|---|---|
| `level` | Mejora 0 | Desde 0 hasta la mejora máxima de la definición |
| `durability` | Máximo calculado para la mejora y las opciones | Valor inicial aceptado por el constructor del kit. El perfil interpreta este campo como cantidad para flechas y vida para Dark Raven |
| `options` | Sin opciones | Tabla de nombres y grados permitidos por la definición y por `OptionKind` |
| `count` | Un ejemplar | Entero positivo que cabe en el campo de cantidad, sujeto al límite del mundo y al espacio real |
| `slot` | Primer espacio de mochila donde cabe | En 1.02i, equipo de 0 a 11 o mochila de 12 a 75. Una posición explícita exige una sola copia |

`count = 2` crea dos ejemplares con identidades distintas. Cada llamada copia los valores en ese momento. Modificar la tabla de opciones después de llamar a `add` no modifica lo ya pedido.

Los anillos `ring_of_warrior_40` y `ring_of_warrior_80` son definiciones distintas. Los números 40 y 80 identifican las variantes. Se entregan con mejora 0. El nivel fijo que viaja al cliente lo resuelve el perfil. Intentar crearlos con mejora 1 o equiparlos en el lugar 10 de un personaje de nivel 1 falla con el [catálogo actual](../../generations/season-1/content/items.toml).

El adaptador comprueba cantidad de argumentos, tipos y campos antes de convertir. Rechaza claves desconocidas, enteros fuera de rango, texto numérico, fracciones, infinitos, valores indefinidos, tablas con metatabla y referencias cíclicas. Un campo ausente en Luau incluye el caso `nil`. Se inspeccionan los valores originales porque las conversiones normales de `mlua` admiten algunas coerciones. Un error descarta la propuesta completa de ese mundo.

### Ayuda en el editor

La orden `mu-world --config config/mu-world.toml --muna-types > muna.d.luau` genera declaraciones de Luau sin abrir una conexión, ejecutar las reglas ni iniciar el mundo. Combina las firmas de la API con las clases y los ítems del catálogo validado. Un editor compatible con declaraciones de Luau podrá completar `classes.`, `items.` y los campos de `kit:add`. Al cambiar la generación o la versión de la API se vuelve a generar el archivo. Rechaza una `muna.api` distinta de la del servidor, igual que el arranque. El servidor valida la configuración aunque el editor esté desactualizado.

## Diseño del motor

### Qué se toma de otros proyectos

| Referencia | Idea que se adopta | Aplicación en MUna |
|---|---|---|
| Eluna en TrinityCore y MaNGOS | Funciones registradas por evento, objetos del juego con métodos y referencias de vida controlada | El autor opera con una clase y una definición reales. Rust delimita qué puede pedir en cada evento |
| ALE en AzerothCore | Posibilidad de probar scripts sin reiniciar todo el servidor | El administrador revisa el resultado antes de activar el cambio en su mundo |
| Neovim | Un espacio de nombres reconocible, módulos pequeños y firmas documentadas y versionadas | `MUna`, nombres explícitos y ayuda de editor propia de la generación |
| Módulos de NixOS | Declaraciones con tipo, reglas de composición y diagnóstico de conflictos | Se distingue entre reemplazar el kit base y sumar entregas. Cada contribución conserva su origen |
| Rust | Errores que ayudan a corregir la causa | El diagnóstico ubica los dos pedidos en conflicto, propone una corrección y explica qué sigue activo |
| Factorio | Separación entre preparar datos y actuar durante la partida | Los kits quedan resueltos antes de admitir altas. Las reglas que necesitan al jugador tendrán otro contrato |

La [experiencia de las comunidades](evidencia/muna.md#qué-valoran-los-usuarios-y-qué-adaptar) orienta el diseño. El primer ejemplo cabe en un archivo y cada campaña adicional se puede activar por separado. Los autores eligen clases e ítems por nombre, consultan propiedades con `kit.class` y piden acciones con métodos como `kit:add`. Cada operación tiene una única forma documentada.

El [anexo de evidencia](evidencia/muna.md) identifica las fuentes consultadas y los ensayos. La implementación sería propia. La inspiración en otros motores no implica compatibilidad con sus scripts o licencias de código.

### Rust, C++ y el lenguaje de los módulos

| Alternativa | Ventaja | Costo para este servidor |
|---|---|---|
| Motor y contratos en Rust con `mlua` y Luau | Préstamos acotados de datos reales, tipos para el editor, interrupción y límite de memoria de la máquina virtual | Luau requiere compilador de C++ al construir. Hay que comprobar el aislamiento y las compilaciones en los sistemas admitidos |
| Rust con `mlua` y Lua estándar | Facilita reutilizar conocimiento y bibliotecas de la versión de Lua elegida | Cambia el control de ejecución y aislamiento. Habría que rehacer y ensayar esas protecciones y resolver aparte la experiencia de tipos |
| Motor y adaptador de eventos en C++ | Integración directa con la API nativa de Luau y con un servidor que ya tuviera objetos en C++ | En MU Server hay que traducir objetos, errores y vidas entre Rust y C++. El proyecto prohíbe `unsafe` en código propio y habría que mantener otra frontera de compilación y pruebas |

La elección del motor en Rust permite conservar las fórmulas y los tipos actuales. Recomiendo empezar con la combinación probada en el [estudio del motor](motor-de-lua.md) y el prototipo, `mlua 0.12.3` con `luau`. La propuesta adelanta el primer uso de Luau a un caso de contenido de la etapa 3. El diseño original lo esperaba en la etapa 4. No hay mediciones comparativas que justifiquen una elección por velocidad.

### Dos repositorios y un solo juego

```text
GenmuOnline/MUna
    muna ──► mlua ──► Luau

mu-server
    mu-world ──► muna      dependencia requerida en #123
        ├──────► content ──► game
        └──────────────────► game
```

| Responsable | Qué le pertenece |
|---|---|
| `GenmuOnline/MUna` | Versión del contrato, firmas de Luau, registros de `on_starter`, `on_command` y `on_reset` según el perfil, compilación, entorno permitido, límites, duración de cada llamada y errores del motor |
| `apps/mu-world` | Adaptador local a los objetos del juego, elección del mundo, lectura de módulos, comprobación del perfil del cliente, consola y publicación |
| `crates/content` | Ajustes y orígenes, catálogo, composición de propuestas tipadas con TOML y construcción de kits |
| `crates/game` | Tipos y reglas puras del ítem, la grilla y el equipo. Para enumerar el catálogo se propone únicamente una vista inmutable y ordenada, `ItemCatalog::definitions()` |
| `crates/storage` | Alta transaccional, identidad, historial y recuperación existentes |

Separar el repositorio permite probar el contrato y publicar versiones del motor por separado. Cuesta coordinar dos revisiones, sus pruebas y el acceso del servidor y de CI al código. Una implementación local habría permitido modificar ambas partes con un solo cambio. Para mantener el costo bajo, el repositorio separado empieza con una biblioteca. El programa, el adaptador y los módulos de cada generación siguen en MU Server.

La biblioteca recibe el código fuente y una función Rust del adaptador que construye los argumentos de la llamada. La biblioteca de M1 usa `Module::compile` para compilar una fuente y `Module::run` para ejecutarla en un entorno nuevo con ese adaptador. El motor conoce los nombres y el contrato del evento. El adaptador conoce cómo obtener una definición del catálogo y convertir un pedido en `content::StarterAddition`. Las pruebas entre ambos deben detectar si un campo documentado cambia de tipo, desaparece o acepta valores inválidos.

La entrada original de M1 reexporta `muna::mlua`. El adaptador puede usar la entrada tipada de M2, `Module::prepare_kit`, implementando `muna::ItemDefinition` sobre una vista local. La biblioteca devuelve `StarterGrant` con la línea de cada solicitud. Esto permite reutilizar las comprobaciones de la interfaz y conservar el origen de cada diagnóstico. MUna carece de dependencias de `mu-server`. Una segunda copia de `game` obtenida por Git tendría tipos distintos de los del espacio de trabajo y complicaría esos préstamos.

El [PR #123](https://github.com/GenmuOnline/mu-server/pull/123) fijó por primera vez la dependencia requerida en `96b933ed1610122e363e809c71df53e67ebdd1f0`. La [comisión de retiro del baúl](planes/2026-12-21-comision-de-baul.md#resultado-local) se integró con `2df7c16`. La carga de reglas del [PR #202](https://github.com/GenmuOnline/mu-server/pull/202) usó `a3d01c7ff29da3d8289fa50a56463576033913e9`, del [PR #20 de MUna](https://github.com/GenmuOnline/MUna/pull/20), que agregó el contrato de experiencia por monstruo. [El manifiesto](../../apps/mu-world/Cargo.toml) y [Cargo.lock](../../Cargo.lock) fijan ahora `17d5128eaf8303051735faf5cca20b0cc322f78b`, del [PR #21 de MUna](https://github.com/GenmuOnline/MUna/pull/21), que agrega el contrato de puntos por nivel. `--no-default-features` desactiva la ofuscación y conserva MUna. Cada mundo elige qué módulos activa. El plan de kits mantiene la comprobación del origen Git, las licencias y la resolución desde una copia limpia. La versión del contrato de scripts, `api = 1`, es independiente de la revisión de la biblioteca y del protocolo de la generación.

### Qué ve el autor de una regla

MUna define la API que usan los módulos. La biblioteca externa `mlua` conecta Rust con la máquina virtual de Luau mediante una interfaz nativa interna (FFI). El adaptador puede prestar un objeto real del juego como `userdata` y publicar únicamente las operaciones permitidas para esa llamada. Por ejemplo, `items.kris:required_strength(3)` consulta la fórmula existente y `kit:add(items.kris)` propone una entrega. La primera operación lee datos y la segunda agrega un pedido que aún debe validar el servidor.

Los módulos no reciben direcciones de memoria, punteros utilizables, acceso genérico a FFI ni carga de bibliotecas nativas. Un método que necesite modificar el juego deberá tener un contrato específico del evento y pasar por las reglas del servidor. Una interfaz binaria para plugins nativos de terceros requeriría una decisión aparte. La [comparación con Eluna y Neovim](evidencia/muna.md#objetos-prestados-y-acceso-nativo) explica el motivo.

### Vida de los objetos

1. El mundo elige cada módulo declarado una sola vez y compila el texto. Para cada par de módulo y clase, MUna crea una máquina virtual nueva, ejecuta el registro y llama a la función. Con dos módulos y las cinco clases actuales se obtienen diez ejecuciones al preparar una revisión y cero al crear personajes.
2. El adaptador registra los campos y métodos permitidos con `Lua::register_userdata_type`. Dentro de `Lua::scope` presta las referencias a `game::ClassKey` e `ItemDefinition` mediante `create_any_userdata_ref`. Reutiliza la misma referencia de clase en `kit.class` y en `classes` para que la igualdad sea natural. Las tablas de acceso están protegidas contra escritura y fallan al consultar un nombre ausente.
3. `kit:add` es una función de Rust ligada a esa llamada. Comprueba el receptor y obtiene la definición mediante `borrow_scoped`. El resultado contiene claves propias, campos tipados y el origen del pedido, con módulo, clase, archivo y línea de la llamada. La lista queda privada hasta que la función termina sin errores.
4. Al salir del ámbito se invalidan las funciones y referencias prestadas, incluso si el script las guardó. Se descarta la máquina virtual. Hacia el resto del servidor solo salen valores de Rust. Ningún préstamo cruza una espera asíncrona, una transacción o un cambio de revisión.

Esta separación evita que una clase herede el estado de la anterior, un problema observado en el [ensayo de resets](evidencia/contrato-de-resets.md). El costo de preparar entornos crece con el número de clases y módulos. Se mide al cargar antes de considerar reutilizarlos.

### Entorno y presupuestos

Los scripts son código de operadores de confianza. El aislamiento reduce errores y el acceso accidental a recursos. Ejecutar código hostil de terceros requeriría evaluar aislamiento de proceso y límites del sistema operativo.

- El mundo resuelve una clave de módulo simple, como `welcome`, a un único archivo UTF-8 bajo `scripts/` de la generación. La clave usa letras ASCII, dígitos, `_` y `-`. Rechaza rutas arbitrarias, archivos ausentes, enlaces que escapen del directorio, dos claves que solo difieren en mayúsculas y dos claves que llegan al mismo archivo, sea por enlace simbólico o duro. Fuera de Unix se comparan las rutas resueltas y un enlace duro no se detecta. El orden es el de `modules`. Solo se compila texto. El programa nunca acepta bytecode externo.
- El entorno inicial permite `MUna`, `assert`, `error` e `ipairs`. Se excluyen reloj, azar, E/S, red, base, depuración, carga dinámica, acceso al entorno global, corrutinas y captura de errores por el módulo. `mlua` instala por defecto `require` con acceso al sistema de archivos y `loadstring` para Luau. Además de `sandbox(true)` se debe construir un entorno cerrado sin acceso indirecto a esos nombres.
- Se validan límites positivos antes de cargar. `modules` acota la cantidad de fuentes, `source_bytes` su tamaño total y `additions_per_class` la suma de copias pedidas por todos los módulos para cada clase. Se comprueba antes de reservar o expandir la lista. Los límites de cantidad y geometría del juego siguen vigentes.
- `memory_bytes` limita la memoria de **cada máquina virtual** mediante `set_memory_limit`. El compilador, los archivos leídos y las estructuras de Rust consumen memoria adicional. Se propone ejecutar los pares en serie y medir también el máximo del proceso.
- `timeout_ms` es el presupuesto total para preparar una revisión. El motor usa `set_interrupt` y el anfitrión verifica el plazo antes y después de cada trabajo, incluida la compilación. Una operación nativa puede devolver el control después del plazo. Un resultado tardío pierde la posibilidad de publicarse.

El autor debe usar listas ordenadas para decidir el orden de los regalos. El recorrido de un diccionario en Luau no garantiza un orden estable. Las pruebas de ejemplo comparan dos preparaciones independientes. La publicación usa exactamente el resultado revisado.

## Cómo se publica una revisión

### La misma construcción para TOML y Luau

[`CharacterService`](../../apps/mu-world/src/characters.rs) toma la revisión vigente al iniciar el alta y conserva sus kits hasta responder. La siguiente alta ya puede usar otra revisión.

1. `content::load_for_database(folder, game_profile, settings, vip_profile)` lee los ajustes una sola vez y devuelve `ServerContent` con la generación, sus reglas resueltas y los ajustes opcionales de MUna como datos tipados. El perfil de juego sigue siendo obligatorio. `mu-world` valida la versión y prepara las reglas antes de anunciar el mundo. Un error de arranque identifica el problema e impide abrir con premios incompletos.
2. El adaptador convierte cada llamada aceptada en `StarterAddition` con su clase, definición, mejora, durabilidad opcional, opciones, cantidad, posición opcional y origen. `Generation::starter_classes` recibe la lista en memoria y recompone todas las clases desde las fuentes de base. Conserva la diferencia entre una durabilidad indicada y una calculada. El TOML temporal del prototipo queda fuera de esta integración.
3. Se valida la lista original de la generación. Si el mundo omite `starter_items`, la hereda. Una lista presente la reemplaza, incluso `[]`. Luego se concatenan los bloques `[[starter_grant]]` activos de la clase en orden de archivo y los aportes de los módulos en orden de lista y de llamada. Nunca se parte del kit producido por la revisión anterior. Reaplicar una regla determinista produce el mismo kit sin acumular entregas.
4. El [constructor común](../../crates/content/src/classes/items.rs) reserva **todas** las posiciones explícitas antes de ubicar los objetos automáticos, incluidas las posiciones que pide el último módulo. Busca el primer rectángulo libre de izquierda a derecha y de arriba abajo en la mochila. Un conflicto entre dos posiciones fijas se informa con ambos orígenes. No se descarta un regalo para hacer lugar a otro.
5. `content` y `game` validan cada ejemplar, sus opciones y durabilidad, la geometría y los requisitos del equipo de la clase al nacer. [`mu-world`](../../apps/mu-world/src/config/generation.rs) comprueba la representación de cada pieza en el inventario y la vista de equipo de creación contra el perfil del cliente. Cualquier error en una sola clase invalida todas las propuestas de esa revisión.

Por ejemplo, si el primer módulo pide dos anillos sin lugar fijo y el último reserva la casilla 12 para una caja, la caja queda en 12 y los anillos en 13 y 14. Si ambos reservan 12, la publicación falla. Si ambos piden la misma caja sin lugar fijo, el personaje recibe dos cajas. La vista previa permite distinguir quién pidió cada una.

### En caliente y por mundo

La vista previa de kits de S3 cubre **la selección de módulos y su código**. El catálogo, las clases, los kits TOML, los límites y la selección del perfil permanecen fijados al arranque. Esta decisión acota el cambio a los kits de altas futuras. Para extender la recarga al catálogo habrá que coordinar también las vistas del inventario, el ingreso y los jugadores conectados.

La [preparación del arranque](planes/2026-12-22-etapa-4-combate.md#15a-preparar-y-validar-las-reglas-del-mundo) reutiliza S2. La [recarga de la etapa 4](planes/2026-12-22-etapa-4-combate.md#15b-publicar-las-tasas-y-las-reglas-en-caliente) valida juntas las tres tasas, la fórmula de XP y las reglas de kits, traslado, comisión del baúl y puntos por nivel. Solo el hilo del mundo publica al empezar una vuelta. S3 sumará `muna check` y `muna apply`. Cada operación conserva la revisión que tomó antes de esperar.

| Orden propuesta | Resultado |
|---|---|
| `muna check` | Prepara una revisión y muestra qué suma, mueve o retira por clase, las posiciones y propiedades finales, los módulos sin aportes y un identificador para aplicarla |
| `muna apply <revision>` | Activa el resultado preparado si todavía pertenece a este mundo, este arranque y esta versión de base |

La consola de `mu-world` reserva una operación por mundo hasta la respuesta. Mientras espera `check`, `apply` o `reload`, rechaza las otras órdenes de ese conjunto sin alterar la pendiente. Empezar una preparación aceptada (`check` o `reload`) descarta la vista previa anterior, incluso si falla. Una base vencida impide publicar.

`Program` guarda las capas de tasas de generación y perfil de la última lectura válida admitida para la selección en uso, aparte de la revisión de juego. Empiezan con las del arranque. Antes de liberar la reserva, `reload` las actualiza al confirmar una publicación o una lectura sin cambio por igualdad. En este último caso sigue la misma revisión. Un rechazo, una cancelación, otra selección o un conjunto retenido íntegro para reinicio dejan las capas intactas. `check` y `apply` tampoco las modifican.

En `muna check`, `MunaSettings::reread_modules` relee el archivo de ajustes del mundo. Compara los ajustes fijos con el arranque y resuelve las tasas sobre las capas guardadas para compararlas con las vigentes. Por ejemplo, si el mundo fija XP ×5 y el perfil pasa de 1,5 a 5, `reload` guarda el 5 del perfil sin publicar. Quitar el reemplazo del mundo permite revisar y activar kits con XP ×5. Si las tasas difieren, pedir `reload` cuando ya exista 15b y reinicio hasta entonces. Se rechazan cambios semánticos en los ajustes fijos, incluida la eliminación de `[muna]`. Para vaciar la lista se escribe `modules = []`. Los archivos de la generación ajenos a los módulos de kits quedan fuera de esta lectura.

El trabajo pesado corre fuera del hilo de simulación, de las transacciones y del ciclo que atiende admisión y apagado. Se lee una vez cada fuente elegida para esta preparación. Se recompone el conjunto entero porque dos módulos pueden competir por una misma casilla. Si falla una lectura, compilación, ejecución, comprobación del perfil o límite, se descarta el candidato y el mundo sigue con la revisión vigente. La consola identifica mundo, clase, módulo, archivo, línea cuando se dispone de ella y motivo.

El identificador del candidato combina mundo, arranque y un número creciente. El candidato conserva además la revisión de la cual partió. Se rechaza un identificador vencido, ajeno o ya aplicado.

Al aceptar la parada, incluido `shutdown 0`, invalidar en el acto la vista previa y cancelar toda preparación o publicación pendiente. Durante la cuenta rechazar `reload`, `muna check` y `muna apply`, aun con un identificador antes válido. Un resultado tardío no puede restaurar la vista previa. Si la publicación ganó, conservar su resultado. Antes de cerrar el editor, imprimir una sola vez las respuestas pendientes, incluidas las ya encoladas. Una cuenta rechazada o una confirmación cancelada dejan todo como estaba. La [tabla de apagado de 15b](planes/2026-12-22-etapa-4-combate.md#15b-publicar-las-tasas-y-las-reglas-en-caliente) distingue las respuestas de las salidas en silencio.

`apply` consume el candidato sin releer archivos ni ejecutar Luau. El mismo publicador de `reload` sustituye en un paso la referencia compartida, cambiando solo los kits revisados de todas las clases, su lista y fuentes. Conserva las tasas y las demás reglas vigentes. Las altas copian una referencia inmutable antes de esperar. Una edición hecha en disco después de `check` queda para el próximo ensayo. El servidor vuelve a leer los archivos al reiniciar. Conviene conservar en control de versiones las fuentes activadas para poder reproducir el arranque.

### Cómo corregir una entrega antes de activarla

Para empezar, basta con el [módulo de bienvenida](#cómo-se-configura). Cuando llegue una campaña, agregá `festival` a la lista de ese mundo. Así se pueden retirar las cajas al finalizar el evento sin editar la regla de los anillos. Para una entrega fija también se puede usar solo TOML.

En el ejemplo del Dark Lord, cambiá las dos líneas siguientes en sus respectivos archivos y mantené el segundo anillo en posición automática.

| Archivo | Línea | Pedido de prueba |
|---|---|---|
| `welcome.luau` | 3 | `kit:add(items.ring_of_warrior_40, { slot = 12 })` |
| `festival.luau` | 2 | `kit:add(items.box_of_luck, { slot = 12 })` |

Con ambos módulos seleccionados en ese orden, esta sería una salida de `muna check`.

```text
Mundo 1 · Dark Lord · dos objetos reservan la casilla 12
  welcome.luau, línea 3    Ring of Warrior 40
  festival.luau, línea 2   Box of Luck

Para conservar el anillo en 12, quitá slot de la caja y volvé a ejecutar muna check.
La revisión activa sigue vigente.
```

La consola muestra una posible corrección. El administrador decide qué objeto mover. Si se deja `kit:add(items.box_of_luck)`, sin otras entregas, la vista previa del Dark Lord debe atribuir los anillos en 12 y 13 a `welcome` y la caja en 14 a `festival`. Se activa con `muna apply <revision>`. Para retirar la campaña se vuelve a `modules = ["welcome"]`, se revisa el resultado y se aplica. Quienes ya recibieron una caja la conservan.

### Qué pasa con un alta en curso

| Momento | Resultado visible |
|---|---|
| Se acepta un pedido de creación bajo la revisión A | `CharacterService::create` fija A antes de su primera espera, incluso si debe consultar los requisitos de la cuenta |
| Se publica B mientras la consulta está pendiente | El pedido sigue con A para los objetos y la vista de creación. Las altas siguientes toman B |
| PostgreSQL confirma | Personaje, objetos e historial quedan juntos. Se responde con el equipo correspondiente a la misma revisión |
| Se pierde la respuesta a la confirmación | El mundo [consulta el comprobante original](../../apps/mu-world/src/presence/creation.rs) con su propio plazo. Si persiste la incertidumbre, cierra la conexión y permite verificar el alta al volver a listar |
| Se recibe otro paquete `F3 01` | Es un nuevo pedido. El cliente 1.02i carece del identificador interno de la operación anterior |
| Se reconecta, reingresa o restaura un personaje | Conserva sus objetos e identificadores. No vuelve a recibir el kit |

Un reintento interno conserva el resultado preparado y el comprobante de la operación. La recarga jamás vuelve a ejecutar un premio a raíz de una confirmación incierta. Si se retira una campaña, todavía puede terminar un alta que ya había tomado la revisión anterior.

Para volver atrás, restaurá las fuentes y la lista deseadas y repetí `muna check` y `muna apply`. Se vuelven a validar sobre la base vigente. Las entregas confirmadas quedan firmes. Los identificadores de la revisión de reglas son locales al arranque y el primer alcance no requiere un historial persistente de scripts.

## Cómo crece el catálogo

El [contrato de ítems del PR #114](https://github.com/GenmuOnline/mu-server/blob/f2e643e43f80a131b88ce69cc539de5f9ece1212/docs/specs/contratos-lua-items.md) distingue definiciones, plantillas, políticas y estado de cada pieza. Esta propuesta concreta primero los kits que pueden resolverse **antes** de conocer al jugador. El mismo criterio sirve para distinguir qué tiene que editar el dueño al agregar o retirar un objeto.

| Intención | Cambio para el dueño | Alcance y condición |
|---|---|---|
| Una Kris +3 con suerte para los nuevos | `kit:add(items.kris, { level = 3, options = { luck = 1 } })` | Disponible en la API propuesta. La pieza sigue siendo una Kris con los valores guardados |
| Reutilizar la misma variante en varias reglas | Una plantilla con clave propia como `welcome_kris` | Extensión del contrato anterior. Se resuelve al cargar y se valida como cualquier pedido. Retirarla deja los ejemplares entregados |
| Una espada distinta | Una entrada `[[item]]` con clave estable y representación propia en el TOML de la generación. Con el [catálogo de datos](planes/2026-12-24-catalogo-de-datos.md), una revisión publicada desde el panel | El catálogo ya acepta definiciones del modelo conocido. Después de validarla y desplegarla se podrá usar desde `items` y completar su nombre en el editor |
| Cambiar una restricción para todas las Kris de un mundo | Declarar una propiedad como `min_trade_level` y el permiso que la consume | Extensión futura por mundo e ítem. Se aplica también a las Kris existentes cuando se evalúa el permiso en ese mundo |
| Ligar una pieza a una cuenta | Rasgo persistente del ejemplar | Exige guardar el vínculo y comprobar todos los caminos de transferencia, incluidos mundos compartidos y restauración |
| Dar un efecto nuevo a una espada | Definir el significado del efecto en Rust y los valores configurables en datos | Requiere un consumidor y compatibilidad con el cliente. Los atributos calculados se obtienen de la definición y el ejemplar |

### Agregar, personalizar y retirar con seguridad

Para una nueva identidad se conserva el [diseño de ítems](items.md). Una variante del cliente con nivel fijo necesita una clave distinta cuando el nivel cambia la identidad. El catálogo valida claves únicas, geometría, representación, clases, opciones y límites. Un número que cabe en el paquete todavía requiere verificar recursos, nombre, aspecto y comportamiento en el cliente. Una definición hipotética como `frost_kris` no tiene una representación verificada en el 1.02i actual.

Si se añade herencia de definiciones, propongo una sola base, cambios explícitos y resolución previa de las bases. Una lista omitida se hereda y una lista presente reemplaza la anterior. La clave y la representación de una identidad nueva deben declararse. Una referencia inexistente, un ciclo o una representación ambigua bloquean la publicación. Un generador Lua de plantillas podría producir los mismos registros tipados que TOML, con una única fuente por clave.

Una propiedad privada de una regla necesitará nombre, tipo, alcance, rango, valor inicial y consumidor registrado. Por ejemplo, una política de comercio puede consultar el nivel mínimo del receptor para cada objeto ofrecido en ambos sentidos. Rust mantiene las comprobaciones de dueño, permisos, saldo, espacio y aceptación. Si la restricción debe acompañar al ejemplar entre mundos, hay que acordarla entre todos o persistirla en la pieza.

Para retirar un regalo de futuras altas alcanza con quitar su aportación de todos los módulos o bloques que lo entregan. Para retirar **todas** las emisiones de una definición habrá que controlar también premios, tiendas, recetas y entregas administrativas al incorporar esos sistemas. Una futura política `issuance = "retired"` bloquearía las nuevas emisiones y conservaría la definición legible. Ninguna de esas operaciones revoca un ejemplar concreto.

Cuando varios mundos comparten objetos, primero se instala la definición con la entrega desactivada en cada consumidor. Se verifica `check_compatible_with` en cada sentido que corresponda y luego se habilitan las entregas. Una vuelta atrás conserva toda clave necesaria para leer ejemplares ya emitidos. La recarga del catálogo protege las claves publicadas, la geometría, la representación, las opciones, las mejoras admitidas y los máximos de durabilidad. Borrar una definición exige una migración coordinada que incluya personajes recuperables y todos los contenedores. Un error al consultar existencias impide dar por seguro el retiro.

### Cuándo haría falta una decisión por jugador

El `select_starter` del contrato anterior responde a datos que pueden cambiar para cada pedido. Si un premio depende de una condición de cuenta, se podría probar esa función aparte con una vista mínima de datos autorizados y una lista acotada de suplementos ya validados. Rust aplicaría la elección dentro de sus reglas de sesión, estado y persistencia. Un premio único por cuenta entre mundos requiere además una garantía persistente contra entregas concurrentes.

Para los demás sistemas se mantiene la división del [diseño del servidor](2026-12-15-servidor-rust-design.md#datos-y-reglas-en-caliente). Una fórmula devuelve un valor acotado, un permiso puede restringir, un aviso ocurre tras confirmar y un pedido expresa una intención que Rust valida. Cada sistema define su entrada, salida y política de fallos cuando se incorpora. Exponer una operación sobre el inventario vivo, editar piezas como administrador o decidir una fórmula por golpe requieren diseños y pruebas propios.

## Eventos y premios en MUna

**Propuesta para la etapa de sistemas y eventos.** El administrador define la variante del evento en MUna y sus datos en la configuración del mundo. Rust ejecuta cada partida y protege el estado compartido. Esta sección describe un contrato futuro. El primer contrato sigue limitado a `on_starter`. Los ejemplos de `on_win` muestran la API recomendada para una versión posterior.

### Premiar al ganador

Un mundo asocia un módulo de premios a un evento concreto. Rust determina quién ganó a partir del resultado confirmado. El módulo recibe al ganador de esa partida, así que el autor puede escribir la entrega directamente.

```lua
MUna.on_win(function(winner, rewards)
    winner:give_random(rewards.ancient)
end)
```

Para un arma +7 con tres opciones Excellent aleatorias, el autor agrega una tabla de ajustes al mismo pedido.

```lua
MUna.on_win(function(winner, rewards)
    winner:give_random(rewards.weapons, {
        level = 7,
        excellent_count = 3,
    })
end)
```

Son variantes independientes. Los grupos y valores son ilustrativos. Para una pieza fija, la función puede recibir el catálogo como tercer argumento y pedirla por nombre.

```lua
MUna.on_win(function(winner, _, items)
    winner:give(items.kris)
end)
```

**Criterio de API.** Recomendamos `give` para una definición y `give_random` para un grupo. Ambos aceptan una tabla opcional con los ajustes de esa entrega. Evaluamos también `winner:give(rewards.weapons:random())`. El resultado intermedio sugiere que el autor ya puede inspeccionar el arma, aunque Rust aún debe resolver el sorteo. Con un verbo por acción se evita esa ambigüedad y el encadenamiento de métodos. La tabla se copia al pedir el premio y el grupo queda intacto.

| Expresión | Significado propuesto |
|---|---|
| `winner` | Vista limitada al destinatario confirmado. El script no puede sustituirlo por otro personaje ni escribir en el inventario. |
| `rewards.weapons` | Grupo con nombre, entradas y pesos del mundo, validado contra el catálogo y perfil de su generación. El editor completa los grupos disponibles para ese evento. |
| `winner:give(item, settings)` | Solicita una pieza de la definición elegida. La tabla de ajustes es opcional en los dos métodos. |
| `winner:give_random(group, settings)` | Solicita una pieza del grupo. El pedido queda pendiente de resolución en Rust. La regla no recibe una pieza creada ni acceso al generador de azar. |
| `level = 7` | Nivel final +7. Omitir el campo conserva el nivel configurado para la entrada. |
| `excellent_count = 3` | Solicita exactamente tres opciones Excellent distintas y compatibles para esa pieza. El número expresa cantidad. Rust traduce la selección al formato del perfil. |

Para elegir **un Ancient u otro premio** se configura un grupo mixto con pesos explícitos y se pide `winner:give_random(rewards.festival)`. En Luau, `or` se quedaría con el primer valor verdadero. Los pesos y los grupos dependen del mundo. Si una combinación de propiedades es imposible para alguna entrada de peso positivo, la propuesta es rechazar esa regla e identificar la entrada. Descartar piezas en silencio cambiaría las probabilidades. Se valida al preparar lo que se conozca de antemano y al recibir cada pedido lo que dependa del resultado.

**Límite de 1.02i.** Los ejemplos no presuponen que una pieza Ancient admita opciones Excellent. La [evidencia del perfil](evidencia/muna.md#qué-sabemos-de-ancient-y-excellent) distingue representación, generación y uso en el juego. Habilitar un grupo Ancient requiere soporte de catálogo, reglas de set, persistencia y cliente. La configuración de ejemplo actual carece de ese grupo. La cantidad exacta es una propuesta para premios personalizados. Para reproducir un sorteo original hay que comprobar su algoritmo por separado.

### Botín del suelo y premio directo

En el [recorrido de WoW con Eluna](evidencia/muna.md#de-dónde-sale-un-ítem-épico-con-atributos-aleatorios), una plantilla épica puede tener atributos fijos o una variante aleatoria. Para MU tomamos la separación entre **qué pieza sale**, **qué propiedades recibe** y **cuándo cambia de dueño**.

| Momento | Qué queda decidido | Qué puede pedir el módulo |
|---|---|---|
| Al generar botín | La regla de caída determina si aparece algo. Si aparece, Rust elige la pieza y fija sus propiedades antes de mostrarla. | Proponer una tabla de botín para el hecho confirmado |
| Al recoger | Se comprueban identidad, derecho de recogida y espacio. La pieza conserva los valores que ya tenía. | Reaccionar a la recogida confirmada. Este aviso no otorga de nuevo la pieza |
| Al ganar una partida | El resultado identifica al destinatario. La solicitud de premio usa el mismo cálculo de propiedades sin crear un objeto en el suelo. | Seleccionar un grupo y, opcionalmente, ajustar esa entrega |

El catálogo describe las propiedades que admite cada definición. El ejemplar conserva las que efectivamente obtuvo. Una consulta sobre la pieza debe devolver sus valores resueltos aunque cambien los pesos de la tabla para las próximas partidas.

### Cómo expresar rareza

El administrador puede querer que un arma salga pocas veces, que una combinación sea rara en esa arma o ambas cosas. Se propone resolver los sorteos en este orden.

1. **Caída.** Para botín opcional se decide si aparece algo. Un premio garantizado omite este paso.
2. **Pieza.** Se elige una entrada por su peso dentro del grupo. La probabilidad del arma se mantiene aunque se agreguen más combinaciones de opciones para ella.
3. **Propiedades.** Se sortea entre las combinaciones válidas de esa entrada según sus propios pesos. `excellent_count` fija la cantidad final de opciones distintas. Para una entrada con opciones fijas, la propuesta es rechazar un ajuste que intente volver a sortearlas. Una combinación imposible produce un diagnóstico y nunca se reemplaza silenciosamente por otra.

**Ejemplo de probabilidades.** Si hay un 20 % de caída y dos piezas con pesos 1 y 9, la primera sale en el 2 % de las derrotas. Si dentro de esa pieza la combinación deseada tiene un 5 % de probabilidad, aparece en el 0,1 % de las derrotas. Como premio garantizado del mismo grupo, esa combinación sale en el 0,5 % de las victorias. Son números de prueba, sin otros modificadores.

### Quién controla la partida

Un **evento de juego** comprende inscripción, inicio, objetivos y cierre. Un **aviso** informa de un hecho, como la muerte de un monstruo. Un **temporizador** hace que el servidor revise un vencimiento. La muerte de un monstruo por sí sola no otorga la victoria. El [ejemplo de TrinityCore con Eluna](evidencia/muna.md#objetos-y-eventos-en-trinitycore-con-eluna) permite distinguir los tres casos.

| Responsabilidad | Dónde se define | Qué comprueba el servidor |
|---|---|---|
| Horario, duración, niveles, grupos y premios | Datos de la generación y del mundo | Tipos, referencias, compatibilidad y límites antes de activar |
| Admisión, variantes de objetivos, condiciones de transición y selección del premio | Reglas de MUna que consultan vistas acotadas y devuelven decisiones o pedidos | Permisos, participantes, fase y resultado vigente. Las reglas pueden restringir la entrada dentro de los límites del mundo |
| Reloj, inscripción efectiva, participantes, puntuación, transiciones y cierre | Rust | Orden de los hechos, vencimientos, identidad de la partida y transición válida una sola vez |
| Sorteo, espacio, propiedad, historial y confirmación de la entrega | Rust y PostgreSQL | Destinatario, opciones válidas y aplicación única de cada premio |

Por ejemplo, la invasión normal y la de un festival pueden compartir objetivos y fases. La variante cambia la tabla de premios o una función de decisión. Se reutilizan datos y funciones con entradas explícitas. El reloj y el registro de participantes siguen siendo los de la misma implementación en Rust. Un evento nuevo que requiera una operación del mundo todavía inexistente necesita incorporar esa capacidad al servidor.

### Recarga y reintentos

Cada partida conserva la revisión de reglas y datos con la que empezó. Una recarga válida rige para las partidas siguientes. Los temporizadores pertenecen a la partida y llevan su identidad y fase. Rust descarta un vencimiento tardío de una fase cerrada. Las decisiones se piden en momentos concretos del juego, sin ejecutar Luau por cada paso del reloj. Los datos que viajan a la evaluación son propios e inmutables. Al volver, Rust vuelve a verificar la fase antes de aceptar la respuesta.

`on_win` propone el premio después de confirmar el resultado. Tanto `winner:give` como `winner:give_random` acumulan una solicitud en memoria. Si la función falla o excede el presupuesto, se descartan sus solicitudes y se informa el fallo sin anular la victoria. Para el primer caso se propone un solo pedido de premio por ganador. Si la regla presenta un segundo pedido se descartan los dos. Hace falta identificar de forma estable la partida, el personaje ganador y el premio, independientemente de la conexión o del intento.

Antes de acreditar una pieza, Rust debe dejar registrado un único resultado de sorteo para esa identidad, con la definición y todas las propiedades elegidas. Un reintento o una respuesta perdida recuperan ese resultado. La entrega y su historial se confirman juntos. Si falta espacio o falla la persistencia, la entrega sigue sin confirmar y el servidor no anuncia éxito ni sortea otra pieza. La recuperación de partidas tras reiniciar, la gestión de premios pendientes y los empates requieren decisiones específicas al diseñar el primer evento.

El [plan de objetos y eventos](planes/2026-12-18-muna.md#objetos-y-eventos-después-de-los-kits) separa estos contratos de los kits iniciales.

## Probabilidades de las cajas por servidor

**Decisión.** Cada mundo puede configurar dos modelos de apertura. El modelo B, `grouped`, es el predeterminado para las cajas. En el modelo A, `absolute`, los porcentajes se refieren a todas las aperturas. Cada caja produce un único resultado. La probabilidad de que un monstruo deje caer la caja se configura por separado.

Los ejemplos son ajustes futuros del archivo que selecciona `world.content_settings`. Dos mundos pueden compartir generación y usar archivos distintos. Se resuelve primero `mode` de la caja, después `boxes.default_mode` del mundo y, si faltan ambos, `grouped`. Omitir `[boxes]` conserva el comportamiento previo. Elegir un modo predeterminado no activa cajas nuevas ni cambia otros sorteos.

La [Box of Kundun +1](items.md#catálogo-de-102i-y-despliegue-en-varios-mundos) se identifica por `box_of_kundun_1`. Los valores de ejemplo ilustran el cálculo. La [referencia de OpenMU y TrinityCore](evidencia/muna.md#tablas-de-cajas-y-contenedores) distingue los datos observados de nuestra propuesta.

### Modelo B · Porcentajes dentro del grupo

En el primer mundo se omiten los dos selectores de modo. `item_chance_percent` decide si sale una pieza. Dentro del grupo, `chance_percent` reparte esa probabilidad entre las piezas.

```toml
[boxes.box_of_kundun_1]
item_chance_percent = 20
fallback_zen = 50_000
items = [
    { item = "kris",        chance_percent = 70 },
    { item = "short_sword", chance_percent = 25 },
    { item = "dark_raven",  chance_percent = 5 },
]
```

La probabilidad final de Dark Raven es `20 × 5 / 100 = 1 %`. Al subir solo la tasa del grupo al 40 %, pasa al 2 % y el Zen baja al 60 %. Dentro del grupo también se pueden usar pesos positivos en todas las entradas. Los pesos 14, 5 y 1 dan el mismo reparto que 70 %, 25 % y 5 %. El peso de una pieza se divide por la suma de los pesos.

### Modelo A · Porcentajes por apertura

El segundo mundo elige `absolute`. Cada `chance_percent` indica la probabilidad final de obtener esa pieza al abrir la caja. Una sola tirada decide entre resultados excluyentes. La parte restante corresponde al Zen.

```toml
[boxes]
default_mode = "absolute"

[boxes.box_of_kundun_1]
fallback_zen = 50_000
items = [
    { item = "kris",        chance_percent = 10 },
    { item = "short_sword", chance_percent = 5 },
    { item = "dark_raven",  chance_percent = 1 },
]
```

Para que una caja concreta de este segundo mundo use B, se escribe `mode = "grouped"` en su tabla y se define el reparto completo de B. Cambiar el modo obliga a validar de nuevo todas las tablas afectadas. No hay conversión automática entre porcentajes absolutos e internos.

| Resultado | Mundo B dentro del grupo | Mundo B por caja | Mundo A por caja |
|---|---:|---:|---:|
| Kris | 70 % | 14 % | 10 % |
| Short Sword | 25 % | 5 % | 5 % |
| Dark Raven | 5 % | 1 % | 1 % |
| 50.000 Zen | Fuera del grupo | 80 % | 84 % |

### Validación y vista previa

- Rust comprueba el modo, las claves de la generación, la compatibilidad de los premios y que cada tabla tenga entradas sin claves repetidas. Los porcentajes son valores finitos de 0 a 100. Se conserva la precisión decimal al calcular. El redondeo de pantalla nunca modifica el sorteo.
- En B se exige `item_chance_percent`. Los porcentajes internos deben sumar 100 o bien todas las entradas deben usar `weight`. En A se rechazan tanto `weight` como `item_chance_percent` y la suma puede alcanzar 100. Nunca se mezclan pesos y porcentajes en la misma lista.
- Si queda probabilidad de Zen se exige un `fallback_zen` positivo válido para el mundo. Con un 100 % de piezas nunca se elige Zen. Una configuración inválida identifica mundo, caja, archivo, campo y causa. La recarga conserva la revisión activa.
- La consola muestra el mundo, la caja, el origen del modo y las probabilidades **finales por apertura**, incluido el Zen. En B muestra además la tasa del grupo y el reparto interno. Con una regla condicional, la vista distingue la base de cada escenario evaluado e indica sus condiciones. Una vista previa nunca consume una caja ni sortea un premio.

### Cómo conviven TOML y MUna

**Recomendación.** La tabla TOML funciona por sí sola. Para dar más libertad al administrador, proponemos un módulo opcional por caja. En `MUna.on_box_open`, `box` describe el ejemplar del jugador, `items` expone el catálogo y `context` contiene solo datos autorizados por el evento. `loot` permite preparar el reparto de esa apertura. El script puede conservar la base, ajustar un valor o elegir otra tabla completa de esa caja.

En el mundo B, agregá `module = "kundun_event"` dentro de `[boxes.box_of_kundun_1]` y definí una variante independiente.

```toml
[boxes.box_of_kundun_1.tables.festival]
item_chance_percent = 40
fallback_zen = 50_000
items = [
    { item = "kris",        chance_percent = 50 },
    { item = "short_sword", chance_percent = 30 },
    { item = "dark_raven",  chance_percent = 20 },
]
```

En `scripts/kundun_event.luau`, el módulo elige la tabla del festival y aplica después el beneficio VIP. Las condiciones y cifras son ejemplos editables.

```lua
MUna.on_box_open(function(box, loot, items, context)
    if context.events.festival.active then
        loot:use_table(loot.tables.festival)
    end
    if context.is_vip then
        loot:multiply_item_chance(1.5)
    end
end)
```

| Escenario | Tabla | Probabilidad de pieza | Dark Raven por caja | Zen por caja |
|---|---|---:|---:|---:|
| Normal | Base | 20 % | 1 % | 80 % |
| VIP | Base | 30 % | 1,5 % | 70 % |
| Festival | Festival | 40 % | 8 % | 60 % |
| Festival y VIP | Festival | 60 % | 12 % | 40 % |

La variante comparte el modo de la caja. `use_table` puede seleccionar una variante antes de los ajustes. Una segunda selección o una selección posterior a un ajuste da error. Las entradas de la base y de la variante se mantienen separadas. Para modificar solo una pieza se propone `loot:set_chance_percent(items.kris, value)` en listas porcentuales y `loot:set_weight(items.kris, value)` en listas por peso. El primer método conserva el significado de `chance_percent` según el modo. En B hay que compensar los cambios porcentuales para terminar con 100 % interno. `multiply_item_chance` modifica únicamente la tasa del grupo en B.

Rust valida el resultado completo antes de sortear. Un módulo ausente cuando fue solicitado, una referencia incompatible o un valor final inválido son errores. Si la regla falla durante la apertura, se descartan los ajustes y se conserva la caja. Quitar el módulo de la configuración devuelve a la tabla base las aperturas siguientes. Los ajustes nunca modifican otra apertura, otro mundo ni una tabla compartida.

La apertura fija la revisión y la identidad persistente de la caja. El consumo y el registro del único resultado deben confirmarse juntos. Tras un reintento se recupera el resultado confirmado aunque haya terminado el festival. La regla no crea piezas, entrega Zen ni realiza sorteos adicionales. El [plan de cajas](planes/2026-12-18-muna.md#cajas-por-servidor) deja esta integración fuera del primer contrato de kits.

## Listeners por ámbito

Se eligió preparar todos los contratos por etapas. El administrador registra una función para un evento. Rust le presta los objetos correspondientes mientras dura la llamada. La biblioteca devuelve una propuesta o una denegación. El servidor comprueba si todavía se cumplen las condiciones y conserva la única vía para confirmar un cambio.

| Etapa | Listener | Ámbito |
|---|---|---|
| M1 y M2 | `on_starter` | Clase, catálogo y kit durante la preparación de una revisión. |
| M2 | `on_command` | Jugador y pedido por nombre o alias. Una función por comando. |
| M2 | `on_reset` | Jugador y cambios propuestos. Una sola política por mundo para el comando y el NPC. |
| Etapa 3 de `mu-server` | `on_vault_withdrawal_fee` | Vista de solo lectura de un retiro de ítem o Zen y [cotización de la comisión](comision-de-baul.md) en Zen. Una regla por mundo. |
| Etapa 4 de `mu-server` | `on_stat_points` | Clase, nivel alcanzado y puntos del TOML. Devuelve los [puntos por nivel](#puntos-por-nivel) al preparar el arranque y en cada recarga admitida. |
| Siguiente | `on_chat`, `on_post_price` | Presentación por canal y cálculo del precio en módulos separados. |
| Posterior | `on_win`, `on_box_open` | Ganador confirmado o apertura concreta, con los grupos del mundo. |
| Al definir cada sistema | `on_login`, `on_logout`, `on_level_up`, `on_death`, `on_kill`, `on_item_use` | Acordar el momento, los datos prestados, si admite rechazo y cómo se prueba antes de exponerlo al editor. |

**Estado de M2.** La [prueba local de la biblioteca](evidencia/muna.md#bindings-y-listeners-de-m2) usa tres perfiles separados. `declarations` genera las firmas de kits, `command_declarations` las de comandos y `reset_declarations` las de reset. Cada llamada usa una VM nueva. El anfitrión controla qué perfil corresponde al archivo. Las tareas del [plan por etapas](planes/2026-12-18-muna.md#m2--bindings-y-listeners-por-etapas) distinguen el motor de la conexión con el juego.

Las filas que indican etapas futuras describen propuestas de integración. Se pueden organizar los archivos por tema, por ejemplo `player/reset.luau` y `commands/nivel.luau`. Es una convención ilustrativa. El adaptador debe validar los módulos seleccionados y sus rutas. Un nombre de archivo nunca habilita un permiso.

### Un reset con una sola regla

Un módulo de comandos puede registrar `reset` y sus [alias](#alias-por-comando). En la integración prevista, Rust invoca el mismo listener que al hablar con el NPC. La [receta principal](resets.md#regla-principal-en-lua-para-volver-a-repartir) usa los números de este ejemplo.

```luau
--!strict
local function on_reset(player: Player, reset: Reset): ()
    if player.level < 400 then
        return reset:deny("Necesitás nivel 400.")
    end
    if player.resets >= 100 then
        return reset:deny("Alcanzaste el máximo de resets.")
    end

    local points = 300 * (player.resets + 1)
    reset:set_cost(5_000_000)
    reset:set_level(1)
    reset:restore_base_stats()
    reset:set_points(points)
end

MUna.on_reset(on_reset)
```

Para conservar los atributos y acumular puntos se puede registrar esta alternativa en su lugar.

```luau
MUna.on_reset(function(player, reset)
    if player.level < 400 then
        return reset:deny("Necesitás nivel 400.")
    end
    reset:set_level(1)
    reset:add_points(300 + player.resets * 10)
end)
```

En ambas reglas `player` expone propiedades de lectura. El adaptador compone el personaje con su presencia actual en el mundo. Se lee `player.class == classes.dark_lord`, `player.vip` o `player.stats.strength`. Los objetos prestados y los métodos extraídos vencen al terminar. Las altas de personajes siguen sin recibir `player`.

| Pedido | Efecto que debe validar Rust |
|---|---|
| `reset:set_level(n)` | Nivel posterior positivo. Una propuesta aceptable lo indica una vez. |
| `reset:restore_base_stats()` | Restaura las bases de la clase. Omitirlo conserva los atributos. |
| `reset:set_points(n)` o `reset:add_points(n)` | Reemplaza el saldo libre o lo incrementa. Omitir ambos lo conserva. Se admite una sola instrucción de puntos. |
| `reset:set_cost(zen)` | Importe a comprobar y cobrar al confirmar. Omitirlo indica un ejemplo gratuito. |
| `reset:move_to_town()` | Solicita volver al pueblo. El jugador sigue en su celda si se omite. M2 mantiene la sesión en ambos casos. |
| `return reset:deny(motivo)` | Descarta la propuesta y pide un aviso privado. |

Los métodos preparan valores enteros. Una excepción, un resultado ajeno al contrato, un método repetido o un límite vencido invalidan la propuesta. El adaptador debe verificar saldo, perfil, equipo, topes, permisos y versión antes de confirmar una operación. La [regla anterior por tablas](resets.md#diseño-anterior-por-tablas) queda como referencia para comparar resultados. M2 usa un solo listener. Los requisitos de ítems y el reparto exacto por atributo necesitan su contrato específico antes de habilitar esas variantes.

## Funciones y comandos de jugador

La misma función puede escribirse dentro del registro o declararse antes con `local function`. La primera forma resulta cómoda para una regla breve. La segunda permite ponerle nombre, probarla por separado o usarla en varios registros compatibles. En ambos casos MUna recibe una función. Pasar `handle_reset` registra la función. Escribir `handle_reset()` la ejecutaría durante la carga.

### Un mismo registro con dos estilos

El [ejemplo de bienvenida](#cómo-se-configura) de M1 también puede escribirse así.

```luau
local function welcome(kit, items, classes)
    if kit.class == classes.dark_lord then
        kit:add(items.ring_of_warrior_40)
        kit:add(items.ring_of_warrior_80)
    end
end

MUna.on_starter(welcome)
```

Se elige una de las dos formas. Registrar ambas en el mismo módulo sigue siendo un error. En las futuras reglas de chat se podrá reutilizar una función en distintos canales. Cada canal conserva su propio estilo según [la paleta de la generación](#paleta-y-objetos).

```luau
local function group_style(message)
    if message.sender.gm_active then
        message:show_gm_badge()
    end
end

MUna.on_chat(Chat.Channel.Guild, group_style)
MUna.on_chat(Chat.Channel.Alliance, group_style)
```

El ejemplo conserva el color nativo de cada canal. Se usaría en lugar de los dos registros correspondientes del [ejemplo de chat](#una-regla-por-canal).

### Comandos de jugador

El registro `MUna.on_command(nombre, función)` permite asociar una regla a un comando del juego. El jugador escribe `/reset` y el módulo registra `"reset"` sin la barra. El servidor separa el nombre de los argumentos y comprueba la sesión y los permisos antes de invocar la regla. En este ejemplo el administrador pide que el jugador escriba el comando sin argumentos.

```luau
MUna.on_command("reset", function(player, command)
    if command.arguments ~= "" then
        return command:deny("Usá /reset sin argumentos.")
    end
    return command:allow()
end)
```

La versión con nombre tiene el mismo efecto. El editor puede usar las anotaciones de Luau para mostrar los miembros de los objetos dentro de una función declarada por separado.

```luau
local function handle_reset(player: Player, command: PlayerCommand)
    if command.arguments ~= "" then
        return command:deny("Usá /reset sin argumentos.")
    end
    return command:allow()
end

MUna.on_command("reset", handle_reset)
```

El administrador también puede definir un comando de consulta propio. En este ejemplo, `/nivel` responde al personaje que lo escribió.

```luau
MUna.on_command("nivel", function(player, command)
    return command:reply("Tu nivel es " .. player.level .. ".")
end)
```

| Miembro propuesto | Efecto |
|---|---|
| `player.level` | Lee el nivel actual del personaje de la sesión. La vista de jugador es de solo lectura y vence al salir de la función. |
| `command.arguments` | Texto posterior al nombre, sin espacios exteriores. Es la cadena vacía si faltan argumentos. |
| `return command:allow()` | Pide continuar con la operación asociada al comando por el servidor. Solo se admite si hay una operación habilitada para ese nombre. |
| `return command:deny(motivo)` | Rechaza la solicitud. Rust envía una sola vez al autor el mismo aviso superior de `Leaving in…` con el motivo. |
| `return command:reply(texto)` | Responde al autor y termina la consulta. No inicia una operación de juego. |

Los métodos construyen decisiones que Rust valida al terminar la función. Se exige un solo resultado de la llamada actual. Un error, una decisión ausente, fabricada, repetida o vencida y un exceso de tiempo cancelan el pedido sin ejecutar la acción. El servidor comprueba los límites y la codificación del mensaje. Una consulta personalizada como `nivel` solo puede responder o rechazar. El texto de respuesta nunca se interpreta como otro comando.

**El reset tiene una sola regla de juego.** Una vez autorizado el comando, el servidor usa el mismo [contrato de reset](resets.md#el-contrato) que el NPC. El [listener `on_reset`](#un-reset-con-una-sola-regla) establece las condiciones y propone los cambios. Rust verifica sesión, requisitos, versión y topes, y aplica el cobro y los cambios juntos. Un `allow()` por sí solo nunca cobra ni garantiza que el personaje cumpla los requisitos. Las condiciones que deben regir para ambos accesos pertenecen al contrato compartido.

**La redistribución se configura en Lua.** La [regla principal](resets.md#regla-principal-en-lua-para-volver-a-repartir) usa `reset:restore_base_stats()` y `reset:set_points(total)` para restaurar las bases de la clase y darle al jugador el nuevo saldo libre. La cantidad y la progresión se editan en el script. El jugador sigue en el mundo y elige en qué atributos invertirlos. El comando y el NPC usan esa misma decisión.

El destino es independiente de cómo se reparten los puntos. Otra regla de M2 puede conservar los atributos y sumar puntos con `reset:add_points(n)` o llevar al jugador al pueblo con `reset:move_to_town()`. El [ensayo del diseño anterior](evidencia/contrato-de-resets.md#reglas-combinables-y-continuidad-de-sesión) conserva las fórmulas por tramos.

La [comparación con OpenMU y la prueba de cuatro mundos](evidencia/resets-mundos-rapidos.md) detallan cómo validar en memoria, responder después de la confirmación y evitar que la espera frene el mundo.

### Alcance y recarga de los registros

- Cada mundo prepara su propio registro. Se comprueba el nombre completo del comando con el mismo criterio que usa el servidor para resolverlo. `/resetear` no activa `/reset`. Un nombre duplicado después de normalizarlo invalida la revisión e identifica ambas fuentes.
- El servidor declara qué operaciones admiten personalización. En M2 debe indicar expresamente los nombres reservados y desactivar cualquier operación nativa que el mundo no ofrezca. Los comandos de consola y de [administración](administradores.md) están reservados. Un registro no concede permisos. Un comando especializado como [`/post`](#nivel-y-costo-de-post) conserva una sola ruta de autorización y cobro. El registro genérico `on_command("post", …)` se rechaza para evitar una segunda ejecución.
- Cada función se registra durante la carga de su módulo. Un registro tardío falla. En una recarga se valida el conjunto completo antes de sustituir el anterior. Los pedidos en curso siguen con su revisión y los nuevos toman la siguiente. Quitar `nivel` elimina la consulta. Quitar la regla opcional de `reset` conserva el comportamiento base del servidor. Un fallo al cargar deja intacta la revisión activa.
- El editor debe declarar las mismas firmas y objetos para ambas formas de registro. Las referencias de una llamada vencen aunque otra use la misma función. El registro guarda la asociación entre módulo y evento. Cada evaluación empieza limpia para evitar que una función recuerde datos de otro jugador.
- Para compartir archivos se estudiará un `require` restringido a los módulos declarados de la generación, con detección de ciclos y una sola revisión por carga. M1 conserva su entorno sin `require`. La [entrega de comandos](planes/2026-12-18-muna.md#registro-de-funciones-y-comandos) se puede probar con funciones locales.

### Alias por comando

El dueño de un mundo quiere que `/rr` y `/renacer` hagan lo mismo que `/reset`. M2 admite una lista opcional de alias antes de la función. En el [ejemplo de `handle_reset`](#comandos-de-jugador) basta con reemplazar la última línea por esta.

```luau
MUna.on_command("reset", { aliases = { "rr", "renacer" } }, handle_reset)
```

También se puede escribir la función en el registro. Con esta versión de la consulta, `/nivel` y `/lvl` dan la misma respuesta.

```luau
MUna.on_command("nivel", { aliases = { "lvl" } }, function(player, command)
    return command:reply("Tu nivel es " .. player.level .. ".")
end)
```

**Configuración por mundo.** La biblioteca recibe `CommandConfig` desde Rust. El siguiente TOML ilustra la entrada prevista del adaptador. La forma corta `MUna.on_command("reset", handle_reset)` sigue siendo válida y deja la lista inicial vacía. Un mundo puede heredar los alias del módulo omitiendo `aliases`, reemplazar la lista completa en su TOML o vaciarla con `[]`. El nombre original sigue disponible mientras el comando esté habilitado. Al recargar `/move` se respeta `commands.move.aliases` del TOML en uso, incluso al cambiar la fuente. Editar esa lista en disco pide reinicio (`commands`). Estos nombres son ejemplos.

En `/move` no sirven como alias `gm`, `post`, `reset`, `vault` ni `wh`, sin distinguir mayúsculas. Antes de anunciarse, el mundo llama al filtro una vez por modalidad habilitada con un personaje de ensayo de nivel 1 y sin Zen: no mueve a nadie y una denegación es válida. Si el filtro no puede decidir, el mundo no abre.

```toml
[commands.reset]
aliases = ["rr"]

[commands.nivel]
aliases = []

[commands.post]
aliases = ["global"]
```

En ese mundo sirven `/reset` y `/rr`. Se retiran `/renacer` y `/lvl`. Si `/post` está habilitado, `/global Hola MU` pasa el texto `Hola MU` al mismo [canal de post](#nivel-y-costo-de-post), con los mismos requisitos, precio, límite de frecuencia y aviso de rechazo. El alias de un comando especializado se configura en TOML y conserva su ruta propia.

**Una sola ejecución por pedido.** Rust resuelve el nombre completo antes de verificar permisos y llamar a la función. M2 convierte a minúsculas las letras ASCII del nombre. El adaptador debe aplicar el mismo criterio a los nombres reservados. Conserva los argumentos según `command.arguments`. Así, `/rr ahora` recibe el mismo rechazo que `/reset ahora`. El servidor usa el nombre original para verificar permisos y límites, registrar la operación y controlar el cobro. Mientras haya un reset pendiente para el personaje, ni otro alias ni el NPC pueden iniciar un segundo reset. Un alias tampoco habilita un comando desactivado.

**Al cargar o recargar.** Cada alias es un nombre sin barra, espacios ni argumentos. Se asocia directamente al comando original. Se rechazan los nombres vacíos, los reservados, los destinos desconocidos y los alias de otros alias. Se validan todas las listas efectivas del mundo contra los nombres originales y entre sí. Una repetición o colisión después de normalizar, incluso dentro de una lista, señala las dos declaraciones y deja vigente la revisión anterior. Una recarga válida retira los alias eliminados para los pedidos nuevos.

La sesión reconoce `/vault` y `/wh` antes de consultar el registro de movimiento. Reservar `vault`, `wh`, `hide` y `unhide` con cualquier combinación de mayúsculas ASCII, además de proteger `gm`, `post` y `reset`. Validar tanto la lista declarada en el TOML leído como la lista efectiva al aplicar a la fuente los ajustes vigentes. Una colisión con el baúl identifica el alias, el origen y el comando reservado; impide arrancar o rechaza toda la recarga.

## Colores del chat por generación

El administrador elige un color por canal en Luau. La generación declara la paleta en TOML y cada mundo elige su módulo. El jugador escribe como siempre. El diseño queda fuera del primer contrato de kits.

### Paleta y objetos

En `generations/<generación>/content/chat.toml`, cada nombre de `chat.colors` da lugar a un objeto `ChatColor` de solo lectura en `Chat.Color`. Los identificadores de estilo pertenecen al perfil de protocolo. Este ejemplo corresponde a un **cliente personalizado de prueba** que admite estos estilos en los canales elegidos.

```toml
[chat.colors]
Default = "native"
White = "white"
Cyan = "cyan"
Blue = "blue"
Green = "green"
Violet = "violet"
Gold = "gold"
Orange = "orange"
```

En 1.02i original se propone comenzar por `Default`, que conserva el estilo nativo de **cada canal**. El [análisis del cliente](evidencia/muna.md#remitente-y-estilos-del-chat) encontró colores asociados a tipos de mensaje. Queda por verificar cuáles se pueden elegir sin cambiar de canal. Convertir una conversación en un aviso para colorearla puede cambiar su destino, su historial o sus filtros.

Rust valida nombres únicos y aptos para Luau, exige `Default` y comprueba los estilos contra el perfil. Un mundo puede restringir la paleta en `world.content_settings`, conservando `Default`. El editor y la regla ven los mismos colores y canales disponibles. La revisión rechaza nombres desconocidos e identifica la generación y el canal incompatibles.

### Una regla por canal

Dentro de un módulo de chat, `Chat.Channel` y `Chat.Color` están disponibles al registrar las funciones. `MUna.on_chat(canal, función)` asocia una regla de presentación a cada canal elegido. Para destacar los privados en cian alcanza con esta regla.

```luau
MUna.on_chat(Chat.Channel.Whisper, function(message)
    message:set_color(Chat.Color.Cyan)
end)
```

Para configurar todos los canales se puede usar este módulo en su lugar. Solo hay que cambiar el color de la línea correspondiente. El ejemplo muestra el servidor en el chat público y en los posts. La marca de GM es independiente del color de cada canal.

```luau
local function style(color, show_world)
    return function(message)
        message:set_color(color)
        if show_world then
            message:show_world()
        end
        if message.sender.gm_active then
            message:show_gm_badge()
        end
    end
end

MUna.on_chat(Chat.Channel.Public,   style(Chat.Color.White, true))
MUna.on_chat(Chat.Channel.Whisper,  style(Chat.Color.Cyan))
MUna.on_chat(Chat.Channel.Party,    style(Chat.Color.Blue))
MUna.on_chat(Chat.Channel.Guild,    style(Chat.Color.Green))
MUna.on_chat(Chat.Channel.Alliance, style(Chat.Color.Violet))
MUna.on_chat(Chat.Channel.Post,     style(Chat.Color.Gold, true))
MUna.on_chat(Chat.Channel.Trade,    style(Chat.Color.Orange))
```

El ejemplo asigna colores ilustrativos. Cada canal admite una regla por revisión. Dos registros para el mismo canal fallan durante la preparación. Omitir una regla o la llamada a `set_color` conserva el estilo nativo. Los colores se eligen desde Lua, sin un comando de jugador.

- **Datos prestados.** La función recibe una vista del mensaje sin texto, destinatario ni lista de miembros. `message:set_color` acepta un objeto de la paleta actual compatible con el canal. Rechaza cadenas, números, tablas inventadas y referencias vencidas. La función termina sin devolver valores.
- **Identidad.** Rust toma el nombre y el mundo de la sesión. En el contexto compatible de movimiento, `gm_active` refleja el permiso vigente `player.move`. La marca del cliente se determina por el nivel del personaje según [Administradores y GM](administradores.md). Escribir `[GM]` en el cuerpo no concede la marca oficial ni permisos.
- **Formato.** Un perfil con encabezado independiente podría mostrar `[GM] Aster(Servidor 1): Hola`. Para el chat clásico se conserva el nombre de diez bytes y se propone decorar el cuerpo, por ejemplo `Aster: [GM] (Servidor 1) Hola`. Si el prefijo excede el límite del perfil, se conserva el texto válido original. La presentación exacta se debe verificar en el cliente.
- **Alcance.** Rust decide canal, destinatarios, silencios y frecuencia. Según [subservidores](subservidores.md#qué-cruza-de-uno-a-otro), privados, gremio y alianza pueden cruzar mundos. Público, grupo y comercio conservan el alcance local. La regla de presentación del origen se aplica una sola vez. Si el perfil receptor carece del estilo seleccionado, conserva el estilo nativo del canal. Un privado sigue llegando solo a quienes corresponde.
- **Errores.** La regla solo solicita cambios visuales. Una decisión tardía o inválida se descarta y se registra el motivo sin texto privado. Se conserva el estilo nativo para un mensaje ya autorizado. Una denegación sigue vigente.
- **Recarga.** Cada mensaje conserva la revisión que tomó al ingresar. Las referencias del mensaje caducan al terminar la llamada. Antes de activar una paleta más corta se prueba cada regla con un GM activo y un jugador común. Una revisión inválida conserva la anterior.

La [secuencia de pruebas](planes/2026-12-18-muna.md#presentación-del-chat) separa las capacidades del cliente y las reglas de presentación.

### Nivel y costo de /post

Cada mundo define el nivel mínimo y el precio en `world.content_settings`. La primera opción es un importe fijo. Este ejemplo usa nivel 50 y 10 000 Zen para ilustrar la configuración. Los valores se eligen por servidor.

```toml
[chat.post]
minimum_level = 50

[chat.post.price]
mode = "fixed"
zen = 10000

[chat.post.notices]
level = "Necesitás nivel {minimum_level} para usar /post. Tenés nivel {level}."
balance = "Necesitás {price_zen} Zen para usar /post. Tenés {balance_zen} Zen."
unavailable = "No se pudo publicar. Intentá de nuevo."
```

Para calcular el precio en Lua, el administrador reemplaza únicamente `[chat.post.price]` por esta sección. El nivel mínimo y los avisos siguen en el mismo archivo.

```toml
[chat.post.price]
mode = "formula"
module = "post_price"
max_zen = 50000
window_seconds = 60
```

En `scripts/post_price.luau` se registra una función que devuelve el precio total en Zen. Este ejemplo suma 2 000 por publicación previa dentro de la ventana y aplica un descuento desde el nivel 200. El administrador puede cambiar la fórmula completa.

```luau
MUna.on_post_price(function(post)
    local price = 10000 + 2000 * post.recent_posts
    if post.sender.level >= 200 then
        price -= 5000
    end
    if price > post.max_zen then
        return post.max_zen
    end
    return price
end)
```

`post.recent_posts` cuenta solo publicaciones aceptadas del personaje en ese mundo durante los segundos anteriores a la solicitud. En el ejemplo, un personaje de nivel 80 paga 10 000, luego 12 000 y después 14 000 si los tres envíos caen dentro del minuto. Uno de nivel 200 empieza en 5 000. La ventana es un dato disponible para la fórmula. Un servidor puede cobrar solo según el nivel o usar otra relación entre los datos. El precio fijo se resuelve sin ejecutar Lua.

**Responsabilidades del servidor**

1. Comprobar canal habilitado, sesión, permisos, silencios, frecuencia, texto válido y nivel mínimo antes de calcular el precio. El nivel requerido se valida contra la generación. Si falta nivel se avisa solo al remitente.
2. Fijar la revisión de la solicitud. La fórmula recibe datos de solo lectura y devuelve un único entero entre cero y el máximo configurado, dentro del rango de Zen de la generación. Cero permite un servicio gratuito explícito. Un importe negativo, fraccionario, infinito, fuera del límite o de otro tipo, un error o un vencimiento impiden el envío y el cobro. Se rechazan configuraciones que mezclen ambos modos.
3. Rust verifica el saldo vigente y coordina el descuento con la aceptación de una única publicación. Si falta Zen, el autor recibe el importe requerido y el disponible. El rechazo no altera el saldo ni el contador. Una fórmula nunca debita, cambia el nivel o difunde texto.
4. `MUna.on_chat(Chat.Channel.Post, …)` solo decide cómo se presenta el mensaje aceptado. El costo se calcula una vez por solicitud aceptada, independientemente de la cantidad de lectores. La presentación no puede autorizar un envío rechazado ni repetir el cobro.
5. Un rechazo envía un único **aviso azul en la parte superior del juego, justo donde aparece `Leaving in…`**, solo a quien intentó publicar. Se usa el mismo [`Notice` de tipo 1](evidencia/muna.md#remitente-y-estilos-del-chat) que en [la cuenta regresiva de salida](../../apps/mu-world/src/session/exit.rs), con el motivo del rechazo y sin cuenta regresiva. Para un personaje de nivel 35 en el ejemplo dirá «Necesitás nivel 50 para usar /post. Tenés nivel 35». El aviso no entra al canal Post ni dispara de nuevo la fórmula. Validar plantillas, codificación y longitud al preparar la revisión.
6. Validar el archivo y la fórmula en una revisión candidata antes de publicarlos. La siguiente solicitud toma la nueva revisión. Ante un error de preparación sigue activa la anterior. El plan deja pendiente definir el alcance de difusión de `/post` y la persistencia de la ventana durante un reinicio.

**Alternativa de API en estudio.** Un registro especializado `MUna.on_post(function(player, post) … end)` podría reunir las condiciones y responder con `post:deny(motivo)` o `post:allow()`. También se sugirieron `post:set_price` y `post:set_color`. Antes de incorporar esos métodos hay que decidir qué regla es dueña de cada valor. Los ejemplos de este diseño mantienen una sola fórmula de precio en `on_post_price` y una presentación en `on_chat`. En cualquier modelo, Rust conserva el cobro y la entrega única. Los futuros registros `on_trade` y `on_warp` se evaluarán cuando haya un caso concreto.

## Qué falta validar y decidir

- **Comprobado en forma aislada.** El [anexo](evidencia/muna.md) distingue el alcance del prototipo de las pruebas de los kits TOML. El ensayo usó referencias a tipos de Rust, comparó clases, consultó la fórmula de la Kris y verificó el vencimiento de referencias y la conservación del resultado anterior ante errores.
- **Criterio de aceptación de la integración.** Igualdad del equipo, posiciones, opciones, historial y respuesta de creación frente al TOML equivalente. Probar dos mundos, una revisión inválida para una sola clase, una preparación que excede límites, una recarga durante un alta y la recuperación tras perder una confirmación. Verificar que un mundo sin módulos de kits mantenga el comportamiento existente.
- **Decisiones de M1.** El contrato inicial de kits se aprobó con Rust, `mlua 0.12.3` y Luau. La apertura del repositorio al público fue posterior a la creación de M1. Quedan por revisar el adaptador de kits y la recarga limitada a sus módulos. Medir en Linux y Windows el tiempo de preparación, consumo de memoria y efecto sobre las altas para elegir los límites. Una recarga coordinada del catálogo completo y las reglas de creación por jugador quedan abiertas para requisitos concretos.

Los nombres de la API de eventos, los límites de los pedidos y la política de premios pendientes son propuestas para el primer caso de juego.

El [plan por repositorio](planes/2026-12-18-muna.md) separa la prueba del motor, el constructor común, el adaptador con activación de módulos por mundo y la recarga.
