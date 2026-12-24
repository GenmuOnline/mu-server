# AddStatPointResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/add-stat-point-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 F3 06` |
| Estado | deducido |
| Se manda cuando | El servidor resuelve un pedido de repartir un punto. |
| Qué provoca | Con result 0x10 más el tipo el cliente suma el punto al atributo y toma los máximos. Medido en la captura: fuerza y agilidad (0x10 y 0x11) con el AG máximo. Deducido y sin medir: vitalidad y energía (0x12 y 0x13), que traen en max_vitality_or_energy la vida o el maná máximos sin contar el equipo (los totales van antes en 26 FE y 27 FE); mando (0x14), con max_vitality_or_energy en 0; y el rechazo, que manda result 0 con los máximos en 0. El byte 5 es relleno y sale en 0. |
| Evidencia | `docs/specs/evidencia/etapa-4.md P15 y F54`, `tests/fixtures/gameserver/server-add-stat-point-strength-f306.hex`, `tests/fixtures/gameserver/server-add-stat-point-agility-f306.hex`, `OpenMU CharacterStatIncreaseResponse como referencia del campo de vida o maná` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `result` |  |
| 5 | hole |  | 1 bytes sin leer, en cero al escribir |
| 6 | u16-le | `max_vitality_or_energy` |  |
| 8 | u16-le | `max_ag` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-add-stat-point-strength-f306.hex`:

```text
C1 0A F3 06 10 00 00 00 53 45
```

## Ejemplo 2

Bytes sin cifrar, de `tests/fixtures/gameserver/server-add-stat-point-agility-f306.hex`:

```text
C1 0A F3 06 11 00 00 00 52 45
```
