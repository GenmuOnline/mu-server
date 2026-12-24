# LevelUp

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/level-up.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 F3 05` |
| Estado | deducido |
| Se manda cuando | El personaje sube un nivel, antes del aviso de experiencia de la misma baja. |
| Qué provoca | El cliente muestra el nivel, los puntos libres y los máximos nuevos, y recalcula la meta de la barra de experiencia. |
| Evidencia | `docs/specs/evidencia/etapa-4.md (P13, F52, F56)`, `GameServer 1.02i protocol.cpp, GCLevelUpMsgSend; gs_protocol.h, PMSG_LEVELUP` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u16-le | `level` |  |
| 6 | u16-le | `points_to_assign` |  |
| 8 | u16-le | `max_life` |  |
| 10 | u16-le | `max_mana` |  |
| 12 | u16-le | `max_ability_points` |  |
| 14 | u16-le | `added_points` |  |
| 16 | u16-le | `max_added_points` |  |

## Ejemplo 1

Bytes sin cifrar, de `ejemplo construido a partir de PMSG_LEVELUP`:

```text
C1 12 F3 05 02 00 05 00 70 00 14 00 19 00 00 00 00 00
```
