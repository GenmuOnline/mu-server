# Walk

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/walk.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Código | escrito a mano; el archivo da la página y los ejemplos |
| Cabecera y código | `C1 D3` |
| Estado | comprobado |
| Se manda cuando | El jugador hace clic en una celda, o el cliente quiere girar. |
| Qué provoca | Si el camino es posible, el personaje se mueve y todos los que lo ven reciben `Moved`. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x56acd0` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `from_x` |  |
| 4 | u8 | `from_y` |  |
| 5 | u8 | `facing_and_step_count` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-walk-d3.hex`:

```text
C1 07 D3 8D 49 12 11
```

## Ejemplo 2

Bytes sin cifrar, de `A3 of the capture, after the XOR32 and the layer`:

```text
C1 08 D3 B6 73 73 76 70
```
