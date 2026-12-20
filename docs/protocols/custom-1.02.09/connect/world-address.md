# WorldAddress

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/connect/world-address.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 F4 03` |
| Estado | comprobado |
| Se manda cuando | El jugador eligió un mundo que se puede elegir. |
| Qué provoca | El cliente se desconecta y se conecta a esa dirección. |
| Evidencia | `docs/specs/evidencia/connectserver.md`, `docs/specs/evidencia/connectserver-wire.json` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | text | `host` | 16 bytes, con un cero al final, ASCII |
| 20 | u16-le | `port` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/connectserver/server-world-address.hex`:

```text
C1 16 F4 03 31 39 32 2E 30 2E 32 2E 31 30 00 00 00 00 00 00 5D DA
```
