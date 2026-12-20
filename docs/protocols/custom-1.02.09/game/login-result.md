# LoginResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/login-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 F1 01` |
| Estado | comprobado |
| Se manda cuando | El servidor terminó de comprobar el ingreso. |
| Qué provoca | Con 1 el cliente pasa a la selección de personaje; con otro número muestra el aviso de ese resultado. |
| Evidencia | `docs/specs/evidencia/gameserver.md` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `result` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-login-result-f101.hex`:

```text
C1 05 F1 01 01
```
