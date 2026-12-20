# CreateCharacter

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/create-character.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 F3 01` |
| Estado | deducido |
| Se manda cuando | El jugador pide crear un personaje. |
| Qué provoca | El servidor valida el nombre y la clase y responde con CreateCharacterResult. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x63d990` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | text | `name` | 10 bytes, con ceros hasta completar, codificación del servidor |
| 14 | nibble-high | `class` | el número va en los 4 bits de arriba |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-char-create-f301.hex`:

```text
C1 0F F3 01 54 65 73 74 65 72 00 00 00 00 10
```
