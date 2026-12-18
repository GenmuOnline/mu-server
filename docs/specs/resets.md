# Resets y tope de puntos

2026-12-16. Decidido con el usuario.

## Qué decidió el usuario
1. El sistema de resets va **adentro del servidor**.
2. **El tope es 64.000 puntos por atributo.** Al llegar no se puede sumar más, ni con el botón ni por comando (`/addstr` y los demás).
3. El nivel para crear un gremio es configurable, y conviene que dependa de los resets del personaje.
4. El reset se pide **con `/reset` y con un NPC**, los dos.
5. **Todo el reset se define en Lua:** nivel, costo, máximo, y si se conservan los puntos o se dan de nuevo. El servidor pone el contrato; el dueño, las reglas.
6. Velocidad de ataque: **200 como mucho**, como OpenMU, configurable.

El [registro de MUna](muna.md#comandos-de-jugador) propone cómo atender `/reset` sin duplicar la regla del NPC. La [prueba con cuatro mundos](evidencia/resets-mundos-rapidos.md) separa las garantías ya decididas del diseño de persistencia propuesto.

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
Un archivo, `scripts/reset.lua`, con dos funciones. Las dos reciben al personaje y no pueden cambiarlo: solo contestan.

**Lo que el script puede mirar**

| | |
|---|---|
| `character.name`, `class`, `level`, `resets`, `zen` | |
| `character.vip` | nivel de VIP, 0 si no tiene |
| `character.unspent_points` | puntos sin repartir |
| `character.stats` | `strength`, `agility`, `vitality`, `energy`, `command` |
| `character.world` | en qué subservidor está |

**`reset.requirements(character)`: qué se pide**

| Campo | Qué es | Si no está |
|---|---|---|
| `level` | nivel mínimo | obligatorio |
| `zen` | costo | 0 |
| `items` | lista de `{ group, number, amount }` | ninguno |
| `maximum_resets` | tope | sin tope |
| `denied` | un texto: no puede, y por qué | puede |

**`reset.result(character)`: qué se da**

| Campo | Qué es | Si no está |
|---|---|---|
| `level` | con qué nivel queda | 1 |
| `stats` | `"keep"` los conserva; `"reset"` los borra y vuelve al inicio de su clase; o una tabla con **el valor exacto de cada uno** | `"keep"` |
| `points` | puntos para repartir | 0 |
| `points_mode` | `"add"` los suma a los que tenía; `"replace"` los reemplaza | `"add"` |
| `go_to_town` | lo manda al pueblo | `true` |
| `back_to_selection` | vuelve a la selección de personajes | `false` |

### Dos ejemplos, para copiar y cambiar
Conserva los puntos, y cuesta cada vez más:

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
    return { level = 1, stats = "keep" }
end

return reset
```

Como viene OpenMU, con descuento para VIP:

```lua
local reset = {}

function reset.requirements(character)
    local price = character.resets + 1
    return { level = 400, zen = if character.vip > 0 then 0 else price }
end

function reset.result(character)
    return {
        level = 10,
        stats = "reset",
        points = 1500 * (character.resets + 1),
        points_mode = "replace",
        back_to_selection = true,
    }
end

return reset
```

**Límite pendiente para 1.02i.** El segundo ejemplo genera 66.000 puntos disponibles en el reset 44. El campo del ingreso actual admite 65.535. Antes de habilitar esa fórmula hay que resolver los excedentes y validar el equipo que quedará después de bajar nivel o atributos. [Casos por resolver](evidencia/resets-mundos-rapidos.md#antes-de-habilitarlo).

### El script decide; el servidor hace
1. Pregunta los requisitos y los comprueba. Si falta algo, le dice al jugador qué.
2. Pregunta el resultado y lo revisa.
3. **Cobra y aplica todo junto, o nada.** Ni un error ni un corte pueden cobrar sin dar el reset. La [revisión de Astra](consultas/revision-de-openmu-astra.md#5-resets) identifica en OpenMU un riesgo por el orden de las mutaciones. No se reprodujo una pérdida.
4. `/reset` y el NPC pasan por el mismo lugar.

**Lo que el servidor rechaza, diga lo que diga el script:** un campo con un nombre que no existe, números negativos o con decimales, un nivel fuera de rango, un ítem que no existe, y pasar los 64.000 por atributo. Un script así no se carga, y sigue el anterior. Si falla con un jugador, ese reset no se hace, no se cobra, y la consola dice por qué.

**Cómo se prueba:** un comando de consola muestra qué pediría y qué daría el script a un personaje, sin hacerlo.

### Más ejemplos
**Progresivo, por tramos:** más resets, más nivel, más caro y más puntos.

```lua
local tiers = {
    { from = 50, level = 400, zen = 100_000_000, points = 800 },
    { from = 10, level = 380, zen = 25_000_000, points = 500 },
    { from = 0, level = 350, zen = 5_000_000, points = 300 },
}

local function tier_of(resets)
    for _, tier in tiers do
        if resets >= tier.from then return tier end
    end
    error("no tier")
end
```

**Borra la mitad de cada atributo:**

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
- `characters.reset_count`, en el borrador de la base.
- Las reglas, en `scripts/reset.lua`. Los topes, en un archivo de datos. Los dos se cambian con `reload`.
- El tope lo controla **un solo lugar** del juego, por el que pasan el botón, los comandos y cualquier premio.
