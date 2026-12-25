# AreaSkillShown

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/area-skill-shown.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 1E` |
| Estado | comprobado |
| Se manda cuando | Un jugador a la vista anunció una habilidad de área. También lo recibe quien la anuncia. |
| Qué provoca | El cliente muestra la animación sobre la celda. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P22`, `tests/fixtures/gameserver/server-area-skill-shown-1e.hex`, `main.exe 0x4ce000` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `skill` |  |
| 4 | u16-be | `source` |  |
| 6 | u8 | `x` |  |
| 7 | u8 | `y` |  |
| 8 | u8 | `heading` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-area-skill-shown-1e.hex`:

```text
C1 09 1E 29 12 C0 E1 33 43
```
