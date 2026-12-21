# PickUpItem

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/pick-up-item.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 22` |
| Estado | comprobado |
| Se manda cuando | El jugador pide levantar un ítem visible. |
| Qué provoca | El servidor identifica el ítem por su índice de piso y responde con el resultado. |
| Evidencia | `GameServer 0x418740`, `MuRet FloorItems.cpp WritePickUp` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u16-be | `index` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde los campos del pedido, antes del cifrado.`:

```text
C1 05 22 01 23
```
