# GroundItemsDisappear

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/ground-items-disappear.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C2 21` |
| Estado | comprobado |
| Se manda cuando | Uno o más objetos salen del piso o de la vista. |
| Qué provoca | El cliente retira los objetos identificados por sus claves de piso. |
| Evidencia | `main.exe 0x4e3849`, `MuRet FloorItems.cpp ReadFloorItemsDelete` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `count` |  |
| 5 | list | `items` | cuenta en `count`, 2 bytes por entrada |
| cada entrada, 0 | u16-be | `key` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde los campos que lee el cliente.`:

```text
C2 00 07 21 01 01 23
```
