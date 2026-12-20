# Ping

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/ping.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 71` |
| Estado | deducido |
| Se manda cuando | El servidor comprueba que la conexión sigue viva. |
| Qué provoca | El cliente contesta con el mismo paquete, en claro y sin XOR32. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x4e465b` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-ping-71.hex`:

```text
C1 03 71
```
