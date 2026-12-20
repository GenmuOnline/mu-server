# ObjectsDisappear

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/objects-disappear.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 14` |
| Estado | comprobado |
| Se manda cuando | Uno o más objetos salen de la vista de un jugador. |
| Qué provoca | El cliente retira los objetos de la vista a partir de sus claves completas. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x4ca780` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `count` |  |
| 4 | list | `objects` | cuenta en `count`, 2 bytes por entrada |
| cada entrada, 0 | u16-be | `key` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-viewport-destroy-14.hex`:

```text
C1 06 14 01 02 EE
```
