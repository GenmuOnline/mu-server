# PingReply

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/ping-reply.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 71` |
| Estado | deducido |
| Se manda cuando | El cliente recibió Ping. |
| Qué provoca | El servidor sabe que la conexión sigue viva. El paquete llega en claro y sin XOR32. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x4d5910` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-ping-reply-71.hex`:

```text
C1 03 71
```
