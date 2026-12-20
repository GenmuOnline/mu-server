# Login

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/login.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 F1 01` |
| Estado | comprobado |
| Se manda cuando | El jugador escribió su cuenta y su contraseña. |
| Qué provoca | El servidor comprueba la cuenta y contesta `LoginResult`. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x641bf0` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | secret | `account` | 10 bytes con XOR `FC CF AB` desde el primero; el texto nunca se escribe, ASCII |
| 14 | secret | `password` | 10 bytes con XOR `FC CF AB` desde el primero; el texto nunca se escribe, codificación del servidor |
| 24 | u32-le | `tick` |  |
| 28 | text | `version` | 5 bytes, con ceros hasta completar, ASCII |
| 33 | text | `serial` | 16 bytes, con ceros hasta completar, ASCII |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-login-f101.hex`:

```text
C1 31 F1 01 88 AA D8 88 CF AB FC CF AB FC 88 AA D8 88 CF AB FC CF AB FC 81 60 00 01 31 30 32 30 39 4D 55 4C 4F 52 44 53 56 45 52 53 41 4F 31 30 32
```
