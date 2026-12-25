# SummonsAppear

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/summons-appear.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C2 1F` |
| Estado | deducido |
| Se manda cuando | Una o más invocaciones entran en la vista del jugador. |
| Qué provoca | El cliente dibuja cada invocación con un registro de 24 bytes que lleva el nombre de su dueño en +0x0D. El bit 15 de `key` marca una invocación que acaba de llegar. El GameServer original arma 22 bytes por registro; el cliente lee 24. |
| Evidencia | `docs/specs/evidencia/etapa-4.md P41`, `MuRet Protocol/Actors/Viewport.cpp:169-193 (lector de 0x4ca0b0)`, `GameServer user.cpp:10697-10733` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `count` |  |
| 5 | list | `summons` | cuenta en `count`, 24 bytes por entrada |
| cada entrada, 0 | u16-be | `key` |  |
| cada entrada, 2 | u16-be | `class` |  |
| cada entrada, 4 | u32-le | `effects` |  |
| cada entrada, 8 | u8 | `x` |  |
| cada entrada, 9 | u8 | `y` |  |
| cada entrada, 10 | u8 | `target_x` |  |
| cada entrada, 11 | u8 | `target_y` |  |
| cada entrada, 12 | u8 | `facing_and_pk` |  |
| cada entrada, 13 | text | `owner` | 10 bytes, con ceros hasta completar, codificación del servidor |
| cada entrada, 23 | hole |  | 1 bytes sin leer, en cero al escribir |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo lógico armado a mano. Sin captura.`:

```text
C2 00 1D 1F 01 92 C0 00 1A 00 00 00 00 63 65 63 65 20 54 65 73 74 65 72 00 00 00 00 00
```
