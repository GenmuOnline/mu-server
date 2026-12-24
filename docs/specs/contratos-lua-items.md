# Personalización de ítems por servidor · Propuesta v1

**Propuesta, sin cambios en el servidor.** El objetivo es que el dueño pueda agregar, personalizar, probar y retirar ítems sin recompilar cada vez. Hoy funcionan el [catálogo TOML](../../generations/season-1/content/items.toml) y los [kits por clase y mundo](items.md#equipo-al-crear-un-personaje). Las estructuras, funciones y órdenes que siguen son ejemplos para discutir. Los archivos actuales rechazan las claves nuevas.

**Qué cambió el 24 de diciembre de 2026.** Los ítems pasan a publicarse por revisión en PostgreSQL y a editarse desde el panel, según [Ítems](items.md#la-revisión-publicada) y su [plan](planes/2026-12-24-catalogo-de-datos.md). El editor cumple lo que acá harían `items check` e `items apply`, y `is_retired` lo que haría `issuance = "retired"`. Las plantillas, la herencia y las propiedades por mundo siguen siendo una propuesta.

Podés ir directamente a [cómo agregar un ítem](#un-ítem-nuevo-que-hereda-propiedades), [definir una propiedad](#qué-significa-agregar-una-propiedad), [retirar contenido](#publicar-retirar-y-volver-atrás) o [editar un ejemplar](#dar-editar-o-quitar-un-ejemplar-durante-el-juego).

## Qué cambiaría en cada caso

| Quiero… | Qué editaría | Qué conservaría el jugador |
|---|---|---|
| Entregar una Kris +3 con suerte en un evento | Una plantilla de entrega que referencia `kris` | Una Kris normal con esos valores, incluso después del evento |
| Darle una regla a **todas** las Kris de ese mundo | Una propiedad del mundo para `kris` | La misma identidad. La regla cambia también para los ejemplares existentes |
| Crear una espada distinta con propiedades propias | Una definición con clave propia que hereda de otra y declara su representación | La identidad de la espada nueva incluso si después se retira de las entregas |
| Distinguir solo el ejemplar que ganó alguien | Un rasgo guardado en ese ejemplar, por ejemplo su vínculo con la cuenta | El rasgo al reconectar, mover o cambiar de mundo |
| Sacarla de circulación | Retirar la plantilla o deshabilitar nuevas entregas de la definición | Lo que ya tenía, con sus opciones y ubicación |

Empezaría por un editor de texto con ejemplos mínimos y diagnósticos con archivo y línea. Propongo que una consola con autocompletado permita inspeccionar y probar los mismos cambios. El [diseño aprobado](items.md) guarda los datos en la base y los exporta a TOML. Para quien prefiera escribir Lua propongo un módulo opcional que **genere esos mismos datos al cargar**. Ambos caminos usan el mismo validador. Una clave tiene una sola fuente. Así se evita ejecutar Lua por golpe o cada vez que se abre un inventario.

### Una variante con los campos conocidos del cliente

El administrador podría escribir este archivo en el mundo del evento. `template` define cómo nace el ejemplar. Una plantilla por sí sola no genera entregas. Puede usarse por nombre en un kit, una tienda o una tabla de premios.

```toml
[[template]]
key = "welcome_kris"
item = "kris"
level = 3
options = { luck = 1 }
```

La representación usa los campos conocidos de la Kris. La durabilidad se calcula con el perfil de la generación. Retirar la plantilla deja intactas las Kris entregadas. Otra Kris con los mismos valores es indistinguible. Si mañana hay que prohibir el comercio **solo** de las de bienvenida, hará falta haber guardado ese rasgo desde el alta. El historial permite auditar una entrega, pero no reemplaza ese dato.

### Muchas variantes sin repetir bloques

Un módulo en Lua podría definir tres premios de una vez. Cada clave resultante debe ser única entre todas las fuentes. El módulo se evalúa una vez al preparar la versión de contenido, con límites de tiempo, memoria y cantidad de definiciones. Recibe únicamente datos declarados y devuelve tablas simples.

```lua
local templates = {}
for _, level in ipairs({ 3, 5, 7 }) do
    templates[#templates + 1] = {
        key = "event_kris_" .. level,
        item = "kris",
        level = level,
        options = { luck = 1 },
    }
end
return { api = 1, templates = templates }
```

El resultado se normaliza, ordena y valida antes de publicarlo. Si un premio tiene un nivel inválido se rechaza la versión completa. El operador ve cuál de las tres claves falló. El código del módulo nunca se guarda dentro del ejemplar.

### Un ítem nuevo que hereda propiedades

Para evitar copiar toda la definición propondría una base y cambios explícitos. En este ejemplo **ficticio** el perfil necesita una entrada propia para `frost_kris`. El 1.02i actual carece de esa entrada en nuestro catálogo. La vista previa debe explicar qué falta y bloquear la publicación.

```toml
[[definition]]
key = "frost_kris"
extends = "kris"
client_ref = "frost_kris"
weapon = { damage = [8, 13], attack_speed = 50 }
tags = ["winter"]

[[definition.effects]]
attribute = "attack_speed"
operation = "add"
value = 5
condition = "winter_active"
```

Una sola base por definición. Se resuelven las bases antes de las hijas y se rechazan ciclos o claves ausentes. Los campos omitidos heredan. Un bloque o lista presente reemplaza el bloque o lista entero. La clave y la representación se declaran siempre en el ítem nuevo para evitar colisiones. Un cambio en la base muestra también todas las hijas afectadas. El efecto requiere un atributo registrado y un sistema que lo consuma. La condición se evaluaría al equipar y al cambiar el evento. Al terminar, se recalcula desde la base para evitar que el bono se acumule. El ejemplo ilustra el contrato futuro de combate.

## Qué significa agregar una propiedad

```text
CatalogPatchV1
  api            1
  templates      List<GrantTemplateV1>
  definitions    List<DerivedDefinitionV1>
  policies       List<WorldPolicyV1>

GrantTemplateV1
  key            TemplateKey
  item           ItemKey
  level          Integer
  options        Record<OptionKey, Integer>

DerivedDefinitionV1
  key            ItemKey
  extends        ItemKey
  client_ref     ClientItemKey
  overrides      Campos de definición presentes, validados como en el catálogo
  tags           List<TagKey>
  effects        List<EffectV1>

EffectV1
  attribute      AttributeKey
  operation      OperationKey
  value          Integer
  condition      ConditionKey opcional

WorldPolicyV1
  item           ItemKey
  issuance       active | retired
  properties     Record<PropertyKey, TypedValue>
```

Las listas omitidas en la raíz del resultado del módulo equivalen a listas vacías. En TOML se usa un bloque en singular por entrada, por ejemplo `[[template]]` para un elemento de `templates`. En la definición derivada se distingue una lista omitida de una explícitamente vacía durante la herencia. Los campos de definición como `weapon` se escriben directamente en el bloque y el cargador los agrupa en `overrides`.

| Tipo de propiedad | Ejemplo | Qué hace falta para que tenga efecto |
|---|---|---|
| Etiqueta de contenido | `winter` | Declararla y usarla en una regla. Una etiqueta sola no otorga beneficios |
| Valor de una regla de mundo | `min_trade_level = 50` | Declarar entero, rango, valor por defecto y consumidor. El permiso de comercio puede leerlo en Lua |
| Efecto conocido | Sumar 5 a velocidad de ataque durante el evento | Registrar el atributo, unidades, operaciones, límites y orden de acumulación en Rust. Luego se reutiliza con datos |
| Estado por ejemplar | Ligado a una cuenta, cargas o vencimiento | Identidad, persistencia tipada y reglas de transferencia, restauración y migración. Puede requerir cambios de esquema |
| Mecánica nueva | Un efecto de congelación que el combate todavía no entiende | Implementar quién lo aplica, duración y fin en el servidor. Revisar qué puede representar el cliente |

Propongo admitir propiedades privadas de Lua **declaradas** por cada módulo. Por ejemplo, se podría cambiar el requisito de comercio sin añadir otro campo a una estructura de Rust por cada evento.

```toml
[[property]]
key = "min_trade_level"
scope = "world_item"
type = "integer"
min = 1
max = 400
default = 1
consumer = "can_trade"

[[policy]]
item = "kris"
issuance = "active"
properties = { min_trade_level = 50 }
```

Los números son ilustrativos. El validador comprueba que el consumidor existe y que solo recibe sus propiedades. Una clave desconocida, un valor fuera de rango o un campo sin consumidor impiden activar el cambio. Un permiso puede restringir una transferencia. La propiedad no puede levantar bloqueos ni omitir validaciones de propiedad, sesión o saldo. Con un baúl compartido, una restricción que deba seguir al objeto en todos los mundos requiere una regla compartida o un rasgo persistente. Una política local solo rige en el mundo que la cargó.

En este ejemplo se comprueba el nivel **del receptor** para cada pieza en ambos sentidos. El mundo construye `ctx.transfers` desde la oferta que ambos aceptan. Cada entrada contiene la vista del objeto, sus propiedades resueltas para ese consumidor y los datos permitidos del receptor. El motivo se declara en los mensajes del mundo.

```lua
local function can_trade(ctx)
    for _, transfer in ipairs(ctx.transfers) do
        if transfer.receiver.level < transfer.item.properties.min_trade_level then
            return { kind = "deny", reason = "recipient_level_too_low" }
        end
    end
    return { kind = "allow" }
end

return { can_trade = can_trade }
```

Esto limita ese camino de transferencia. Una regla que deba impedir también que el personaje reciba el ítem desde el piso, el baúl o una tienda necesita un permiso común de recepción para esos caminos.

## Límite del cliente

| Cambio | Comprobación antes de habilitar |
|---|---|
| Premios, condiciones de entrega, restricciones o descuentos | Se pueden decidir en el servidor si la acción, la respuesta y el precio que se muestra ya tienen representación |
| Nivel, suerte y opciones conocidas | Verificar rangos y formatos de inventario, movimiento, selección y equipo visible donde corresponda |
| Otro nombre, icono, modelo, tamaño, requisito o estadística visible | Contrastar recursos y tablas del cliente. Un número válido en el paquete no garantiza que el cliente lo muestre bien |
| Nuevo campo visible sin espacio en el paquete | Requiere un perfil y cliente que lo entiendan. Bloquearlo en un perfil incompatible |

Una plantilla puede reutilizar la imagen de la Kris porque sigue siendo una Kris. No asignaría a dos definiciones indistinguibles la misma representación. La vista previa debe marcar las divergencias de texto, apariencia o cálculo. Solo permitiría una propiedad invisible cuando se declara como tal y no contradice lo que ve el jugador.

## Publicar, retirar y volver atrás

1. `items inspect kris` mostraría la definición resuelta, sus fuentes, mundos, plantillas y referencias. `items preview event_kris_3` simularía el resultado sin entregar nada. La consola completaría claves válidas según el mundo.
2. `items check` mostraría altas, cambios heredados, entregas afectadas, incompatibilidades y ejemplares existentes. Prepararía una revisión identificada por el contenido. Un fallo de lectura deja el estado como desconocido y bloquea un retiro definitivo.
3. `items apply <revision>` publicaría exactamente lo revisado. Cada mundo que comparte objetos debe poder leer primero la nueva versión. Una operación en curso conserva su revisión. Si una nueva regla invalida equipo en uso, se exige un plan explícito antes de activar el cambio.
4. Para dejar de entregar un ítem, cambiar `issuance` a `retired` y retirar sus referencias de kits, premios, tiendas y recetas en la misma revisión. La restricción se aplica también a entregas administrativas. Esperar a que terminen los pedidos anteriores antes de declarar completo el retiro. El objeto existente sigue siendo legible, movible y restaurable.
5. Eliminar la definición requiere comprobar todas las ubicaciones, incluidos personajes borrados recuperables, baúles y objetos en el piso cuando existan. Con referencias vivas se bloquea la eliminación. Una conversión o retiro de ejemplares necesita una operación explícita, comprobación previa y registro por identidad. Nunca se deduce de borrar un archivo.
6. Volver a la revisión anterior también pasa por el control de compatibilidad. Si ya se entregó un objeto nuevo, se detienen futuras entregas y se conserva la definición necesaria para leerlo. La vuelta atrás no revierte transacciones confirmadas.

**Orden que propongo.** Primero plantillas, vista previa y retiro seguro. Después propiedades declaradas y módulos Lua que generan datos. Luego funciones para condiciones que cambian en juego. Dejaría el estado persistente adicional para el primer caso que lo requiera. Las órdenes de esta sección todavía no existen.

## Dar, editar o quitar un ejemplar durante el juego

Cambiar el catálogo y operar sobre una mochila son acciones distintas. Para un operador autorizado propondría una vista previa obligatoria para modificaciones manuales. Los nombres y referencias son de ejemplo.

```text
items grant Mira event_kris_3
items list Mira
items edit Mira <item-id> level=5
items revoke Mira <item-id>
items confirm <preview-id> <reason>
```

La entrega muestra el lugar que ocupará. La lista permite elegir entre dos espadas idénticas por ubicación e identidad. La edición muestra los valores antes y después, incluidos requisitos y durabilidad máxima. Si un cambio invalida la posición actual, el operador debe resolver el destino explícitamente. La revocación afecta solo al ejemplar elegido. Los tres pedidos de escritura generan una vista previa que caduca. Únicamente la confirmación intenta escribir.

El servidor comprueba permisos separados, operador, mundo, dueño, revisión del contenido y versión del inventario. Si el objeto se movió, cambió de dueño o participa en una operación pendiente, se invalida la vista previa. La transacción registra motivo, operador, identidad, cambio y resultado. Repetir la misma confirmación devuelve el resultado anterior. El mundo actualiza al personaje y sus vecinos una vez que PostgreSQL confirma la transacción. Haría falta diseñar los permisos y la auditoría antes de implementar estas órdenes. Los scripts de eventos nunca reciben este acceso administrativo.

## Ejemplo de Lua al crear un personaje

Un servidor quiere dejar la espada y el escudo habituales del Dark Lord. Durante un evento de bienvenida quiere agregar una Box of Luck a la mochila de los personajes de esa clase que nazcan en ese mundo. Al terminar el evento, los nuevos vuelven a recibir el equipo normal.

Para un kit fijo alcanza con [la configuración actual](items.md#equipo-al-crear-un-personaje). Para el evento propongo que Rust le pase a Lua la clase y las campañas activas en ese mundo. Lua elige entre la lista habitual y un suplemento identificado por nombre. Cada suplemento contiene artículos completos y validables al cargar. El dueño puede cambiar las condiciones del evento y sus premios por separado.

| Responsabilidad | Dónde se define | Ejemplo |
|---|---|---|
| Identidad, tamaño, requisitos, opciones admitidas y representación | Catálogo de la generación | `box_of_luck`, de una celda |
| Equipo habitual y suplementos habilitados | Datos TOML del mundo | Una caja en el lugar 12 para el Dark Lord |
| Condición para entregar el suplemento | Regla Lua | Está activa la campaña de bienvenida |
| Autoridad, cantidad, lugar, persistencia y respuesta al cliente | Rust y PostgreSQL | Validar el kit completo y crear personaje y objetos en la misma transacción |

La alternativa de permitir que cada script construya cualquier objeto da más libertad para premios generados. También obliga a comprobar combinaciones nuevas en cada ejecución. Empezaría por listas con nombre. Si aparece una necesidad de generación dinámica, incorporaría plantillas con rangos explícitos y tiradas hechas por Rust.

## Cómo lo editaría un operador

El archivo de ajustes del mundo seleccionaría un módulo de su generación. Sin módulo, sigue el comportamiento actual. Un módulo con versión desconocida, una función declarada que falta o una clave repetida impiden publicar esa configuración.

```toml
[item_rules]
api = 1
module = "welcome"
hooks = ["select_starter"]

[[starter_supplement]]
key = "welcome_box"
classes = ["dark_lord"]
items = [{ slot = 12, item = "box_of_luck" }]
```

El módulo `scripts/items/welcome.lua` solo exportaría las funciones declaradas. El nombre del módulo se resuelve en el directorio de la generación. La lista de eventos proviene del servidor y se fija al recibir el pedido.

```lua
local function select_starter(ctx)
    if ctx.character.class == "dark_lord" and ctx.events.welcome then
        return { kind = "add", supplement = "welcome_box" }
    end
    return { kind = "default" }
end

return { select_starter = select_starter }
```

| Pedido | Respuesta del módulo | Efecto al confirmar |
|---|---|---|
| Dark Lord, bienvenida activa | `add("welcome_box")` | Espada, escudo y caja |
| Dark Lord, bienvenida inactiva | `default` | Espada y escudo |
| Elfa, bienvenida activa | `default` | Flechas y arco |
| Reingreso, restauración o reconexión | Sin invocación | Recupera los ejemplares que ya tiene |
| El kit habitual ya ocupa el lugar 12 | Configuración inválida | Se conserva la versión anterior |
| Error de lectura del inventario | Sin invocación | Se impide el ingreso con un inventario incompleto |

Este ejemplo entrega una caja por **personaje creado**. Un premio una vez por cuenta exigiría definir su vigencia, qué pasa al borrar el personaje y una restricción persistente para dos mundos concurrentes. Una variable global de Lua no alcanza.

## Datos y respuestas

Cada función recibe una vista de solo lectura. Se exponen los campos de su contrato. Los nombres de clase, artículo y evento son claves estables. Las identidades de ejemplar necesarias para una operación de varios objetos serían referencias opacas limitadas al pedido. El script no recibe claves de sesión, datos de acceso, direcciones, clientes, paquetes ni conexiones a la base.

```text
StarterContextV1
  world          WorldKey
  character      { class: ClassKey, level: Integer }
  events         Record<EventKey, Boolean>

StarterDecisionV1
  { kind: "default" }
  | { kind: "add", supplement: SupplementKey }

ItemViewV1
  definition     ItemKey
  level          Integer
  options        Record<OptionKey, Integer>
  properties     Record<PropertyKey, TypedValue> del consumidor
  condition      { kind: "durability" | "quantity" | "life", current: Integer }
                 | { kind: "none" }

EquipContextV1
  world          WorldKey
  character      { class: ClassKey, level: Integer }
  events         Record<EventKey, Boolean>
  item           ItemViewV1
  target         EquipmentSlot

PermissionV1
  { kind: "allow" }
  | { kind: "deny", reason: ReasonKey }
```

Las claves desconocidas son errores. Cada evento declarado tiene un booleano aunque esté inactivo. Los permisos aceptan únicamente motivos configurados y traducibles por el mundo. La capa Rust convierte las respuestas en variantes tipadas. Rechaza campos extra, enteros fuera del rango, fracciones, tablas cíclicas, metatablas y listas con huecos. Los identificadores de 64 o 128 bits nunca pasan por un número de Lua.

## Contratos que sumaría al llegar a cada sistema

| Función | Entrada adicional | Salida permitida | Límite que mantiene Rust |
|---|---|---|---|
| `select_starter` | `StarterContextV1` | `StarterDecisionV1` | Un suplemento habilitado para esa clase. Todos los objetos deben caber juntos |
| `can_equip` | `EquipContextV1` | `PermissionV1` | Permite restricciones adicionales. Se mantienen clase, nivel, manos, atributos y bloqueos |
| `select_drop_table` | Evento, mapa y fuente de la caída | Clave de tabla habilitada para esa fuente | Pesos, sorteo, propietario, cupo y creación |
| `purchase_discount` | Tienda, artículo, cantidad y precio base | Descuento entero en puntos básicos | De 0 al máximo de la tienda, hasta 10 000. Descuento redondeado hacia abajo sobre el total antes de restar |
| `can_trade` | Vista de la oferta de ambos participantes | `PermissionV1` | Propiedad, saldo, grillas y aprobación de la misma oferta por ambos |
| `mix_chance` | Receta, materiales verificados y tasa base | Probabilidad entera en puntos básicos | Intervalo de la receta, sorteo, cobro y resultado en una transacción |
| `on_item_committed` | Resumen de un hecho confirmado | Aviso opcional con clave de texto | Sin modificaciones ni nuevas entregas. Un fallo del aviso deja firme la operación |

Un punto básico equivale a 0,01 %. Estos son contratos independientes. Cada sistema habilitaría solo lo que necesite. Mantendría las fórmulas de daño, la apariencia y los requisitos del cliente en las reglas comprobadas de la generación. Un movimiento común dentro de la mochila no necesita invocar Lua.

Un segundo ejemplo restringe equipar una pieza durante un torneo. El permiso no saltea las validaciones del juego. Arrastrar sobre un destino ocupado sigue rechazado y ambos objetos conservan su posición.

```lua
local function can_equip(ctx)
    if ctx.events.tournament and ctx.item.level > 9 then
        return { kind = "deny", reason = "tournament_upgrade_limit" }
    end
    return { kind = "allow" }
end

return { can_equip = can_equip }
```

Ese tope es ilustrativo. Si el único cambio frecuente es el número, lo declararía en los datos del torneo. Esta regla se aplica al intentar equipar. Para impedir entrar con una pieza ya equipada hace falta también el permiso de ingreso al torneo.

## Ejecución, fallos y recarga

1. `content` carga y valida juntos el catálogo, las listas por clase, los suplementos, las reglas y sus ejemplos. Comprueba cada combinación de clase y suplemento habilitada y la geometría de las grillas. `mu-world` verifica que el perfil del cliente pueda mostrar cada resultado antes de publicar una versión inmutable por mundo. Los pedidos iniciados conservan su versión hasta terminar.
2. `mu-world` toma una copia mínima de los datos y ejecuta la función fuera del hilo de simulación y de la transacción SQL. El módulo trabaja en un entorno limpio por decisión. No hay reloj, azar global, archivos, carga dinámica, red ni acceso a otros jugadores. El servidor aporta eventos y resultados de sorteos cuando el contrato los requiera.
3. Una regla opcional ausente conserva la política predeterminada. Si una regla previa a la confirmación falla, se excede en tiempo o memoria o devuelve un valor inválido, se cancela el pedido entero antes de cobrar o entregar. El registro identifica mundo, versión, módulo, función, línea y causa. Una recarga fallida deja en uso la versión anterior.
4. Rust valida la decisión y prepara cambios concretos. Dentro de la transacción vuelve a comprobar sesión, arranque del mundo, dueños, bloqueos y estado que decidió el resultado. Si algo cambió, descarta la propuesta. Si cambió la oferta de comercio, se requieren de nuevo ambas aceptaciones.
5. El servidor confirma una sola vez los cambios, el resultado y el historial con el identificador de operación. Ante una respuesta incierta consulta ese mismo identificador bajo exclusión y reconcilia a todos los participantes antes de responder. Un reintento interno con el mismo identificador conserva la decisión y la tirada. El cliente 1.02i no envía este identificador en `F3 01` o `24`. Otro paquete del cliente es un pedido nuevo y se valida contra el estado actual. Si se necesita reproducir la decisión después de reiniciar, habría que persistir además la versión del contenido y la decisión resuelta. Ese cambio de esquema se evaluaría por separado.
6. Los vecinos y el dueño reciben el resultado tras la confirmación. Un aviso opcional posterior no participa de la transacción. La entrega garantizada de avisos exigiría otro contrato de persistencia.

## Qué se comprobó

Se ejecutaron por separado el generador de tres plantillas y las tres funciones de decisión con Lua 5.3. La función de permiso se probó con ofertas sintéticas en ambos sentidos y receptores por debajo del mínimo y en el nivel justo. Se comprobó la elección del suplemento con la bienvenida activa e inactiva, otra clase, el límite de torneo en +9 y +10 y la ausencia de la restricción fuera del torneo. También se leyó el TOML de muestra y se contrastaron sus claves y lugares con la generación. Falta ejecutar el contrato dentro del servidor, comprobar el aislamiento de Luau y medir el costo.

## Cómo evaluaría la propuesta

- Probar la misma entrada dos veces en entornos limpios y con dos configuraciones de mundo distintas. Verificar herencia, lista vacía, suplemento inválido y cambio de campaña durante un pedido.
- Simular una recarga con una definición que rompe un kit heredado. Verificar que catálogo y reglas anteriores sigan activos. Hacer otro intento con un objeto cuya vista de creación no cabe en 1.02i.
- Rechazar una concesión fuera de la lista, un permiso que contradice un bloqueo, una tabla mal formada y un script que agota sus recursos. Verificar que saldo, inventario e historial permanezcan sin cambios.
- Cortar la respuesta al confirmar, recargar las reglas y reintentar internamente con el mismo identificador. Comprobar una sola entrega con el resultado original. Comprobar que un aviso fallido no repita el premio.
- Medir latencia, memoria y cola bajo carga antes de definir límites por servidor. La prueba de [resets](evidencia/contrato-de-resets.md) sirve de antecedente. Para inventario todavía falta medir.

El primer prototipo de una decisión durante el juego se limita a `select_starter` con dos mundos y una campaña. Compararía el resultado con la misma entrega configurada íntegramente en TOML. [Diseño de ítems](items.md) · [Motor de Lua propuesto](motor-de-lua.md) · [Decisiones del servidor](2026-12-15-servidor-rust-design.md#datos-y-reglas-en-caliente).
