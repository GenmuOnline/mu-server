# SelectCharacter

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/select-character.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 F3 03` |
| Estado | comprobado |
| Se manda cuando | El jugador eligió un personaje para entrar al mundo. |
| Qué provoca | El servidor lo pone en el mundo y contesta `EnterWorld`. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x636290` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | text | `name` | 10 bytes, con ceros hasta completar, codificación del servidor |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-enter-f303.hex`:

```text
C1 0E F3 03 54 65 73 74 65 72 00 00 00 00
```
