# CreateCharacterResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/create-character-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 F3 01` |
| Estado | deducido |
| Se manda cuando | El servidor evaluó el pedido de crear un personaje. |
| Qué provoca | Con 1 el cliente dibuja al personaje. Con 0 muestra un rechazo y con 2 avisa que no hay lugar. MyDLL pone nivel 1 y la clase antes de los 24 bytes de equipo y deja un cero al final. Cada uno de los doce lugares lleva tipo y opciones del equipo inicial o FF FF si está vacío. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x4c2290`, `EmaNLJN/mu-server-repack-research-102i@7253ea15 gameserver/src/reconstructed/win32-vc6/DSProtocol.cpp:583-629`, `EmaNLJN/MyDLL-Research@56a39acd static/original/asm/0x100096df.asm:44-106`, `static/original/asm/0x1000bedb.asm:336-356`, `EmaNLJN/mu-server-repack-research-102i@7253ea15 dataserver/src/reconstructed/mfc-vc6/ds_handlers.cpp:854-886` |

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

Bytes sin cifrar, de `tests/fixtures/gameserver/server-char-create-result-f301.hex`:

```text
C1 2C F3 01 01 54 65 73 74 65 72 00 00 00 00 00 01 00 20 FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF 00
```
