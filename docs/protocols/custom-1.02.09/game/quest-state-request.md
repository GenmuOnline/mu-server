# QuestStateRequest

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/quest-state-request.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 A0` |
| Estado | comprobado |
| Se manda cuando | El cliente pide el estado de sus misiones al entrar al mundo. |
| Qué provoca | El servidor contesta con QuestState. |
| Evidencia | `docs/specs/evidencia/gameserver.md` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-quest-request-a0.hex`:

```text
C1 03 A0
```
