# DeleteCharacterResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/delete-character-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 F3 02` |
| Estado | deducido |
| Se manda cuando | El servidor evaluó el pedido de borrar un personaje. |
| Qué provoca | Con 1 el cliente retira al personaje de la lista. Con 2 avisa que el código personal es incorrecto. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `CGPCharDel 0x417680` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `result` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-char-delete-result-f302.hex`:

```text
C1 05 F3 02 01
```
