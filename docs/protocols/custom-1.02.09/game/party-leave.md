# PartyLeave

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/party-leave.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 43` |
| Estado | deducido |
| Se manda cuando | Un miembro sale del grupo o el líder expulsa a otro. Viaja sin C3. |
| Qué provoca | El servidor quita al miembro del lugar `slot`. Si es el lugar 0 o quedaban dos o menos, disuelve el grupo. Sigue el orden de OpenMU. Mientras el grupo se mantiene, los miembros conservan su orden relativo, se renumeran de 0 en adelante y los nuevos van al final. `PartyList` (42), `PartyLeave` (43) y `PartyLife` (44) usan ese mismo índice. El original podía dejar huecos. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P35 y F73`, `MuRet e4b5ed16, Client/src/game/Protocol/Party/Party.h:19-94 y Party.cpp:28-133`, `GameServer 1.02i reconstruido (7253ea15), gs_protocol.h:615 y protocol.cpp:4526-4599` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `slot` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a mano a partir del original. El lugar 3 también vale con el orden de OpenMU si hay al menos cuatro miembros. No es una captura.`:

```text
C1 04 43 03
```
