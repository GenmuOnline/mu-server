# PartyRequest

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/party-request.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 40` |
| Estado | deducido |
| Se manda cuando | Un jugador invita a otro a su grupo, desde el menú o con `/party`. |
| Qué provoca | El servidor valida al destino por su clave y le manda la invitación, o responde con `PartyResult`. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P29`, `MuRet e4b5ed16, Client/src/game/Protocol/Party/Party.h:19-94 y Party.cpp:28-133`, `GameServer 1.02i reconstruido (7253ea15), protocol.cpp:4101-4204` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u16-be | `target` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a mano; no es una captura.`:

```text
C1 05 40 12 34
```
