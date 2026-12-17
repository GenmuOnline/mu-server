# CreateCharacterResult

> Generado por `protocol-gen` desde `protocols/webzen-1.02i/game/create-character-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 F3 01` |
| Estado | deducido |
| Se manda cuando | El servidor evaluó el pedido de crear un personaje. |
| Qué provoca | Con 1 el cliente dibuja al personaje. Con 0 muestra un rechazo y con 2 avisa que no hay lugar. MyDll inserta nivel y clase antes de los 24 bytes del equipo y deja un cero al final. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x4c2290`, `EmaNLJN/MyDLL-Research@56a39acd clean-mydll/src/game/account/character_packets.cpp:94-108,125-143`, `static/original/asm/0x100096df.asm:49-103`, `static/original/asm/0x10005778.asm:24-52` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `result` |  |
| 5 | text | `name` | 10 bytes, con ceros hasta completar, codificación del servidor |
| 15 | u8 | `slot` |  |
| 16 | u16-le | `level` |  |
| 18 | u8 | `class` |  |
| 19 | bytes | `equipment` | 24 bytes sin interpretar |
| 43 | hole |  | 1 bytes sin leer, en cero al escribir |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo armado con la forma de MyDll, deducido`:

```text
C1 2C F3 01 01 54 65 73 74 65 72 00 00 00 00 00 01 00 20 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```
