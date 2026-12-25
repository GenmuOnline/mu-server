# SkillCancelled

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/skill-cancelled.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 1B` |
| Estado | deducido |
| Se manda cuando | Termina una habilidad que duraba sobre un jugador. Lo reciben ese jugador y quienes lo ven. La guardia del escudo (número 18) no se anuncia. |
| Qué provoca | El cliente apaga el efecto de esa habilidad en el jugador indicado. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P39`, `GameServer 1.02i, GCMagicCancelSend (protocol.cpp:6939-6948)` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `skill` |  |
| 4 | u16-be | `key` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo lógico armado a mano. Sin captura.`:

```text
C1 06 1B 1C 12 C0
```
