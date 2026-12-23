# ItemDurability

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/item-durability.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 2A` |
| Estado | comprobado |
| Se manda cuando | Cambia la durabilidad o la cantidad de una pieza del personaje. |
| Qué provoca | El cliente actualiza el byte de durabilidad del lugar absoluto indicado. La marca vale 1 en las capturas de consumo y 0 en desgaste y reparación. |
| Evidencia | `tests/fixtures/gameserver/server-item-durability-2a.hex`, `tests/fixtures/gameserver/server-item-consumed-first-2a.hex`, `GameServer integrado 7253ea15 protocol.cpp GCItemDurSend` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `slot` |  |
| 4 | u8 | `durability` |  |
| 5 | u8 | `flag` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-item-durability-2a.hex`:

```text
C1 06 2A 0A 32 00
```

## Ejemplo 2

Bytes sin cifrar, de `tests/fixtures/gameserver/server-item-consumed-first-2a.hex`:

```text
C1 06 2A 2A FE 01
```
