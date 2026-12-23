# RepairResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/repair-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 34` |
| Estado | deducido |
| Se manda cuando | El servidor resuelve la reparación de una pieza. |
| Qué provoca | El Zen que queda, con el byte menor primero. Cero indica que esa pieza no se reparó. El byte 3 es relleno. |
| Evidencia | `GameServer integrado 7253ea15 protocol.cpp ItemDurRepaire y gs_protocol.h PMSG_ITEMDURREPAIR_RESULT`, `docs/specs/evidencia/etapa-4.md P28 y F42` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | const |  | siempre 0 |
| 4 | u32-le | `zen` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde los campos leídos; no es una captura.`:

```text
C1 08 34 00 78 56 34 12
```
