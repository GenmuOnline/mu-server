# PartyListRequest

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/party-list-request.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 42` |
| Estado | deducido |
| Se manda cuando | El cliente pide la lista del grupo. Viaja en claro. |
| Qué provoca | El servidor responde con `PartyList`. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P33`, `MuRet e4b5ed16, Client/src/game/Protocol/Party/Party.h:19-94 y Party.cpp:28-133`, `GameServer 1.02i reconstruido (7253ea15), protocol.cpp:4286-4296` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a mano; no es una captura.`:

```text
C1 03 42
```
