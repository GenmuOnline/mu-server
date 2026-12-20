# SelectWorld

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/connect/select-world.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 F4 03` |
| Estado | comprobado |
| Se manda cuando | El jugador elige un mundo de la lista. |
| Qué provoca | Si el mundo se puede elegir, el servidor contesta `WorldAddress`; si no, no contesta. |
| Evidencia | `docs/specs/evidencia/connectserver.md`, `docs/specs/evidencia/connectserver-wire.json` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | world-code | `code` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/connectserver/client-select-world-0.hex`:

```text
C1 06 F4 03 00 00
```

## Ejemplo 2

Bytes sin cifrar, de `tests/fixtures/connectserver/client-select-world-99.hex`:

```text
C1 06 F4 03 63 00
```
