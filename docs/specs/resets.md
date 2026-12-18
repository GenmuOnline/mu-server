# Resets y tope de puntos

Decisiones del 16 de diciembre de 2026. Actualización del 18 de diciembre para el reset dentro del juego. El contrato sigue en diseño.

## Qué decidió el usuario
1. El sistema de resets va **adentro del servidor**.
2. **El tope es 64.000 puntos por atributo.** Al llegar no se puede sumar más, ni con el botón ni por comando (`/addstr` y los demás).
3. El nivel para crear un gremio es configurable, y conviene que dependa de los resets del personaje.
4. El reset se pide **con `/reset` y con un NPC**, los dos.
5. **El administrador define en Lua** el nivel, el costo, el máximo y la forma de conservar o repartir los puntos. El servidor valida y aplica el resultado.
6. El máximo de velocidad de ataque es **200**, como en OpenMU, y es configurable.
7. El reset debe poder completarse **dentro del juego**, sin volver a selección, cerrar el cliente ni iniciar otra sesión. Cada servidor puede combinar reglas progresivas, acumulativas y fórmulas propias en Lua.
8. La [regla principal en Lua](#regla-principal-en-lua-para-volver-a-repartir) quita los puntos asignados, restaura los atributos iniciales de la clase y entrega puntos libres para que el jugador los reparta.

El [registro de MUna](muna.md#comandos-de-jugador) propone cómo atender `/reset` sin duplicar la regla del NPC. La [prueba con cuatro mundos](evidencia/resets-mundos-rapidos.md) separa las garantías ya decididas del diseño de persistencia propuesto.

## Reset dentro del juego

El personaje puede pedir `/reset` o hablar con el NPC y seguir jugando con la misma sesión, conexión y selección de personaje. El servidor mantiene su lugar en el mundo durante la operación. Un rechazo deja al personaje en las condiciones anteriores y le explica el motivo.

El resultado de Lua controla dos decisiones independientes.

| `back_to_selection` | `go_to_town` | Qué ve el jugador |
|---|---|---|
| `false` | `false` | Continúa jugando en su celda, si sigue siendo válida. |
| `false` | `true` | Sigue en el mundo y aparece en el pueblo de su generación. Es el valor predeterminado del diseño anterior por tablas. En M2 se solicita con `reset:move_to_town()`. |
| `true` | Cualquiera | Solo si el administrador eligió expresamente la selección. La ubicación guardada para la próxima entrada depende de `go_to_town`. |

Antes de cobrar, el servidor comprueba que el perfil admita los cambios y que el destino sea válido. Tras confirmar el reset actualiza la misma presencia, comunica los cambios y deja que el jugador siga moviéndose, reparta puntos y gane experiencia. Un traslado al pueblo actualiza también la visibilidad de los jugadores cercanos. Se descarta la ruta de movimiento anterior al traslado.

**Criterio de aceptación.** El cliente muestra el nivel, la experiencia y su próximo umbral, los puntos libres, los atributos, la vida, el maná, BP, Zen y el equipo correctos. Puede subir de nivel de nuevo sin reconectar. Si el perfil aún no permite representar un resultado, se debe detectar al preparar la regla o antes del cobro y explicar la incompatibilidad. Nunca se fuerza una vuelta a selección como solución implícita. Falta [validar el flujo en 1.02i](evidencia/resets-mundos-rapidos.md#qué-puede-refrescar-el-cliente-en-el-juego).

## Cómo combinar reglas

Cada mundo elige su regla de Luau. Las palabras *progresivo* y *acumulativo* describen decisiones que se pueden combinar. El contrato admite fórmulas propias sin enumerar modos cerrados.

| El administrador quiere | Qué define en Lua |
|---|---|
| Requisitos progresivos | `requirements` calcula nivel, Zen o ítems según los resets anteriores, la clase o el VIP. |
| Conservar lo invertido | `stats = "keep"` mantiene los atributos repartidos. |
| Acumular puntos libres | `points_mode = "add"` suma solo el premio de esta vuelta a los puntos sin repartir. Con `points = 0` conserva el saldo. |
| Volver a repartir | `stats = "reset"` restaura los atributos de la clase. `points_mode = "replace"` fija el total disponible que calcule la regla. |
| Aplicar una fórmula propia | `stats` puede contener una tabla con los valores finales de cada atributo de la clase. |

Ambas funciones leen el mismo estado previo. `character.resets` cuenta los resets **ya completados**. El siguiente número es `character.resets + 1`. El servidor incrementa el contador una sola vez al confirmar. Si el premio se calcula como total acumulado, se usa `"replace"` para evitar volver a sumar premios anteriores.

## Cuánto tarda en llenarse
Con los puntos por nivel del 1.02i y sin borrar los puntos en cada reset:

| | Puntos por reset (nivel 1 a 400) | Un atributo en 64.000 | Todos en 64.000 |
|---|---|---|---|
| Dark Wizard, Dark Knight, Elfa | 1.995 | 32 resets | 128 |
| Magic Gladiator | 2.793 | 23 | 92 |
| Dark Lord, con mando | 2.793 | 23 | 115 |

## La vida y el cliente
**La fórmula** es la misma en el 1.02i y en OpenMU: lo que trae la clase, más algo por nivel, más algo por punto de vitalidad.

| | 1.02i, con los valores del repack | OpenMU |
|---|---|---|
| Dark Knight | 110 + 2 por nivel + **3** por punto | 35 + 2 por nivel + **3** por punto |
| Magic Gladiator | 110 + 1 por nivel + **3** por punto | 57 + 1 por nivel + **2** por punto |
| Dark Lord | 110 + 1 por nivel + **2** por punto | 48,5 + 1,5 por nivel + **2** por punto |
| Dark Wizard | 60 + 1 por nivel + **2** por punto | 30 + 1 por nivel + **2** por punto |
| Elfa | 80 + 1 por nivel + **2** por punto | 39 + 1 por nivel + **2** por punto |

En el 1.02i se cuentan desde el nivel 1 y la vitalidad inicial, y en OpenMU desde cero: por eso el número fijo es distinto y el resultado casi igual. Un Dark Knight de nivel 400 con 64.000 de vitalidad tiene **192.833** en el 1.02i y **192.835** en OpenMU.

**El cliente original no puede mostrar más de 65.535:** la vida viaja en dos bytes (`0x4d3510`).

**Cómo lo resuelve OpenMU:** no toca la vida. El servidor usa la real, y al cliente original le manda 65.535 como mucho (`AttributeValueExtensions.cs`). Sin ese recorte, dicen, 290.505 se vería como 28.361. A su propio cliente le manda el número entero.

**Decidido por el usuario (2026-12-16): igual que OpenMU.** El servidor usa la vida real, y al cliente se le manda 65.535 como mucho. Lo mismo con el maná.

Consecuencia: ese Dark Knight ve la barra llena hasta que le quedan 65.535, un tercio de su vida. Después baja normal.

**La velocidad de ataque:** OpenMU la frena en 200, la física y la mágica (`Stats.cs`). El 1.02i no tiene tope: un Dark Knight con 64.000 de agilidad tendría 4.266. **Decidido: 200, configurable.**

**El tope por atributo:** en OpenMU es un dato de cada atributo, y el botón y el comando pasan por el mismo lugar (`IncreaseStatsAction`). Acá igual, con 64.000.

## El contrato

**Actualización para MUna.** El [listener `MUna.on_reset`](muna.md#un-reset-con-una-sola-regla) es la interfaz elegida para M2. Tanto `/reset` como sus alias y el NPC usan la misma política. En ese listener omitir el traslado conserva la celda. Las tablas y ejemplos siguientes documentan el diseño anterior y las pruebas de sus fórmulas. Sus valores por omisión corresponden a aquella versión. El servidor valida y confirma los cambios una sola vez.

Cada mundo elige una regla de Luau, por ejemplo `scripts/reset.lua`. El archivo devuelve dos funciones. Ambas leen al personaje y responden con datos. Rust aplica los cambios confirmados.

El dueño del mundo puede reemplazar la fórmula por un algoritmo propio dentro de `reset.requirements(character)` y `reset.result(character)`. Por ejemplo, puede combinar tramos de resets con un descuento VIP y un reparto de puntos distinto por clase. Mientras use los datos y resultados de este contrato y respete los límites del mundo, alcanza con editar Lua. Si necesita un dato o efecto nuevo hay que ampliar el contrato y validarlo en Rust. La misma regla se aplica a `/reset`, sus [alias configurados](muna.md#alias-por-comando) y el NPC.

**Lo que el script puede mirar**

| | |
|---|---|
| `character.name`, `class`, `level`, `resets`, `zen` | |
| `character.vip` | nivel de VIP, 0 si no tiene |
| `character.unspent_points` | puntos sin repartir |
| `character.stats` | `strength`, `agility`, `vitality`, `energy`, `command` |
| `character.world` | en qué subservidor está |

**Requisitos de `reset.requirements(character)`**

| Campo | Qué es | Si no está |
|---|---|---|
| `level` | nivel mínimo | obligatorio |
| `zen` | costo | 0 |
| `items` | lista de `{ group, number, amount }` | ninguno |
| `maximum_resets` | tope | sin tope |
| `denied` | un texto: no puede, y por qué | puede |

**Resultado de `reset.result(character)`**

La columna final describe los campos omitidos por una regla. La [regla principal](#regla-principal-en-lua-para-volver-a-repartir) elige explícitamente cómo restaurar los atributos y calcular el saldo.

| Campo | Qué es | Si no está |
|---|---|---|
| `level` | con qué nivel queda | 1 |
| `stats` | `"keep"` los conserva; `"reset"` los borra y vuelve al inicio de su clase; o una tabla con **el valor exacto de cada uno** | `"keep"` |
| `points` | puntos para repartir | 0 |
| `points_mode` | `"add"` los suma a los que tenía; `"replace"` los reemplaza | `"add"` |
| `go_to_town` | lo manda al pueblo | `true` |
| `back_to_selection` | vuelve a la selección de personajes | `false` |

### Regla principal en Lua para volver a repartir

La misma regla sirve para `/reset` y para el NPC. En este ejemplo el jugador permanece en su celda. El dueño del mundo puede editar el nivel, el costo, la cantidad de resets y la fórmula de puntos en `scripts/reset.lua`. Los números son ilustrativos.

```luau
local reset = {}

function reset.requirements(character)
    return {
        level = 400,
        zen = 5_000_000,
        maximum_resets = 100,
    }
end

function reset.result(character)
    local next_reset = character.resets + 1

    return {
        level = 1,
        stats = "reset",
        points = 300 * next_reset,
        points_mode = "replace",
        go_to_town = false,
        back_to_selection = false,
    }
end

return reset
```

`stats = "reset"` retira lo que el jugador repartió y restaura los valores de su clase en la [generación activa](../../generations/season-1/content/classes.toml). El Dark Knight del ejemplo vuelve a 28 de fuerza, 20 de agilidad, 25 de vitalidad y 10 de energía. El Dark Lord vuelve a 26, 20, 20 y 15, con 25 de mando. El jugador elige cómo repartir sus nuevos puntos.

`points_mode = "replace"` interpreta `points` como el **total nuevo**. Si un personaje ya hizo 10 resets, al completar el número 11 recibe 3.300 puntos para repartir. El resultado es el mismo si antes le quedaban 0 o 120 libres. El saldo anterior queda reemplazado. Los puntos que ya se invirtieron tampoco se vuelven a sumar. Para conservar los puntos libres, otra regla puede usar `"add"` con el premio de esa vuelta.

El servidor lee las bases de la clase, valida el equipo y los límites, y confirma cobro y nuevo estado juntos. Los dos campos `stats` y `points_mode` se indican explícitamente en la regla principal. Se mantienen las otras variantes para mundos que las elijan. [Pruebas de redistribución](evidencia/contrato-de-resets.md#redistribución-configurada-en-lua).

### Precio creciente y atributos conservados

Este ejemplo vuelve al pueblo dentro del juego. Conserva los puntos disponibles y cobra 10 millones de Zen multiplicados por el número del próximo reset.

```lua
local reset = {}

function reset.requirements(character)
    return {
        level = 400,
        zen = 10_000_000 * (character.resets + 1),
        maximum_resets = 100,
    }
end

function reset.result(character)
    return { level = 1, stats = "keep", go_to_town = true, back_to_selection = false }
end

return reset
```

### Redistribución y descuento para VIP

Esta variante se inspira en la fórmula de puntos de OpenMU. El personaje sigue en el mundo. El tope de 43 resets es exclusivo de este ejemplo para que el premio quepa en el campo de 1.02i.

```lua
local reset = {}

function reset.requirements(character)
    local price = character.resets + 1
    return { level = 400, zen = if character.vip > 0 then 0 else price, maximum_resets = 43 }
end

function reset.result(character)
    return {
        level = 10,
        stats = "reset",
        points = 1500 * (character.resets + 1),
        points_mode = "replace",
        go_to_town = true,
        back_to_selection = false,
    }
end

return reset
```

**Límite pendiente para 1.02i.** La fórmula de la variante con descuento VIP daría 66.000 puntos disponibles si se permitiera el reset 44. El campo del ingreso actual admite 65.535. Antes de ampliar ese tramo hay que resolver los excedentes y validar el equipo que quedará después de bajar nivel o atributos. [Casos por resolver](evidencia/resets-mundos-rapidos.md#antes-de-habilitarlo).

### Validación y guardado del resultado
1. Pregunta los requisitos y los comprueba. Si falta algo, le dice al jugador qué.
2. Pregunta el resultado y lo revisa.
3. **Cobra y aplica todo junto, o nada.** Ni un error ni un corte pueden cobrar sin dar el reset. La [revisión de Astra](consultas/revision-de-openmu-astra.md#5-resets) identifica en OpenMU un riesgo por el orden de las mutaciones. No se reprodujo una pérdida.
4. `/reset` y el NPC pasan por el mismo lugar.

**Lo que el servidor rechaza, diga lo que diga el script:** un campo con un nombre que no existe, números negativos o con decimales, un nivel fuera de rango, un ítem que no existe, y pasar los 64.000 por atributo. Un script así no se carga, y sigue el anterior. Si falla con un jugador, ese reset no se hace, no se cobra, y la consola dice por qué.

**Cómo se prueba:** un comando de consola muestra qué pediría y qué daría el script a un personaje, sin hacerlo.

### Progresivo y acumulativo en la misma regla

Ejemplo alternativo para un mundo que sube los requisitos por tramos, conserva los atributos y agrega puntos libres. Los valores son ilustrativos. Se puede cambiar de tramo, fórmula o destino sin modificar el comando ni el NPC.

```luau
local reset = {}

local tiers = {
    { from = 50, level = 400, zen = 100_000_000, points = 800 },
    { from = 10, level = 380, zen = 25_000_000, points = 500 },
    { from = 0,  level = 350, zen = 5_000_000, points = 300 },
}

local function tier_of(completed)
    for _, tier in ipairs(tiers) do
        if completed >= tier.from then
            return tier
        end
    end
    error("invalid reset count")
end

function reset.requirements(character)
    local tier = tier_of(character.resets)
    return { level = tier.level, zen = tier.zen }
end

function reset.result(character)
    local tier = tier_of(character.resets)
    return {
        level = 1,
        stats = "keep",
        points = tier.points,
        points_mode = "add",
        go_to_town = false,
        back_to_selection = false,
    }
end

return reset
```

Con 10 resets completados, nivel 380, 30 millones de Zen y 120 puntos libres, el siguiente reset deja al personaje en nivel 1, con 11 resets, 5 millones de Zen y 620 puntos libres. Conserva los atributos y continúa en su celda. Con 9 resets todavía se aplica el primer tramo. El segundo empieza al pedir el reset número 11.

### Fórmula personalizada para los atributos

Este fragmento reemplaza únicamente `reset.result` en el archivo anterior. Conserva la mitad de cada atributo, redondeada hacia abajo, y agrega 100 puntos libres. El mando solo se incluye cuando existe en la clase.

```lua
function reset.result(character)
    local after = {}
    for name, value in character.stats do after[name] = value // 2 end
    return { stats = after, points = 100 }
end
```

### Qué tan confiable es
**Probado el 2026-12-16 con Luau en un programa descartable:** [30 scripts](evidencia/contrato-de-resets.md), 5 buenos y 25 malos a propósito. Los 25 se rechazaron. La primera versión del contrato tenía dos fallas, que salieron ahí y están corregidas.

1. **Cada reset usa un motor de Lua nuevo.** El script no puede acordarse del jugador anterior. Cuesta 0,16 ms.
2. **Límites:** 5 ms y 8 MB. Se corta aunque el script trate de atajar el error.
3. **Ensayo al cargar:** se corre con las cinco clases, con y sin VIP, y cada cantidad de resets hasta el máximo, o hasta 1000 si no hay. Encuentra errores que solo aparecen en el reset 37, o solo con el Dark Lord. Puede tardar un segundo y medio: va **afuera del hilo del juego.**
4. **Un atributo que la clase no tiene no aparece.** Si el script da valores exactos, tienen que estar todos los de esa clase.

**Lo que no puede saber el servidor:** si las reglas son justas. Un reset que cuesta 0 es válido. Para eso está la muestra por consola.

**Sin probar todavía:** que cobrar y aplicar sea todo junto también en la base. Se prueba al programarlo, cortando en cada paso.

## Qué permite configurar OpenMU
Sirve de lista para elegir (`ResetConfiguration.cs`). Se pide con `/reset` o con un NPC.

| | De fábrica |
|---|---|
| Nivel necesario, que puede cambiar según cuántos resets lleva | 400 |
| Nivel después | 10 |
| Costo en zen, fijo o multiplicado por los resets | por los resets |
| Ítem necesario, y cuántos según los resets | ninguno |
| Puntos por reset, por tramos; si reemplazan o se suman | 1.500 × resets, reemplazan |
| Si los atributos vuelven al inicio | sí |
| Máximo de resets | sin máximo |
| Si manda al pueblo, y si vuelve a la selección de personajes | sí, y sí |

## Conservar o repartir de nuevo
Para el que escriba el script. Todos los atributos de un Dark Knight en 64.000:

| | Resets |
|---|---|
| Conserva los puntos, y suma 1.995 por vuelta | 128 |
| Vuelven al inicio, y recibe 1.500 × los resets que lleva | 171 |

## Dónde queda
- La [migración 0003](../../crates/storage/migrations/0003_characters_sessions.sql) ya declara `characters.reset_count`. Falta integrarlo en la carga y el guardado del reset.
- Las reglas, en `scripts/reset.lua`. Los topes, en un archivo de datos. Los dos se cambian con `reload`.
- El tope lo controla **un solo lugar** del juego, por el que pasan el botón, los comandos y cualquier premio.
