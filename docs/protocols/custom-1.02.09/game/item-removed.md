# ItemRemoved

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/item-removed.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 28` |
| Estado | deducido |
| Se manda cuando | Un ítem del inventario desaparece, por ejemplo al gastar la última unidad. Con la casilla 0xFF y la marca 1, un pergamino que no sirve al personaje por clase, duplicado, lista llena o conversión fallida. |
| Qué provoca | El cliente vacía la casilla. La casilla 0xFF no vacía ninguna y solo libera la espera del uso. |
| Evidencia | `GameServer protocol.cpp GCInventoryItemDeleteSend y CGUseItemRecv` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `slot` |  |
| 4 | u8 | `flag` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde el emisor del GameServer; no es una captura.`:

```text
C1 05 28 2A 01
```
