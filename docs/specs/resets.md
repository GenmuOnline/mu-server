# Resets y tope de puntos

2026-12-16. **Para trabajarlo con el usuario.** Todavía no hay nada aprobado salvo lo de acá abajo.

## Qué decidió el usuario
1. El sistema de resets va **adentro del servidor**.
2. **El tope es 64.000 puntos por atributo.** Al llegar no se puede sumar más, ni con el botón ni por comando (`/addstr` y los demás).
3. El nivel para crear un gremio es configurable, y conviene que dependa de los resets del personaje.

## Cuánto tarda en llenarse
Con los puntos por nivel del 1.02i y sin borrar los puntos en cada reset:

| | Puntos por reset (nivel 1 a 400) | Un atributo en 64.000 | Todos en 64.000 |
|---|---|---|---|
| Dark Wizard, Dark Knight, Elfa | 1.995 | 32 resets | 128 |
| Magic Gladiator | 2.793 | 23 | 92 |
| Dark Lord, con mando | 2.793 | 23 | 115 |

## Lo que choca con el cliente
**La vida viaja en dos bytes: el cliente no puede mostrar más de 65.535** (`PMSG_REFILL`, `0x4d3510`). La vida sale de la vitalidad, con los valores originales:

| | Vida por punto | Con 64.000 de vitalidad | Pasa el límite con |
|---|---|---|---|
| Dark Wizard, Elfa | 2 | unos 128.000 | 32.700 |
| Dark Knight, Magic Gladiator, Dark Lord | 3 | unos 192.000 | 21.800 |

Los puntos en sí entran: 64.000 es menos que 65.535. El maná tiene el mismo problema con la energía, en las clases que reciben 2 por punto.

| Opción | Se gana | Cuesta |
|---|---|---|
| **A. Bajar la vida por punto** para que 64.000 dé menos de 65.535 | El número que se ve es el real | Todos tienen menos vida desde el principio |
| **B. Que rinda menos a medida que sube:** los primeros puntos como hoy, y los de arriba, menos | Igual que el 1.02i al principio, y nunca se pasa | Una regla más para explicar |
| **C. Vida real sin límite, y el cliente muestra 65.535 como mucho** | No cambia ninguna cuenta | La barra queda llena hasta que la vida baja de 65.535 |

**La velocidad también se dispara:** un Dark Knight con 64.000 de agilidad tendría 4.266 (`ObjCalCharacter.cpp:144`). Necesita su propio tope.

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
2. Nivel necesario, costo y máximo de resets.
3. Qué se hace con la vida: A, B o C.
4. Cómo se pide: comando, NPC, o los dos.

## Dónde queda
- `characters.reset_count`, en el borrador de la base.
- Lo demás, en archivos que se cambian con `reload`. El tope también.
- El tope lo controla **un solo lugar** del juego, por el que pasan el botón, los comandos y cualquier premio.
