# UseItem

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/use-item.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 26` |
| Estado | comprobado |
| Se manda cuando | El jugador usa un ítem de su inventario. |
| Qué provoca | El servidor aplica el ítem de la casilla y gasta una unidad. `target` es la casilla de destino de los ítems que se aplican sobre otro. Las pociones lo ignoran, pero el original rechaza el pedido si coincide con `slot`. |
| Evidencia | `docs/specs/evidencia/etapa-4.md P11`, `GameServer protocol.cpp CGUseItemRecv` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `slot` |  |
| 4 | u8 | `target` |  |
| 5 | u8 | `use_kind` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-use-item-26.hex`:

```text
C1 06 26 2A 00 00
```
