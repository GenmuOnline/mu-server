# AreaSkill

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/area-skill.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 1E` |
| Estado | comprobado |
| Se manda cuando | El jugador anuncia una habilidad de área sobre una celda. El cliente arma 1E y la capa lo manda como A6. |
| Qué provoca | El servidor comprueba habilidad, celda, velocidad y recursos, cobra una vez y lo muestra. En las que elige el servidor, además golpea. Solo se usan habilidad, celda y rumbo. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P21`, `tests/fixtures/gameserver/client-area-skill-1e.hex`, `main.exe 0x58c1b6, 0x562b36 y 0x582439` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `skill` |  |
| 4 | u8 | `x` |  |
| 5 | u8 | `y` |  |
| 6 | u8 | `heading` |  |
| 7 | u8 | `toward` |  |
| 8 | u8 | `back` |  |
| 9 | u16-be | `target` |  |
| 11 | u8 | `magic_key` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-area-skill-1e.hex`:

```text
C1 0C 1E 29 E1 33 43 00 00 FF FF 00
```
