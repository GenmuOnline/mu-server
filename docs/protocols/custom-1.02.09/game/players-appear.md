# PlayersAppear

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/players-appear.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C2 12` |
| Estado | deducido |
| Se manda cuando | Uno o más jugadores entran a la vista de otro. |
| Qué provoca | El cliente dibuja los jugadores con registros de 44 bytes. El bit 15 de la clave indica que el jugador acaba de llegar. El nibble bajo de class_and_state vale 0 en una aparición normal. El valor 1 ejecuta teleport. El nibble alto conserva la clase. El campo facing_and_pk conserva la dirección en su nibble alto y el grado en el bajo. El campo effects reúne las marcas activas en hexadecimal. La barrera usa 0100, la defensa de la elfa 0008, el daño 0004, la fortaleza 0010 y el aumento de crítico 0800. El bit 0x01000000 hace que el cliente dibuje la marca de GM. En el primer registro ocupa los bytes 29 a 32 del paquete, en orden 00 00 00 01. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `docs/specs/2026-12-19-aparicion-sin-teleport.md`, `main.exe 0x4c8860`, `MuRet e4b5ed16, Client/src/game/Protocol/Actors/Viewport.cpp:92-109 y Client/src/game/Skills/In/SkillReplies.cpp:812-876`, `docs/specs/evidencia/marca-de-gm.md`, `repack 7253ea15, user.cpp:10605-10606` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `count` |  |
| 5 | list | `players` | cuenta en `count`, 44 bytes por entrada |
| cada entrada, 0 | u16-be | `key` |  |
| cada entrada, 2 | u8 | `x` |  |
| cada entrada, 3 | u8 | `y` |  |
| cada entrada, 4 | u8 | `class_and_state` |  |
| cada entrada, 5 | bytes | `equipment` | 17 bytes sin interpretar |
| cada entrada, 22 | hole |  | 2 bytes sin leer, en cero al escribir |
| cada entrada, 24 | u32-le | `effects` |  |
| cada entrada, 28 | text | `name` | 10 bytes, con ceros hasta completar, codificación del servidor |
| cada entrada, 38 | u8 | `target_x` |  |
| cada entrada, 39 | u8 | `target_y` |  |
| cada entrada, 40 | u8 | `facing_and_pk` |  |
| cada entrada, 41 | hole |  | 3 bytes sin leer, en cero al escribir |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-viewport-create-12.hex`:

```text
C2 00 31 12 01 92 C0 8D 4A 21 10 F0 00 10 FD 03 9F C7 D8 01 00 00 F0 00 0F F0 00 00 00 00 00 00 00 54 65 73 74 65 72 00 00 00 00 8D 4A 10 00 00 00
```
