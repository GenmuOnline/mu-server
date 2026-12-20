# QuestState

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/quest-state.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 A0` |
| Estado | comprobado |
| Se manda cuando | El cliente pidió el estado de sus misiones. |
| Qué provoca | En esta etapa el servidor envía cero y ningún byte de estado. La captura tiene un índice de 3 y ningún byte de estado. |
| Evidencia | `docs/specs/evidencia/gameserver.md` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `count` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-quest-state-a0.hex`:

```text
C1 04 A0 03
```

## Ejemplo 2

Bytes sin cifrar, de `Respuesta sin misiones de esta etapa`:

```text
C1 04 A0 00
```
