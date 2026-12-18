# Reglas de ítems en Lua · Propuesta v1

**Para discutir.** Hoy se puede personalizar el equipo por clase y por servidor en TOML. Este documento propone cómo agregar decisiones condicionales. Los nombres nuevos son ejemplos de una API futura. Los archivos de configuración actuales rechazan esas claves.

## Primer caso que habilitaría Lua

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

Se ejecutaron por separado los dos ejemplos con Lua 5.3. Se comprobó la elección del suplemento con la bienvenida activa e inactiva, otra clase, el límite de torneo en +9 y +10 y la ausencia de la restricción fuera del torneo. También se leyó el TOML de muestra y se contrastaron sus claves y lugares con la generación. Falta ejecutar el contrato dentro del servidor, comprobar el aislamiento de Luau y medir el costo.

## Cómo evaluaría la propuesta

- Probar la misma entrada dos veces en entornos limpios y con dos configuraciones de mundo distintas. Verificar herencia, lista vacía, suplemento inválido y cambio de campaña durante un pedido.
- Simular una recarga con una definición que rompe un kit heredado. Verificar que catálogo y reglas anteriores sigan activos. Hacer otro intento con un objeto cuya vista de creación no cabe en 1.02i.
- Rechazar una concesión fuera de la lista, un permiso que contradice un bloqueo, una tabla mal formada y un script que agota sus recursos. Verificar que saldo, inventario e historial permanezcan sin cambios.
- Cortar la respuesta al confirmar, recargar las reglas y reintentar internamente con el mismo identificador. Comprobar una sola entrega con el resultado original. Comprobar que un aviso fallido no repita el premio.
- Medir latencia, memoria y cola bajo carga antes de definir límites por servidor. La prueba de [resets](evidencia/contrato-de-resets.md) sirve de antecedente. Para inventario todavía falta medir.

El primer prototipo que propongo se limita a `select_starter` con dos mundos y una campaña. Compararía el resultado con la misma entrega configurada íntegramente en TOML. [Diseño de ítems](items.md) · [Motor de Lua propuesto](motor-de-lua.md) · [Decisiones del servidor](2026-12-15-servidor-rust-design.md#datos-y-reglas-en-caliente).
