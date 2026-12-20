# NpcsAppear

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/npcs-appear.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C2 13` |
| Estado | deducido |
| Se manda cuando | NPC estacionarios entran en la vista. |
| Qué provoca | El cliente dibuja los actores con registros de 16 bytes. |
| Evidencia | `docs/specs/evidencia/gameserver-wire.json:27,41,49`, `MuRet Protocol/Actors/Viewport.cpp:143-165` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `count` |  |
| 5 | list | `npcs` | cuenta en `count`, 16 bytes por entrada |
| cada entrada, 0 | u16-be | `key` |  |
| cada entrada, 2 | u16-be | `class` |  |
| cada entrada, 4 | u32-le | `effects` |  |
| cada entrada, 8 | u8 | `x` |  |
| cada entrada, 9 | u8 | `y` |  |
| cada entrada, 10 | u8 | `target_x` |  |
| cada entrada, 11 | u8 | `target_y` |  |
| cada entrada, 12 | u8 | `facing` |  |
| cada entrada, 13 | hole |  | 3 bytes sin leer, en cero al escribir |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a partir del formato documentado.`:

```text
C2 00 15 13 01 00 01 00 FB 00 00 00 00 74 8D 74 8D 30 00 00 00
```
