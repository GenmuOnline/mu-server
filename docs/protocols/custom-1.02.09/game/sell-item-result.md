# SellItemResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/sell-item-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 33` |
| Estado | comprobado |
| Se manda cuando | El servidor resuelve una venta. |
| Qué provoca | El resultado es 1 si se vendió o 0 si se rechazó, seguido por el saldo de Zen en orden de byte menor primero. |
| Evidencia | `GameServer protocol.cpp:3323-3430`, `MuRet Client/src/game/Protocol/Npc/In/NpcReplies.cpp` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `result` |  |
| 4 | u32-le | `zen` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde el resultado de venta observado.`:

```text
C1 08 33 01 78 56 34 12
```

## Ejemplo 2

Bytes sin cifrar, de `Ejemplo construido de rechazo observado con saldo cero.`:

```text
C1 08 33 00 00 00 00 00
```
