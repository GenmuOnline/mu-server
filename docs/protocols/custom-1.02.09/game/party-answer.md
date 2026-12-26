# PartyAnswer

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/party-answer.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 41` |
| Estado | deducido |
| Se manda cuando | El invitado contesta la invitación. |
| Qué provoca | Con `answer` 1 acepta y con 0 rechaza. `inviter` es la clave recibida en `PartyInvitation`. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P31`, `MuRet e4b5ed16, Client/src/game/Protocol/Party/Party.h:19-94 y Party.cpp:28-133`, `GameServer 1.02i reconstruido (7253ea15), gs_protocol.h:614 y protocol.cpp:4206-4284` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `answer` |  |
| 4 | u16-be | `inviter` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a mano; no es una captura.`:

```text
C1 06 41 01 12 34
```

## Ejemplo 2

Bytes sin cifrar, de `Ejemplo construido a mano; no es una captura.`:

```text
C1 06 41 00 12 34
```
