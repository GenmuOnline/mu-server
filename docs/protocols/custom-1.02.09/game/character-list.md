# CharacterList

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/character-list.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 F3 00` |
| Estado | comprobado |
| Se manda cuando | El cliente pidió la lista con `CharacterListRequest`. |
| Qué provoca | El cliente dibuja a cada personaje en su lugar y habilita crear hasta la clase más alta. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x4c20a0` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u16-le | `highest_class` |  |
| 6 | u8 | `count` |  |
| 7 | list | `characters` | cuenta en `count`, 34 bytes por entrada |
| cada entrada, 0 | u8 | `slot` |  |
| cada entrada, 1 | text | `name` | 10 bytes, con ceros hasta completar, codificación del servidor |
| cada entrada, 11 | hole |  | 1 bytes sin leer, en cero al escribir |
| cada entrada, 12 | u16-le | `level` |  |
| cada entrada, 14 | u8 | `flags` |  |
| cada entrada, 15 | u8 | `class` |  |
| cada entrada, 16 | bytes | `equipment` | 17 bytes sin interpretar |
| cada entrada, 33 | u8 | `guild_status` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-char-list-f300.hex`:

```text
C1 29 F3 00 04 00 01 00 54 65 73 74 65 72 00 00 00 00 00 83 01 00 20 10 F0 00 10 FD 03 9F C7 D8 01 00 00 F0 00 0F F0 00 FF
```
