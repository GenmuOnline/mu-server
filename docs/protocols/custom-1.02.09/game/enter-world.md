# EnterWorld

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/enter-world.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 F3 03` |
| Estado | comprobado |
| Se manda cuando | El servidor puso al personaje elegido en el mundo. |
| Qué provoca | El cliente pasa a la escena del juego, con el personaje en esa celda y con esos números. 0x08 muestra la marca de GM en el propio cliente. El lector también acepta 0x20 para la marca. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x4c3940`, `docs/specs/evidencia/marca-de-gm.md` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `x` |  |
| 5 | u8 | `y` |  |
| 6 | u8 | `map` |  |
| 7 | u8 | `direction` |  |
| 8 | u32-le | `experience` |  |
| 12 | u32-le | `next_level_experience` |  |
| 16 | u16-le | `points_to_assign` |  |
| 18 | u16-le | `strength` |  |
| 20 | u16-le | `agility` |  |
| 22 | u16-le | `vitality` |  |
| 24 | u16-le | `energy` |  |
| 26 | u16-le | `life` |  |
| 28 | u16-le | `max_life` |  |
| 30 | u16-le | `mana` |  |
| 32 | u16-le | `max_mana` |  |
| 34 | u16-le | `bp` |  |
| 36 | u16-le | `max_bp` |  |
| 38 | hole |  | 2 bytes sin leer, en cero al escribir |
| 40 | u32-le | `zen` |  |
| 44 | u8 | `pk_level` |  |
| 45 | u8 | `control_code` |  |
| 46 | u16-le | `added_points` |  |
| 48 | u16-le | `max_added_points` |  |
| 50 | u16-le | `leadership` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-enter-result-f303.hex`:

```text
C1 34 F3 03 8D 4A 00 00 38 36 8E 26 68 AB 1A 27 DC 59 BD 3E FC 2C 7C 27 12 27 5D 12 9B 79 DB 0F 75 29 A9 22 52 45 00 00 F2 B7 27 00 02 00 46 0C 62 00 00 00
```
