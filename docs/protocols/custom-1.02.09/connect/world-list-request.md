# WorldListRequest

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/connect/world-list-request.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 F4 02` |
| Estado | comprobado |
| Se manda cuando | El cliente quiere mostrar los mundos que puede elegir. |
| Qué provoca | El servidor contesta `WorldList`. |
| Evidencia | `docs/specs/evidencia/connectserver.md`, `docs/specs/evidencia/connectserver-wire.json` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/connectserver/client-world-list.hex`:

```text
C1 04 F4 02
```
