# MoveItemResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/move-item-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 24` |
| Estado | comprobado |
| Se manda cuando | El servidor resuelve un pedido de mover un ítem. |
| Qué provoca | El resultado 0 coloca el ítem en el lugar de destino del inventario. El resultado 255 devuelve el objeto del cursor al origen. |
| Evidencia | `docs/specs/evidencia/movimiento-de-items.md`, `main.exe 0x4d1400`, `GameServer 0x41a670`, `MyDLL 0x10009aee` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `result` |  |
| 4 | u8 | `slot` |  |
| 5 | bytes | `item` | 7 bytes sin interpretar |

## Ejemplo 1

Bytes sin cifrar, de `Confirmación de ejemplo de la prueba de MuRet, después de abrir C3`:

```text
C1 0C 24 00 03 21 0B 2C 00 00 70 00
```

## Ejemplo 2

Bytes sin cifrar, de `Rechazo con los bytes que el cliente ignora en cero`:

```text
C1 0C 24 FF 00 00 00 00 00 00 00 00
```
