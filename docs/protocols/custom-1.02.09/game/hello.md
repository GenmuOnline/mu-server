# Hello

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/hello.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 F1 00` |
| Estado | comprobado |
| Se manda cuando | Apenas el cliente se conecta al mundo, sin que haya mandado nada. |
| Qué provoca | Con el resultado 1 y la versión que espera, el cliente abre la ventana de la cuenta. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x4c1e20` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `result` |  |
| 5 | u16-be | `player_index` |  |
| 7 | text | `version` | 5 bytes, con ceros hasta completar, ASCII |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-hello-f100.hex`:

```text
C1 0C F1 00 01 12 C0 31 30 32 30 39
```
