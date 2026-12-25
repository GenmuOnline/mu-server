# AreaSkillHits

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/area-skill-hits.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 10` |
| Estado | deducido |
| Se manda cuando | El efecto de una habilidad anunciada toca blancos. El cliente arma 10 y la capa lo manda como 1D. Puede mandar varias listas por anuncio, con hasta cinco blancos cada una. |
| Qué provoca | El servidor golpea a cada blanco que cumple las reglas de la habilidad. La celda y la tanda no se usan. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P23`, `main.exe 0x517a20` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `skill` |  |
| 4 | u8 | `x` |  |
| 5 | u8 | `y` |  |
| 6 | u8 | `batch` |  |
| 7 | u8 | `count` |  |
| 8 | list | `targets` | cuenta en `count`, 3 bytes por entrada |
| cada entrada, 0 | u16-be | `key` |  |
| cada entrada, 2 | u8 | `extra` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo lógico armado a mano, antes del cifrado. Sin captura.`:

```text
C1 0E 10 09 65 64 01 02 02 B4 00 02 B5 00
```
