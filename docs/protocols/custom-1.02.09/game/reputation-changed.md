# ReputationChanged

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/reputation-changed.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 F3 08` |
| Estado | deducido |
| Se manda cuando | Se confirma un cambio de grado del personaje. |
| Qué provoca | Actualiza el grado del personaje identificado por la clave. Se envía al personaje y a quienes lo tienen en vista. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P38`, `repack 7253ea15, protocol.cpp:1704-1714 y gs_protocol.h:716` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u16-be | `key` |  |
| 6 | u8 | `rank` |  |

## Ejemplo 1

Bytes sin cifrar, de `repack 7253ea15, protocol.cpp:1704-1714 (deducido)`:

```text
C1 07 F3 08 02 EE 04
```
