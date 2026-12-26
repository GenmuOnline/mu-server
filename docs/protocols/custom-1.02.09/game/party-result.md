# PartyResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/party-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 41` |
| Estado | deducido |
| Se manda cuando | Una invitación o su respuesta no puede completarse. |
| Qué provoca | El cliente muestra el motivo: 0 ocupado o vencido, 1 rechazo o invitaciones desactivadas, 2 sin cupo, 3 destino no disponible, 4 ya tiene grupo, 5 diferencia de nivel. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P32 y F72`, `MuRet e4b5ed16, Client/src/game/Protocol/Party/Party.h:19-94 y Party.cpp:28-133`, `GameServer 1.02i reconstruido (7253ea15), protocol.cpp:4113-4183 y 4221-4260` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `result` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a mano; no es una captura.`:

```text
C1 04 41 05
```
