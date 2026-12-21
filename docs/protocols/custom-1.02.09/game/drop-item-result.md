# DropItemResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/drop-item-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 23` |
| Estado | comprobado |
| Se manda cuando | El servidor resuelve un pedido de tirar un ítem. |
| Qué provoca | El resultado 1 retira el ítem del inventario; 0 rechaza el pedido. |
| Evidencia | `GameServer 0x4191b0`, `main.exe 0x4d10d0` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `result` |  |
| 4 | u8 | `slot` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde los campos de la respuesta.`:

```text
C1 05 23 01 0C
```
