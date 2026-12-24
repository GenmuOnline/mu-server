# SkillAttack

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/skill-attack.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 19` |
| Estado | deducido |
| Se manda cuando | El jugador usa una habilidad sobre un blanco. El cliente arma 19 y la capa lo manda como A5. |
| Qué provoca | El servidor comprueba blanco, habilidad, velocidad y recursos antes de cobrar y resolver. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P19`, `GameServer 1.02i, CGMagicAttack (protocol.cpp)` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `skill` |  |
| 4 | u16-be | `target` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo lógico armado a mano, antes del cifrado. Sin captura.`:

```text
C1 06 19 11 02 B4
```
