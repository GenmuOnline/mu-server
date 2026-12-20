# BuyItem

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/buy-item.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 32` |
| Estado | comprobado |
| Se manda cuando | El jugador solicita comprar una entrada de la tienda abierta. |
| Qué provoca | La posición indica la celda superior izquierda de la entrada; el pedido no contiene precio ni cantidad. |
| Evidencia | `GameServer protocol.cpp:3055-3145`, `MuRet Client/src/game/Protocol/Npc/NpcWindows.cpp:96-122` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `slot` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde los campos observados, antes del cifrado.`:

```text
C1 04 32 08
```
