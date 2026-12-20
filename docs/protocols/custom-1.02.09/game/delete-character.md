# DeleteCharacter

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/delete-character.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 F3 02` |
| Estado | deducido |
| Se manda cuando | El jugador pide borrar al personaje elegido. |
| Qué provoca | El servidor comprueba el código personal de la cuenta y responde con DeleteCharacterResult. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x643740` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | text | `name` | 10 bytes, con ceros hasta completar, codificación del servidor |
| 14 | secret | `personal_code` | 10 bytes con ceros hasta completar, sin XOR de campo; el texto nunca se registra, codificación del servidor |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-char-delete-f302.hex`:

```text
C1 18 F3 02 54 65 73 74 65 72 00 00 00 00 31 31 31 31 31 31 31 00 00 00
```
