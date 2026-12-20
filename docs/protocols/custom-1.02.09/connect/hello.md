# Hello

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/connect/hello.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 00` |
| Estado | comprobado |
| Se manda cuando | Apenas el cliente se conecta, antes de que diga nada. |
| Qué provoca | El cliente sabe que el servidor de entrada lo atiende y manda la versión del lanzador. |
| Evidencia | `docs/specs/evidencia/connectserver.md`, `docs/specs/evidencia/connectserver-wire.json` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | const |  | siempre 1 |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/connectserver/server-hello.hex`:

```text
C1 04 00 01
```
