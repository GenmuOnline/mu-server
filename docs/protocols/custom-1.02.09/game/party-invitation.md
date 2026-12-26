# PartyInvitation

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/party-invitation.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 40` |
| Estado | deducido |
| Se manda cuando | Otro jugador te invita a su grupo. |
| Qué provoca | El cliente pregunta si aceptás y guarda la clave del invitante para contestar. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P30`, `MuRet e4b5ed16, Client/src/game/Protocol/Party/Party.h:19-94 y Party.cpp:28-133`, `GameServer 1.02i reconstruido (7253ea15), protocol.cpp:4196-4204` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u16-be | `inviter` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a mano; no es una captura.`:

```text
C1 05 40 12 34
```
