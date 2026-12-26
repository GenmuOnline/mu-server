# PartyLife

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/party-life.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 44` |
| Estado | deducido |
| Se manda cuando | mu-world manda una actualización por miembro conectado en cada intervalo, de 1000 ms en el perfil del repack. El original podía repetir envíos en la pasada de un segundo. |
| Qué provoca | El cliente actualiza la vida de cada miembro. Cada byte lleva el lugar (0 a 4) en los 4 bits altos y la vida en décimos, truncada (0 a 10), en los 4 bajos: `trunc(vida / (máximo / 10,0))`, con el máximo más la vida adicional. Lleva a todos los miembros, incluido quien lo recibe. Sigue el orden de OpenMU. Mientras el grupo se mantiene, los miembros conservan su orden relativo, se renumeran de 0 en adelante y los nuevos van al final. `PartyList` (42), `PartyLeave` (43) y `PartyLife` (44) usan ese mismo índice. El original podía dejar huecos. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P37 y F74`, `MuRet e4b5ed16, Client/src/game/Protocol/Party/Party.h y Party.cpp, ReadPartyLife`, `GameServer 1.02i reconstruido (7253ea15), Party.cpp, PartyClass::PartyMemberLifeSend` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `count` |  |
| 4 | list | `members` | cuenta en `count`, 1 byte por entrada |
| cada entrada, 0 | u8 | `slot_and_life` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a mano a partir de F74 y del original, que podía dejar huecos. No es una captura.`:

```text
C1 05 44 01 25
```

## Ejemplo 2

Bytes sin cifrar, de `Ejemplo construido a mano a partir de F74 y del original, que podía dejar huecos. No es una captura.`:

```text
C1 06 44 02 0A 30
```

## Ejemplo 3

Bytes sin cifrar, de `Ejemplo construido a mano con el orden de OpenMU. No es una captura.`:

```text
C1 06 44 02 0A 15
```
