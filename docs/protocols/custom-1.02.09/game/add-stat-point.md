# AddStatPoint

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/add-stat-point.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 F3 06` |
| Estado | comprobado |
| Se manda cuando | El jugador pide repartir un punto libre con el botón de un atributo. |
| Qué provoca | El servidor descuenta el punto, sube el atributo y contesta con AddStatPointResult. Los tipos 0 a 3 son fuerza, agilidad, vitalidad y energía; el 4 es mando y solo lo admiten las clases que lo tienen (el Dark Lord). Cualquier otro tipo se rechaza sin gastar. En las capturas solo aparecen fuerza y agilidad; vitalidad, energía y mando son deducidos. |
| Evidencia | `docs/specs/evidencia/etapa-4.md P14 y F54`, `tests/fixtures/gameserver/client-add-stat-point-strength-f306.hex`, `tests/fixtures/gameserver/client-add-stat-point-agility-f306.hex` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `stat` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-add-stat-point-strength-f306.hex`:

```text
C1 05 F3 06 00
```

## Ejemplo 2

Bytes sin cifrar, de `tests/fixtures/gameserver/client-add-stat-point-agility-f306.hex`:

```text
C1 05 F3 06 01
```
