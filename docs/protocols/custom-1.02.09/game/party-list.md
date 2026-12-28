# PartyList

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/party-list.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 42` |
| Estado | deducido |
| Se manda cuando | El cliente pidió la lista con `PartyListRequest` o cambió el grupo o la visibilidad de un miembro. |
| Qué provoca | El cliente reemplaza la lista del grupo. `result` vale 0 sin grupo y 1 con grupo. Cada registro ocupa 24 bytes y `slot` es el índice del miembro, de 0 a 4. Sigue el orden de OpenMU. Mientras el grupo se mantiene, los miembros conservan su orden relativo, se renumeran de 0 en adelante y los nuevos van al final. `PartyList` (42), `PartyLeave` (43) y `PartyLife` (44) usan ese mismo índice. El original podía dejar huecos. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P34`, `MuRet e4b5ed16, Client/src/game/Protocol/Party/Party.h:19-94 y Party.cpp:28-133`, `GameServer 1.02i reconstruido (7253ea15), gs_protocol.h:738-749 y protocol.cpp:4286-4378` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `result` |  |
| 4 | u8 | `count` |  |
| 5 | list | `members` | cuenta en `count`, 24 bytes por entrada |
| cada entrada, 0 | text | `name` | 10 bytes, con ceros hasta completar, codificación del servidor |
| cada entrada, 10 | u8 | `slot` |  |
| cada entrada, 11 | u8 | `map` |  |
| cada entrada, 12 | u8 | `x` |  |
| cada entrada, 13 | u8 | `y` |  |
| cada entrada, 14 | hole |  | 2 bytes sin leer, en cero al escribir |
| cada entrada, 16 | u32-le | `life` |  |
| cada entrada, 20 | u32-le | `maximum_life` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a mano; no es una captura.`:

```text
C1 05 42 00 00
```

## Ejemplo 2

Bytes sin cifrar, de `Ejemplo construido a mano a partir del original, que podía dejar huecos. No es una captura.`:

```text
C1 35 42 01 02 41 6C 69 63 65 00 00 00 00 00 00 00 7D 6E 00 00 2C 01 00 00 90 01 00 00 42 6F 62 00 00 00 00 00 00 00 03 02 64 65 00 00 A0 86 01 00 A1 86 01 00
```
