# EquipmentShown

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/equipment-shown.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 25` |
| Estado | comprobado |
| Se manda cuando | Cambió un lugar de equipo de un personaje que está a la vista. |
| Qué provoca | Actualiza esa pieza en la apariencia del personaje. El byte 1 del ítem lleva el lugar en el nibble alto y el nivel comprimido en el bajo. |
| Evidencia | `docs/specs/evidencia/movimiento-de-items.md`, `main.exe 0x4c8380`, `GameServer 0x41b3e0`, `MyDLL 0x1000a537` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u16-be | `key` |  |
| 5 | bytes | `item` | 7 bytes sin interpretar |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo de la mano izquierda vacía, con una clave ficticia`:

```text
C1 0C 25 12 34 FF 10 00 FF 00 FF 00
```
