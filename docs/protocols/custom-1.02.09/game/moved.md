# Moved

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/moved.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 D3` |
| Estado | comprobado |
| Se manda cuando | Un personaje de la vista terminó de caminar o giró; al que caminó se lo manda por cada pedido. |
| Qué provoca | El cliente lleva a ese personaje a la celda final y lo gira. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x4c6790` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u16-be | `key` |  |
| 5 | u8 | `x` |  |
| 6 | u8 | `y` |  |
| 7 | nibble-high | `facing` | el número va en los 4 bits de arriba |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-walk-d3.hex`:

```text
C1 08 D3 12 C0 8D 47 10
```
