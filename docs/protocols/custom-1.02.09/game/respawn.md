# Respawn

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/respawn.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 F3 04` |
| Estado | deducido |
| Se manda cuando | El personaje muerto reaparece. |
| Qué provoca | El cliente revive al personaje en la celda indicada y reemplaza vida, maná, AG, experiencia y Zen. |
| Evidencia | `docs/specs/evidencia/etapa-4.md (P08)`, `GameServer 1.02i gs_protocol.h:884 y user.cpp (envío tras DieRegen)` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `x` |  |
| 5 | u8 | `y` |  |
| 6 | u8 | `map` |  |
| 7 | u8 | `facing` |  |
| 8 | u16-le | `life` |  |
| 10 | u16-le | `mana` |  |
| 12 | u16-le | `ability_points` |  |
| 14 | const |  | siempre 0 |
| 15 | const |  | siempre 0 |
| 16 | u32-le | `experience` |  |
| 20 | u32-le | `zen` |  |

## Ejemplo 1

Bytes sin cifrar, de `ejemplo construido a partir de gs_protocol.h:884`:

```text
C3 18 F3 04 8C 7E 00 03 3C 00 1E 00 14 00 00 00 A0 86 01 00 AC 26 00 00
```
