# GroundItemsAppear

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/ground-items-appear.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C2 20` |
| Estado | comprobado |
| Se manda cuando | Uno o más objetos aparecen en la vista del jugador. |
| Qué provoca | El cliente coloca cada ítem en su celda usando la clave de piso. El bit alto de la clave indica una caída recién creada; queda apagado al entrar en vista un ítem existente. |
| Evidencia | `main.exe 0x4d0ba0`, `MuRet FloorItems.cpp ReadFloorItemsCreate`, `MuRet Protocol/Items/FloorItems.h:28-29` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `count` |  |
| 5 | list | `items` | cuenta en `count`, 11 bytes por entrada |
| cada entrada, 0 | u16-be | `key` |  |
| cada entrada, 2 | u8 | `x` |  |
| cada entrada, 3 | u8 | `y` |  |
| cada entrada, 4 | bytes | `item` | 7 bytes sin interpretar |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde los campos que lee el cliente.`:

```text
C2 00 10 20 01 01 23 8D 49 21 0B 2C 00 00 70 00
```
