# Resets y tope de puntos

2026-12-16. **Para trabajarlo con el usuario.** Todavía no hay nada aprobado salvo lo de acá abajo.

## Qué decidió el usuario
1. El sistema de resets va **adentro del servidor**.
2. **El tope es 64.000 puntos por atributo.** Al llegar no se puede sumar más, ni con el botón ni por comando (`/addstr` y los demás).
3. El nivel para crear un gremio es configurable, y conviene que dependa de los resets del personaje.
4. El reset se pide **con `/reset` y con un NPC**, los dos.
5. Nivel, costo, máximo y todo lo demás se cambian **en Lua**.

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

**El problema de recortar:** ese Dark Knight pierde dos tercios de la vida sin que la barra se mueva.

**Propuesta: lo de OpenMU, pero en proporción.** El servidor usa la vida real. Si el máximo pasa de 65.535, al cliente se le mandan los dos números achicados por igual: con la mitad de la vida se ve la mitad de la barra. El número deja de ser el real; la barra, no miente nunca. Lo mismo para el maná.

**La velocidad de ataque:** OpenMU la frena en 200, la física y la mágica (`Stats.cs`). El 1.02i no tiene tope: un Dark Knight con 64.000 de agilidad tendría 4.266. **Propuesta: 200, configurable.**

**El tope por atributo:** en OpenMU es un dato de cada atributo, y el botón y el comando pasan por el mismo lugar (`IncreaseStatsAction`). Acá igual, con 64.000.

## El reset, en Lua
Idea del usuario. En OpenMU el reset se configura desde el panel, con una lista de opciones (abajo). Con un script, además, se pueden combinar como se quiera.

```lua
-- scripts/reset.lua: sample values
local reset = {}

function reset.requirements(character)
    local discount = if character.vip > 0 then 0.5 else 1
    return {
        level = if character.resets < 10 then 350 else 400,
        zen = 10_000_000 * (character.resets + 1) * discount,
        items = { { group = 14, number = 13, amount = 1 } },
        maximum_resets = 100,
    }
end

function reset.result(character)
    return { level = 1, keep_stats = true, points = 0, go_to_town = true }
end

return reset
```

**El script decide; el servidor hace.**
1. Rust le pregunta al script qué pide, y comprueba nivel, zen e ítems.
2. Le pregunta qué da, y revisa que tenga sentido: nivel entre 1 y el máximo, puntos que no sean negativos, y el tope de 64.000.
3. **Cobra y aplica todo junto, o nada.** Un error en el script, o un corte, no puede cobrar sin dar el reset.

El comando y el NPC pasan por el mismo lugar. Al jugador se le dice qué le falta. `reload` valida el script antes de usarlo; si está mal, sigue el anterior.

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

## Qué falta decidir
1. Si en cada reset se conservan los puntos ya repartidos, o vuelven al inicio y se dan puntos por reset.

| | Cómo es | Todos los atributos en 64.000 (4) |
|---|---|---|
| **Conservar** | Se suman los de cada vuelta, 1.995 | 128 resets |
| **Como OpenMU** | Vuelven al inicio, y recibe 1.500 × los resets que lleva, para repartir de nuevo | 171 resets |

2. Con qué valores arranca el script: nivel, costo y máximo. Se cambian cuando quieras.
3. Si la barra de vida en proporción y los 200 de velocidad están bien.

## Dónde queda
- `characters.reset_count`, en el borrador de la base.
- Las reglas, en `scripts/reset.lua`. Los topes, en un archivo de datos. Los dos se cambian con `reload`.
- El tope lo controla **un solo lugar** del juego, por el que pasan el botón, los comandos y cualquier premio.
