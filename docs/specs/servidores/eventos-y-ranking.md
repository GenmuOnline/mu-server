# Servidor de eventos y servidor de ranking

Investigado el 2026-12-15. No había análisis previo: se leyó el lado del GameServer, las cadenas de los dos programas, los procedimientos de la base `Ranking` y la configuración de la máquina virtual. Los dos programas no se decompilaron.

## En una línea
**Los dos se abren al arrancar y no hacen nada con la configuración de hoy.** Se pueden dejar afuera sin perder nada.

| | Servidor de ranking | Servidor de eventos |
|---|---|---|
| Programa | `DevilSqure_EventServer.exe` | `WZ_MU2003_EVENT_SERVER.exe` |
| Puerto | 44455 | 44456 |
| Para qué | Sumar el puntaje de Devil Square y Blood Castle por personaje | La promoción de 2003: Box of Heaven, fichas, el «número Mutto» y piedras |
| Recibe | Cuenta, personaje, clase, plaza y puntaje | Consultar, registrar ficha, registrar número, canjear, y ver, registrar o borrar piedras (códigos 1 a 7) |
| Contesta | Nada: del lado del GameServer el `switch` está vacío (`DevilSquare.cpp:21`) | Cantidad de fichas y número |
| Guarda en | `EVENT_INFO` (`SP_POINT_ACCUMULATION`) | `T_MU2003_EVENT`, con SQL armado a mano |
| ¿Se usa hoy? | **No.** `EVENT_INFO` tiene 0 filas | **No.** `EventChipServerConnect = 0` y `EventChipEvent = 0` |

**La opción del ranking está al revés de lo que dice su comentario.** El archivo dice «conectar al servidor 1 = SÍ», pero el GameServer se conecta solo si `DevilSquareEventConnect` es 0 (`DevilSquare.cpp:31`, `GameServer.cpp:107`). Con el 1 de hoy, no se conecta.

Además, el programa de ranking llama a `SP_RANKING`, que no existe en la base. Y los demás procedimientos de `Ranking` son de una página web coreana de 2003.

## Qué rescatar

| Qué | Decisión |
|---|---|
| Sumar puntaje por personaje en cada evento | Se rescata la idea: una tabla chica, escrita por el módulo del evento. Entra con los eventos, no antes |
| Que el puntaje se sume en una sola operación | Ya lo hace la base nueva |
| Box of Heaven, fichas, Mutto, piedras | Se descarta. Si algún día se quiere, es una generación o un script |
| Dos programas aparte, con su base | Se descarta: son tablas de `mu-world` |
| El evento «Chaos» por UDP 60005 (pedir un premio a un servidor externo, `ChaosBox.cpp:176`) | Se descarta: nadie escucha ese puerto en el repack |

## Sin comprobar
- Que ningún otro programa (la web, por ejemplo) lea la base `Ranking`.
- El formato exacto de los mensajes del servidor de eventos: solo se leyó el lado del GameServer.
