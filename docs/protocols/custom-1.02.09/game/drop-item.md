# DropItem

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/drop-item.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 23` |
| Estado | comprobado |
| Se manda cuando | El jugador pide tirar un ítem. |
| Qué provoca | El servidor comprueba el origen y la celda, y responde con DropItemResult. |
| Evidencia | `GameServer 0x4191b0`, `MuRet FloorItems.cpp WriteDrop` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `x` |  |
| 4 | u8 | `y` |  |
| 5 | u8 | `slot` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde los campos del pedido, antes del cifrado.`:

```text
C1 06 23 8D 49 0C
```
