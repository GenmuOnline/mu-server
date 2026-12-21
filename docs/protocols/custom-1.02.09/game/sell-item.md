# SellItem

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/sell-item.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 33` |
| Estado | comprobado |
| Se manda cuando | El jugador solicita vender un ítem del inventario. |
| Qué provoca | La posición identifica el ítem ofrecido; el pedido no contiene precio ni cantidad. |
| Evidencia | `GameServer protocol.cpp:3323-3430`, `MuRet Client/src/game/Protocol/Npc/NpcWindows.cpp:182-190` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `slot` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde los campos observados, antes del cifrado.`:

```text
C1 04 33 0C
```
