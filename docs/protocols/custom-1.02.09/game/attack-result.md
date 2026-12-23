# AttackResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/attack-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 D7` |
| Estado | deducido |
| Se manda cuando | Un golpe admitido se resolvió, acierte o no. |
| Qué provoca | El cliente muestra el daño sobre el objeto indicado. Tipo 0 normal, 1 defensa anulada, 2 excelente, 3 crítico y 4 fallo, que viaja con daño 0. |
| Evidencia | `docs/specs/evidencia/etapa-4.md` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u16-be | `key` |  |
| 5 | u16-be | `damage` |  |
| 7 | u8 | `kind` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-attack-result-d7.hex`:

```text
C1 08 D7 12 C0 00 01 00
```

## Ejemplo 2

Bytes sin cifrar, de `tests/fixtures/gameserver/server-attack-missed-d7.hex`:

```text
C1 08 D7 12 C0 00 00 04
```
