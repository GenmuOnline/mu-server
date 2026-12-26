# PartyEnded

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/party-ended.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 43` |
| Estado | deducido |
| Se manda cuando | El jugador deja de tener grupo: salió, lo expulsaron o el grupo se disolvió. |
| Qué provoca | El cliente borra la lista del grupo. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P36`, `MuRet e4b5ed16, Client/src/game/Protocol/Party/Party.h:19-94 y Party.cpp:28-133`, `GameServer 1.02i reconstruido (7253ea15), protocol.cpp:4603-4610` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a mano; no es una captura.`:

```text
C1 03 43
```
