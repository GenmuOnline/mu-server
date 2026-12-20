# LauncherAccepted

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/connect/launcher-accepted.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 02` |
| Estado | comprobado |
| Se manda cuando | El servidor acepta la versión del lanzador que mandó el cliente. |
| Qué provoca | El cliente sigue y pide la lista de mundos. |
| Evidencia | `docs/specs/evidencia/connectserver.md`, `docs/specs/evidencia/connectserver-wire.json` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | const |  | siempre 0 |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/connectserver/server-launcher-accepted.hex`:

```text
C1 04 02 00
```
