# CharacterListRequest

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/character-list-request.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 F3 00` |
| Estado | comprobado |
| Se manda cuando | El ingreso fue aceptado y el cliente muestra la selección de personaje. |
| Qué provoca | El servidor contesta `CharacterList`. |
| Evidencia | `docs/specs/evidencia/gameserver.md` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-char-list-request-f300.hex`:

```text
C1 04 F3 00
```
