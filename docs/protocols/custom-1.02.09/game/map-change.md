# MapChange

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/map-change.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 1C` |
| Estado | comprobado |
| Se manda cuando | El servidor teletransporta al personaje o contesta un pedido de teletransporte. |
| Qué provoca | El cliente coloca al personaje en el mapa y la celda indicados con la dirección recibida. La puerta `1` reinicia la vista, incluso si el mapa sigue siendo el mismo. La puerta `0` es el salto de la habilidad y conserva lo que ya estaba a la vista. |
| Evidencia | `main.exe 0x4c6e10`, `MuRet Client/src/game/Protocol/Movement/World.cpp:19-26,43-51, Client/src/game/Session/GameServerOpcodes.cpp:164-166 y Client/src/game/Session/WorldTransitions.cpp:222-251`, `GameServer 1.02i protocol.cpp:7092-7110, user.cpp:11727-11751 y gs_protocol.h:767` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `gate` |  |
| 4 | u8 | `map` |  |
| 5 | u8 | `x` |  |
| 6 | u8 | `y` |  |
| 7 | u8 | `facing` |  |

## Ejemplo 1

Bytes sin cifrar, de `ejemplo construido a partir de main.exe 0x4c6e10 y GameServer 1.02i protocol.cpp:7092-7110`:

```text
C3 08 1C 01 03 78 82 07
```

## Ejemplo 2

Bytes sin cifrar, de `ejemplo construido a partir de GameServer 1.02i protocol.cpp:7092-7110, con la puerta 0 del teletransporte, sin captura de la habilidad, y MuRet Client/src/game/Session/WorldTransitions.cpp:237-243`:

```text
C3 08 1C 00 00 78 82 02
```
