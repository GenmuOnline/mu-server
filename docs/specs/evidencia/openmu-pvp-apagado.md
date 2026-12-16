# OpenMU: qué pasa con el PvP apagado

2026-12-16, sobre OpenMU `7dd03ea`. Pedido por el usuario, para revisarlo.

**Es así: apagar el PvP de un servidor no impide pegarle a otro jugador en un mapa común.** Leído en el código y confirmado por una prueba del propio OpenMU. No se vio jugando.

## La regla
Es la única en todo el proyecto que mira esa opción (`src/GameLogic/Player.cs:867`), en `AttackByAsync`, el método que recibe cada golpe contra un jugador:

```csharp
if (!this.GameContext.PvpEnabled && this.CurrentMap?.Definition.BattleZone == null &&
    this.CurrentMiniGame?.AllowPlayerKilling is false)
{
    return null;
}
```

Fuera de un evento, `CurrentMiniGame` es nulo, y en C# `null is false` da falso. La condición no se cumple y el golpe sigue.

| Con el PvP apagado, el que recibe está en… | ¿Frena el golpe? | ¿Está bien? |
|---|---|---|
| Un mapa común | **No** | No: es lo que la opción promete |
| Blood Castle, Devil Square | Sí, **y también los de los monstruos**: la regla no mira quién pega, y los monstruos usan el mismo método (`Monster.cs:121`) | No |
| Chaos Castle, Illusion Temple | No | Sí: ahí se pelea |
| Una arena (`BattleZone`) | No | Sí |

Hay otro lugar que puede frenar un golpe, `IPlayerAttackRestrictionPlugIn`, pero solo lo usa el asedio, para compañeros del mismo bando.

## La confirmación
`CastleSiegeFriendlyFireTests.AttackOnAnOpposingSideIsNotPreventedAsync` pega en un servidor con `PvpEnabled` en falso (el valor de `GameContext`, que la prueba no cambia), en un mapa sin arena y fuera de un evento, y **exige que haya daño**. El conjunto de pruebas de `7dd03ea` [pasó en su servidor](https://github.com/MUnique/OpenMU/actions/runs/49628626943).

**Límite:** esa prueba es del asedio, donde pelear es lo correcto. Sirve porque la regla no distingue el asedio de un mapa común.

**Segunda lectura:** [Astra](../consultas/revision-de-openmu-astra.md) llegó a lo mismo por su cuenta, siguiendo el golpe normal, la habilidad y la mascota.

**Sin hacer:** una prueba propia en un mapa común, o verlo con dos clientes. No encontré que lo tengan informado.

## Qué se hace acá
La regla mira a los dos. Si los dos son jugadores, o mascotas de jugadores, y el mapa no permite pelear, no hay daño. Los monstruos siempre pueden pegar. Pruebas que tiene que pasar:

| Subservidor | Mapa | Quién pega a quién | Daño |
|---|---|---|---|
| sin PvP | común | jugador a jugador | no |
| sin PvP | común | mascota o invocación de un jugador a otro jugador | no |
| sin PvP | común | monstruo a jugador, y jugador a monstruo | sí |
| sin PvP | Blood Castle, Devil Square | monstruo a jugador | sí |
| sin PvP | Chaos Castle, asedio | jugador a jugador | sí |
| con PvP | común | jugador a jugador | sí |
