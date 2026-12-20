# BuyItemResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/buy-item-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 32` |
| Estado | comprobado |
| Se manda cuando | El servidor resuelve una compra. |
| Qué provoca | El resultado es la posición nueva del inventario o FF si se rechazó; siguen siete bytes del ítem, o ceros al rechazar. |
| Evidencia | `GameServer protocol.cpp:3055-3145`, `MuRet Client/src/game/Protocol/Npc/In/NpcReplies.cpp` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `result` |  |
| 4 | bytes | `item` | 7 bytes sin interpretar |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde el resultado de compra observado.`:

```text
C1 0B 32 0C 21 0B 2C 00 00 70 00
```

## Ejemplo 2

Bytes sin cifrar, de `Ejemplo construido de rechazo con el ítem en cero.`:

```text
C1 0B 32 FF 00 00 00 00 00 00 00
```
