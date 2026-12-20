# LauncherVersion

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/connect/launcher-version.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 05` |
| Estado | comprobado |
| Se manda cuando | El cliente dice qué versión del lanzador es, después del saludo. |
| Qué provoca | Si es la que acepta el servidor, contesta `LauncherAccepted`; si no, cierra la conexión. |
| Evidencia | `docs/specs/evidencia/connectserver.md`, `docs/specs/evidencia/connectserver-wire.json` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `major` |  |
| 4 | u8 | `minor` |  |
| 5 | u8 | `patch` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/connectserver/client-launcher-0.97.02.hex`:

```text
C1 06 05 00 61 02
```
