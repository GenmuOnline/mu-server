# CloseResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/close-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 F1 02` |
| Estado | deducido |
| Se manda cuando | Pasaron cinco segundos desde que el jugador pidió salir. |
| Qué provoca | El cliente completa la salida indicada por el resultado. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `gObjCloseSet` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `result` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-exit-result-f102.hex`:

```text
C1 05 F1 02 00
```
