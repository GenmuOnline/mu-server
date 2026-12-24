# GameServer: qué manda y qué espera el original

> **Para qué sirve.** Es el contrato con el 1.02i para la etapa 2: los paquetes de entrar y caminar, sus resultados, el transporte y todo lo que no es un paquete (dónde nace cada clase, qué tan lejos se ve, qué pasa con un camino imposible). La tarea 1 del [plan de la etapa 2](../planes/2026-12-16-etapa-2-entrar-y-caminar.md) lo escribió; las tareas 3 a 6 y 10 a 18 sacan sus bytes y sus números de acá.
> **Datos de ejemplo:** [`gameserver-wire.json`](gameserver-wire.json) (la conversación) y [`tests/fixtures/gameserver/*.hex`](../../../tests/fixtures/gameserver/) (un archivo por paquete). Sin cuentas, contraseñas ni nombres reales: la cuenta y la clave son `test`, el personaje `Tester`, la IP no aparece.

## Cómo se leyó esto

Cada afirmación lleva una de tres marcas. **Cable** quiere decir visto en una captura real. **Leído** quiere decir sacado del código (el GameServer reconstruido o el desensamblado de `main.exe`) sin verlo en el cable. **Deducido** es una conclusión de quien escribe, sin ninguna de las dos pruebas. Lo que no se pudo cerrar está en [Sin comprobar](#sin-comprobar-y-deducido).

| Fuente | Qué es | Versión |
|---|---|---|
| **Captura real** | La sesión pasiva del 2026-10-30: una conexión al GameServer del laboratorio (login, lista, entrar, caminar, pegar, mover ítems; 3,5 minutos). 682 paquetes: 553 del servidor y 129 del cliente | `mu-online-reverse-lab` PR 45, `cb575444`, captura `20261030T192219Z_8920d1` (PCAP `640420ae…`) |
| **Investigación del cliente** | `Client/docs/research/03-red-y-cifrado.md` y `04-protocolo.md`, escritas a partir del ASM de `main.exe` `c32bbd5f` | `ealujan/modern-mu-client-season-1` `c77d676` |
| **GameServer reconstruido** | `gs_protocol.h`, `protocol.cpp`, `user.cpp`, `MapClass.cpp`, `DefaultClassInfo.cpp`, y el DataServer reconstruido (`ds_handlers.cpp`) | `mu-server-repack-research-102i` `7253ea15` |
| **MyDll y FoxAnti** | `ANALISIS_FOXANTI_PACKETS.md` y los análisis de `mydll-gameserver/decompilacion-completa/reconstruction/analysis/` | el mismo `7253ea15` |
| **Tablas del servidor del laboratorio** | `Terrain1.att`, `gate.txt`, `mx_config.ini`, `Dec1.dat` y `Enc2.dat` | `client-research/mu-golden/servidor-en-uso-vm2003`, `artifacts` y `gameserver/evidence/keyfiles` |

**Cómo se descifró la captura.** Se ordenaron los segmentos TCP de cada sentido por número de secuencia, se sacaron los repetidos y se cortó con la gramática C1 a C4. Del servidor se deshizo el XOR `0xAA` sobre todo el flujo. Los C3 y C4 del cliente se descifraron con `Dec1.dat`, y los del servidor con la inversa de `Enc2.dat`; con el serial como primer byte, se rearmó el paquete con su largo verdadero y se deshizo el XOR32 del cliente. Resultado: los 553 y los 129 paquetes cortan sin sobrantes, todos los bloques cifrados tienen el checksum bien, y los seriales van de 0 a 22 (cliente) y de 0 a 16 (servidor) sin cortes. Son los mismos números que da la investigación del cliente, hecha por otro camino. **Los paquetes están en la forma que lee o escribe `main.exe`:** sin el XOR del servidor, sin SimpleModulus y sin los cambios de opcode de la capa (`A3` como `D3`, `A4` como `D7`).

**Cable · Combate.** El [recorrido de la sesión completa](etapa-4.md#paquetes) numera también los paquetes que se omitieron en el extracto. Entran dos `F3 11`, el primero con FE. Se ven cuatro pedidos `A4`, 46 resultados `D7` con la clave propia y seis muertes de monstruos. **Leído · [P16–P17](etapa-4.md#qué-cambia-entre-el-gameserver-y-el-cliente).** FE actualiza un lugar. El segundo paquete envía la lista.

## El transporte

### Cortar paquetes
Cuatro cabeceras: `C1` y `C3` llevan el largo del paquete entero en el byte 1; `C2` y `C4`, en los bytes 1 y 2, con el alto primero. Después va el opcode, y en los que lo tienen, el subcódigo (`F1`, `F3`). Lo que se ve en el cable (cable): una lectura de TCP puede traer de 1 a 7 paquetes pegados, y un paquete puede venir partido en dos lecturas. El original acepta largos que no alcanzan para el opcode y mira mal una cabecera incompleta ([`03`](https://github.com/ealujan/modern-mu-client-season-1/blob/c77d676/Client/docs/research/03-red-y-cifrado.md), Q-C03, Q-C38, Q-C39 y Q-C40); el servidor nuevo corta con tope de `0x2000` y cierra la conexión que no cumple.

### Cifrado de bloques (C3 y C4)
- **Dos sentidos, dos pares de claves.** El cliente cifra con `Enc1` y el servidor lo descifra con `Dec1`. El servidor cifra con `Enc2` y el cliente descifra con `Dec2`. `Enc1` es el inverso modular de `Dec1`, y `Dec2` el de `Enc2` (cable: el recifrado de los 25 paquetes C3/C4 del servidor y de los 183 del cliente da los mismos bytes, según la investigación).
- **Los archivos del servidor.** `Dec1.dat` y `Enc2.dat`: 54 bytes, magic `0x1112`, y tres bloques de 16 bytes (módulo, clave de cifrado o de descifrado, XOR) que se desenmascaran con `3f08a79b e25cc287 93d27ab9 20dea7bf` (little endian) (leído: `derive_key.py`, y el cable lo confirma: con estas claves descifra toda la captura).
- **Las cuatro vías de cada clave.** Números de `Dec1.dat` (cliente a servidor) y de `Enc2.dat` (servidor a cliente), en decimal:

  | | vía 0 | vía 1 | vía 2 | vía 3 |
  |---|---|---|---|---|
  | `Dec1` módulo | 128079 | 164742 | 70235 | 106898 |
  | `Dec1` clave de descifrado | 31544 | 2047 | 57011 | 10183 |
  | `Dec1` XOR | 48413 | 46165 | 15171 | 37433 |
  | `Enc2` módulo | 73326 | 109989 | 98843 | 171058 |
  | `Enc2` clave de cifrado | 13169 | 19036 | 35482 | 29587 |
  | `Enc2` XOR | 62004 | 64409 | 35374 | 64599 |

  El estudio de [`paquetes.md`](../paquetes.md) comparó los cuatro archivos con los de OpenMU y dieron los mismos números (leído, 2026-12-15). Esta tabla deja los números a la vista para repetir la comparación; no se volvió a comparar contra el código de OpenMU en esta tarea.
- **Bloques.** Cada bloque de 8 bytes en claro da 11 cifrados. Cada bloque lleva su checksum: se inicia en `0xF8`, se le aplica XOR con los 8 bytes, y el bloque guarda ese byte y el largo útil `^ 0x3D ^ checksum`. Un bloque con el checksum mal no se despacha: el cliente suma 1 a su serial y manda `C1 06 F1 03 06 00`. El servidor que recibe un bloque malo debe cerrar esa conexión (decisión del plan, punto 5 de «En qué fijarse»).
- **El serial.** El primer byte del texto en claro es un contador por conexión y por sentido: arranca en 0 y suma 1 por cada C3 o C4. Lo cuentan solo los C3 y C4, no los C1 y C2 (cable: 0 a 22 y 0 a 16 sin cortes).
- **Rearmado.** El texto descifrado es `[serial][opcode][datos…]` y mide `largo − 1`. El paquete lógico es `C1 <largo> <opcode> <datos>` (o `C2`, con el largo en dos bytes) con el largo verdadero, que es lo descifrado más 1 (más 2 si es `C2`). El `main.exe`, al rearmarlo, declara un byte menos de lo que ocupa (Q-C10); eso no afecta al servidor, que lee el largo del cable.
- **C3 o C4.** Lo cifrado va como C3 (`[C3][largo + 2]`) o como C4 (`[C4][alto][bajo]`, largo + 3). **El cliente** elige por tamaño: lo cifrado que mide menos de `0x100` va como C3 y si no como C4, así que un C1 de 186 bytes o más sale como C4 (leído: `0x4e22a8`). **El GameServer** conserva el tipo: un C3 sale como C3 y un C4 como C4, sin mirar el tamaño; a un C3 cuyo cifrado pasa de 253 bytes le escribe el largo en un byte, que se da vuelta (leído: `DataSend` en `giocp.cpp` del GameServer reconstruido). En el cable: el `F3 10` de 302 bytes lógicos es el único C4 del servidor.

### XOR32 del cliente (cable)
Todo C1 que manda el cliente al GameServer, cifrado o no, lleva este XOR sobre los bytes desde el 3 (el opcode, en el índice 2, va en claro): `cable[i] = claro[i] ^ clave[i & 31] ^ cable[i - 1]` para `i >= 3`, con el `cable[i - 1]` ya cifrado. La clave:

```text
e7 6d 3a 89 bc b2 9f 73 23 a8 fe b6 49 5d 39 5d 8a cb 63 8d ea 7d 2b 5f c3 b1 e9 83 29 51 e8 56
```

`paquetes.md` ya comprobó que son los 32 bytes de OpenMU anterior a la season 6. **No llevan XOR32:** los `F4` del ConnectServer, el `C1 03 31` (cerrar una ventana) y la respuesta al `71` (leído). El servidor no aplica XOR32 a lo que manda.

### Qué sale cifrado y qué no
Es el emisor quien decide, paquete por paquete. En la captura (cable):

| Sentido | Cifrados (C3 o C4) | En C1 o C2 |
|---|---|---|
| Cliente a servidor | `F1 01`, `0E`, `03`, `A0`, `A6`, `22`, `23`, `24`, `26` | `F3 00`, `F3 03`, `F3 06`, `F3 12`, `A3`, `A4`, `18`, `A9`, `00` (chat) |
| Servidor a cliente | `F3 03` (C3), `F3 10` (C4), `1C`, `1E`, `16`, `22`, `24` | todo lo demás: `F1 00`, `F1 01`, `F3 00`, `0D`, `F3 11`, `26`, `27`, `03`, `A0`, `F3 30`, `13`, `D3`, `D7`, `14`, `17`, `18`, `20`, `21`… |

**El cliente se niega a entrar si `F3 03` o `F3 10` llegan sin cifrar:** no los lee y manda `C1 06 F1 03 00 F3` (leído, `0x4c396a`). Es la regla que más importa para `mu-world`.

## La capa del juego (FoxAnti y MyDll)

El cliente de este laboratorio no habla con el GameServer a pelo: lleva FoxAnti, y el GameServer lleva MyDll. Los dos cambian bytes. Lo siguiente es lo que cambia en los paquetes de esta etapa.

### Hacia el cliente (servidor a cliente)
| Cambio | Quién | Qué | Marca |
|---|---|---|---|
| **XOR `0xAA`** | servidor | cada byte del paquete, cabecera incluida, sale con XOR `0xAA`. Quedan fuera los paquetes del ConnectServer (`C1` con opcode `00`, `C1 F4` y `C2 F4`) | cable: 553 de 553 |
| **`F3 11`** | FoxAnti, en la PC del jugador | al llegar mete un `00` en el byte 5 y suma 1 al largo: `C1 08 F3 11 FE 04 16 68` pasa a `C1 09 F3 11 FE 00 04 16 68`. El servidor manda la forma corta | cable (el paquete); leído (la reescritura, `reset_queue` `0x3412C0`) |
| **La lista de personajes** (`F3 00`) | MyDll | el GameServer arma la forma 0.97 (cabecera de 5 bytes, registros de `0x1A`) y MyDll la pasa a la del 1.02i (cabecera de 7 bytes, registros de `0x22`). **El servidor nuevo manda la forma final** | cable (la forma 1.02i); leído (la reescritura, `0x10006f83`) |
| **La entrada al mundo** (`F3 03`) | MyDll | deja el paquete de `0x34` bytes y pone un WORD en los bytes 50 y 51 (`0x32`): la Leadership (`gObj + 0xcdc`). Los demás bytes son los del GameServer | cable: `00 00` (y `FF FF` en otra sesión); leído: `analysis/0x1001235d.md` |
| **Los ítems** | MyDll | el GameServer los arma de 4 bytes y MyDll los lleva a 7 (`ExpandItem`). En el `F3 10` cada entrada es el lugar y 7 bytes | cable (entradas de 8); `paquetes.md` |
| **Otros 32 mensajes** | MyDll | `kShortPackets` y `kLongPackets` (`net/protocol_send.cpp`), que no están en estos repositorios | `paquetes.md`; **sin leer** |

### Hacia el servidor (cliente a servidor)
| Cambio | Quién | Qué | Marca |
|---|---|---|---|
| **`D3` pasa a `A3`, `D7` a `A4`** | FoxAnti, al salir | `main.exe` arma `D3` (caminar) y `D7` (pegar); al cable sale `A3` y `A4`. Se deshace y se rehace el XOR32 con el opcode nuevo, así que los datos son los mismos | cable: 59 `A3` y 4 `A4`, ningún `D3` ni `D7` |
| **Otros tres opcodes** | FoxAnti, antes de cifrar | `10` pasa a `1D`, `19` a `A5` y `1E` a `A6` | cable: `A6` ×3 (los tres con `0x29` como primer dato); `1D` y `A5` no aparecen |
| **El código de servidor del `F4 03`** | FoxAnti | se le resta según una escalera de 8 rangos | ConnectServer, ya cubierto en la etapa 1 |
| **Remaps de recepción de MyDll** | MyDll | antes de pasarlos al GameServer cambia `D7` a `10`, `D9` a `15` y `A5` a `A6` | leído; **no cierra con lo anterior** (abajo) |

**Qué tiene que hacer `mu-world`:** leer los opcodes del cable, no los de `main.exe`: caminar llega como `A3` y pegar como `A4`. Al revés, mandar lo que el cliente espera ya sin traducir, con el `D3` y el `D7` del `main.exe`. El plan ya dice que el `Walking` sale como `D3`.

**Lo que no cierra:** el remap del cliente (`10`/`19`/`1E` a `1D`/`A5`/`A6`) y el de MyDll (`D7`/`D9`/`A5` a `10`/`15`/`A6`) no son uno el inverso del otro. Para esta etapa no importa (solo se usan `A3`, `A4` y `A6`), pero quien lea de acá para agregar paquetes no debe darlos por simétricos. La investigación de MyDll tampoco logró ubicar quién llama a su `Crypt` (rolling-XOR): el cable no lo muestra, y la captura descifra sin él.

## La conversación

Los 45 primeros paquetes de la captura, en orden de tiempo, están en [`gameserver-wire.json`](gameserver-wire.json). Resumen (cable; tiempos desde el paquete anterior):

| # | Sentido | Paquete | Tiempo |
|---:|---|---|---|
| 0 | servidor | `F1 00` saludo | al aceptar |
| 1 | cliente | `F1 01` login (C3) | 7 s (lo escribe una persona) |
| 2 | servidor | `F1 01` resultado 1 | 50 ms |
| 3 | cliente | `0E` primer keepalive (C3) | 49 ms |
| 4 | cliente | `F3 00` pedir la lista | 2 ms |
| 5 | servidor | `F3 00` la lista | 24 ms |
| 6 | servidor | `0D` aviso | 491 ms |
| 7 | cliente | `F3 03` elegir personaje | 1,7 s (lo elige una persona) |
| 8 a 14 | servidor | `F3 11`, `26`, `27`, `03`, `F3 03` (C3), `F3 10` (C4), `F3 11`: **todo en 1 ms** | 18 ms |
| 15 | cliente | `A0` (C3) | 2 ms |
| 16 y 17 | servidor | `A0`, `F3 30` | 41 ms |
| 18 | cliente | `03` (C3), la respuesta de la suma | 6 ms |
| 19 en adelante | servidor y cliente | `13`, `D3` y `A3`, `18`, `A4`… | |

Seis cosas de esta conversación que el plan no tenía:
1. **Entrar al mundo trae más que `F3 03` y `F3 10`.** El GameServer manda antes una actualización `F3 11 FE`, `26` y `27` (vida y maná) y `03` (la suma del ejecutable). Tras el inventario llegan la [lista de habilidades](etapa-4.md#qué-cambia-entre-el-gameserver-y-el-cliente) `F3 11`, `A0` (estado de las misiones) y `F3 30` (las teclas y opciones). Si el cliente entra con menos, no se sabe: nunca se probó. Ver [Sin comprobar](#sin-comprobar-y-deducido).
2. **El `A0` no es una respuesta.** El cliente lo pide solo, en el primer paso de la escena del juego, 2 ms después del `F3 03`.
3. **El `03` es opcional para un servidor que no lo manda.** El GameServer original lo manda al entrar, y si el cliente no contesta en 3 s, corta (`gObjSecondProc`: `GetTickCount() − CheckSumTime > 3000`). El cliente contesta solo si le llega. Solo compara la suma si el cliente viene de una dirección fija, `218.234.76.33`; con cualquier otra acepta lo que llegue (todo leído). Un servidor que no manda el `03` no necesita contestación, y nada lo cierra.
4. **El primer `0E` sale 49 ms después del login aceptado** y con las dos velocidades en 0, porque todavía no hay personaje. Los siguientes salen cada 20 s con las velocidades del personaje.
5. **El índice del jugador es 4800 (`0x12C0`)** en el saludo y en los `D3`. Es el primer índice de usuario del GameServer; los de los monstruos son más chicos (`0x02B4`).
6. **El cliente no manda ningún `F1 02` en esta captura.** Terminó con el sniffer cerrado antes de salir del juego: la salida es *leída*, no vista.

## Los paquetes de esta etapa

`C1 0C` quiere decir un `C1` de 12 bytes. Las posiciones son desde el principio del paquete, con la cabecera. «Cable» y «leído» como arriba. La función de `main.exe` es la que lee (S a C) o arma (C a S) el paquete.

### `F1 00`, el saludo (servidor a cliente) — cable
`C1 0C F1 00 <resultado> <índice:2> <versión:5>`. `main.exe`: `0x4c1e20`.

| Pos. | Largo | Campo | Valor |
|---:|---:|---|---|
| 4 | 1 | resultado | 1 es aceptado. Con otro, el cliente avisa «Connectting error» y no sigue |
| 5 | 2 | índice del jugador | **big endian**; `12 C0` es 4800 |
| 7 | 5 | versión | ASCII, `10209`. Si no coincide con la del cliente, avisa «Version dismatch» (texto 405 y 406) y se cierra el juego |

Lo manda el servidor al aceptar la conexión, sin que el cliente haya mandado nada. El cliente guarda el índice **aunque la versión no coincida**. Con el resultado y la versión buenos, el cliente abre la ventana de la cuenta. Ejemplo: [`server-hello-f100.hex`](../../../tests/fixtures/gameserver/server-hello-f100.hex). GameServer: `PMSG_JOINRESULT`, `0x416960`.

### `F1 01`, el login (cliente a servidor) — cable
`C1 31 F1 01 <cuenta:10> <clave:10> <tick:4> <versión:5> <serial:16>`, 49 bytes, como C3. `main.exe`: `0x641bf0`.

| Pos. | Largo | Campo | Notas |
|---:|---:|---|---|
| 4 | 10 | cuenta | cada byte con XOR `FC CF AB` en ciclo, que **arranca de nuevo en cada campo**; relleno de ceros antes del XOR |
| 14 | 10 | clave | igual |
| 24 | 4 | tick | `GetTickCount` del cliente, little endian |
| 28 | 5 | versión | ASCII, `10209` |
| 33 | 16 | serial | ASCII, `MULORDSVERSAO102` |

El GameServer espera `PMSG_IDPASS` de 52 bytes (le sobran 3 de relleno que el cliente no manda): se lee por posición y el largo es 49 (`paquetes.md`). Ejemplo con cuenta y clave `test`: [`client-login-f101.hex`](../../../tests/fixtures/gameserver/client-login-f101.hex).

### `F1 01`, el resultado (servidor a cliente) — cable
`C1 05 F1 01 <resultado>`. Con 1 el cliente pasa a la selección; con otro muestra el aviso de [Resultados](#resultados-que-entiende-el-cliente). El GameServer mira el valor que le da el JoinServer y lo cambia así (leído, `JGPAccountRequest`, `0x4131c0`): `15` pasa a `1` y marca la cuenta como bloqueada para ítems; si no pudo registrar el login, `4`; con edad no permitida, `17`; y **a partir del cuarto pedido en la misma conexión, `8` y corta la conexión**. Ejemplo: [`server-login-result-f101.hex`](../../../tests/fixtures/gameserver/server-login-result-f101.hex).

### `F1 02`, salir — leído
- **Cliente a servidor:** `C1 05 F1 02 <modo>`. Modo 0: cerrar el juego; 1: volver a la lista de personajes; 2: volver a la lista de mundos. Lo manda el menú del juego (`0x4c2710`). El ejemplo muestra el mensaje lógico. El envío cifrado como C3 se deduce del cliente reconstruido ([Logout.h](https://github.com/ealujan/modern-mu-client-season-1/blob/c77d676/Client/src/game/Protocol/Session/Logout.h#L32-L34)). La captura se cortó antes de salir.
- **Servidor a cliente:** `C1 05 F1 02 <resultado>` como C3, a los 5 s del pedido (`gObjCloseSet`) y con la cuenta conectada (`user.cpp:9791`). Antes manda un aviso `0D` por segundo con 5, 4, 3, 2 y 1 (`repack 7253ea15`, `user.cpp:9812-9819`). Con 0 el cliente cierra el juego sin avisar; con 1 vuelve a la lista (limpia el juego, cambia a la escena 4, y manda `F3 00` y dos `C1 03 31`); con 2 vuelve a la lista de mundos; con otro número no hace nada. Con 1 y con 2, solo si llegó cifrado.
- El GameServer lo manda también solo, con 0, al echar a un jugador (`gObjUserKill`). **Un GameServer que se apaga o se cae no lo manda:** cierra cada socket, y el cliente lo ve como un cierre de conexión.

Ejemplos: [`client-exit-f102.hex`](../../../tests/fixtures/gameserver/client-exit-f102.hex), [`server-exit-result-f102.hex`](../../../tests/fixtures/gameserver/server-exit-result-f102.hex).

### `0E`, el keepalive (cliente a servidor) — cable
`C1 0C 0E 00 <tick:4> <velocidad de ataque:2> <velocidad de magia:2>`, como C3. `main.exe`: `0x4bee60` y el timer de `0x4af4e0`.

| Pos. | Largo | Campo |
|---:|---:|---|
| 3 | 1 | relleno, siempre 0 |
| 4 | 4 | tick, little endian |
| 8 | 2 | velocidad de ataque, little endian |
| 10 | 2 | velocidad de magia, little endian |

**No son celdas ni coordenadas.** Salen del personaje con un ajuste de −20 o −25 (en el cable, `0x0328` y `0x0268`), y en 0 mientras no hay personaje. Ritmo: el primero 49 ms después del login aceptado; después, **cada 20,0 s** (±0,1), con el cliente conectado al GameServer, haya login o no. El GameServer original compara las velocidades con las del jugador (anticheat), y en el repack esa comparación está anulada. El tiempo callado y el tiempo para ingresar del GameServer: **30 s sin haber ingresado y 60 s ya ingresado** (leído, `gObjSecondProc`, `user.cpp`). Ejemplos: [`client-keepalive-0e.hex`](../../../tests/fixtures/gameserver/client-keepalive-0e.hex) y [`client-keepalive-0e-first.hex`](../../../tests/fixtures/gameserver/client-keepalive-0e-first.hex).

### `71`, el ping — leído
`C1 03 71`, sin cuerpo. El cliente que lo recibe contesta en el acto el mismo `C1 03 71`, **en claro y sin XOR32**, sin leer nada del paquete (`main.exe` `0x4d5910`, `0x4e465b`). El GameServer lo manda con `PMSG_PING` (`0x429ee0`). **No aparece en la captura:** los 3,5 minutos no alcanzaron para que el GameServer lo mande. Ejemplos: [`server-ping-71.hex`](../../../tests/fixtures/gameserver/server-ping-71.hex) y [`client-ping-reply-71.hex`](../../../tests/fixtures/gameserver/client-ping-reply-71.hex).

### `0D`, el aviso del servidor — cable
`C1 <largo> 0D <tipo> <b4> <b5> <WORD 6> <DWORD 8> <b12> <texto>`, con el texto desde el byte 13 y terminado en 0. `main.exe`: `0x4c65b0`.

| Tipo | Qué hace el cliente |
|---:|---|
| 0 | aviso centrado en pantalla |
| 1 | línea de aviso en el área de mensajes (en la selección, en la barra de abajo) |
| 2 | aviso del gremio: el texto con el formato del texto 483 |
| 10 a 15, con texto | un cartel que corre (`Slide.bmd`), solo en el juego, con `b4` de 1 a 30 |

Cable: tipo 1, los demás campos en 0, texto de 25 bytes con el 0 final, 0,5 s después de la lista. El campo del byte 5 no se lee. Ejemplo: [`server-notice-0d.hex`](../../../tests/fixtures/gameserver/server-notice-0d.hex). GameServer: `PMSG_NOTICE`, `0x416430`, con el texto desde el byte 4 (otra forma; la de arriba es la que lee `main.exe`).

### `F3 00`, pedir y recibir la lista de personajes — cable
- **Cliente a servidor:** `C1 04 F3 00`, sin cuerpo.
- **Servidor a cliente:** `C1 <largo> F3 00 <clase máxima:2> <cantidad> <registro:34>…`. `main.exe`: `0x4c20a0`.

| Pos. | Largo | Campo | Notas |
|---:|---:|---|---|
| 4 | 2 | la clase más alta que se puede crear | WORD little endian. El cliente habilita los botones de crear de la clase 0 a esta (`0x63d7c0`). Cable: `04 00` |
| 6 | 1 | cantidad de personajes | |
| 7 | 34 cada uno | registro | abajo |

Registro de `0x22` bytes (cable el largo y las posiciones de nombre, nivel y clase; el resto, leído):

| Pos. del registro | Largo | Campo |
|---:|---:|---|
| 0 | 1 | el lugar (0 a 4); con más de 4, el personaje queda sin posición |
| 1 | 10 | el nombre, sin terminador |
| 11 | 1 | relleno |
| 12 | 2 | el nivel, little endian |
| 14 | 1 | banderas (`CtlCode`); con el bit 0 prendido, el personaje está bloqueado y el cliente no lo deja entrar |
| 15 | 1 | clase y evolución: la clase es `((b & 0x10) \| (b >> 4)) >> 1` (la clase 1, el Dark Knight, sale como `0x20`) |
| 16 | 17 | el equipo que se dibuja en la selección |
| 33 | 1 | el estado en el gremio (`0xff` por defecto, `0x80` es el jefe) |

**La clase máxima es lo que desbloquea crear al Magic Gladiator y al Dark Lord.** La calcula MyDll, no el GameServer: arranca en 2 (Dark Wizard, Dark Knight y Fairy Elf), suma 1 si el personaje de más nivel de la cuenta llega a `Lv01` (Magic Gladiator) y suma 2 si llega a `Lv02` (Dark Lord). Cable: 4, con un personaje de nivel 387. Ejemplos: [`client-char-list-request-f300.hex`](../../../tests/fixtures/gameserver/client-char-list-request-f300.hex) y [`server-char-list-f300.hex`](../../../tests/fixtures/gameserver/server-char-list-f300.hex) (con el nombre reemplazado).

### `F3 01`, crear un personaje — leído
- **Cliente a servidor:** `C1 0F F3 01 <nombre:10> <clase y piel>`. Nombre hasta su primer cero y con ceros hasta 10; el último byte es la clase por 16 más la piel (la piel no la escribe nadie: 0). `main.exe`: `0x63d990`. Antes de mandarlo, el cliente rechaza solo: un nombre de menos de 4 bytes (texto 390), con palabras de `FilterName.bmd` o `Filter.bmd` (texto 1715) y con símbolos (texto 391, aunque en este binario la comprobación está anulada). El tope de la ventana es de 10 bytes, así que un nombre más largo no sale del cliente.
- **Servidor a cliente:** `C1 2C F3 01 <resultado> <nombre:10> <lugar> <nivel:2> <clase> <equipo:24> 00`, 44 bytes antes del XOR `0xAA`. Con 1 el cliente dibuja al nuevo con el nombre, el lugar (byte 15), el nivel little endian (bytes 16 y 17) y la clase (byte 18). Con 0 o con 2 muestra un aviso y deja abierta la ventana de crear (`main.exe`, `0x4c2290`).

El GameServer arma un `PMSG_CREATECHARRESULT` de 40 bytes con el equipo desde el byte 16. MyDLL lo amplía del lado del servidor a 44 bytes. Pone nivel 1 y la clase incluso si falló la creación, copia los 24 bytes del equipo desde el byte 19 y escribe un cero en el byte 43. El llamador recarga el puntero y el tamaño resultantes y envía ese paquete. [GameServer, `DSProtocol.cpp:583-629`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/reconstructed/win32-vc6/DSProtocol.cpp#L583-L629) · [MyDLL, reescritura](https://github.com/EmaNLJN/MyDLL-Research/blob/56a39acd/static/original/asm/0x100096df.asm#L44-L106) · [MyDLL, llamada y envío](https://github.com/EmaNLJN/MyDLL-Research/blob/56a39acd/static/original/asm/0x1000bedb.asm#L336-L356)

El DataServer inicializa el equipo de un personaje nuevo con 24 bytes `FF`. Para un rechazo el servidor nuevo usa el mismo relleno, una decisión de reconstrucción ante la falta de un valor definido. [DataServer, `ds_handlers.cpp:854-886`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/dataserver/src/reconstructed/mfc-vc6/ds_handlers.cpp#L854-L886)

Los ejemplos se armaron a partir de esas lecturas. La captura de una creación real sigue pendiente en la tarea 23. [Pedido](../../../tests/fixtures/gameserver/client-char-create-f301.hex) · [Respuesta](../../../tests/fixtures/gameserver/server-char-create-result-f301.hex)

### `F3 02`, borrar un personaje — leído
- **Cliente a servidor:** `C1 18 F3 02 <nombre:10> <código personal:10>`. `main.exe`: `0x643740`. El nombre es el del elegido; los otros 10 bytes son lo que escribió el jugador en la ventana, tal cual. Es un código personal de la cuenta, **igual que una contraseña: no se escribe nunca**.
- **Servidor a cliente:** `C1 05 F3 02 <resultado>`.

El GameServer (`CGPCharDel`, `0x417680`) contesta él mismo, sin llegar a la base: **3** si la cuenta tiene los ítems bloqueados, **0** si el borrado de gremios está apagado, **2** si el código personal no es el de la cuenta. Después le pide el borrado al DataServer, y su respuesta (1 en la práctica) se la pasa al cliente. Ejemplos armados: [`client-char-delete-f302.hex`](../../../tests/fixtures/gameserver/client-char-delete-f302.hex) y [`server-char-delete-result-f302.hex`](../../../tests/fixtures/gameserver/server-char-delete-result-f302.hex).

### `F3 03`, elegir y entrar — cable
- **Cliente a servidor:** `C1 0E F3 03 <nombre:10>`, en claro (solo XOR32). `main.exe`: `0x636290`. Es el primer paso de la escena del juego. Con el personaje bloqueado, el cliente no lo manda.
- **Servidor a cliente:** `C3 34 F3 03 …`, 52 bytes lógicos, **cifrado**. `main.exe`: `0x4c3940`.

| Pos. | Largo | Campo | Cable |
|---:|---:|---|---|
| 4 | 1 | celda X | 141 |
| 5 | 1 | celda Y | 74 |
| 6 | 1 | mapa | 0 |
| 7 | 1 | dirección; el cliente la pasa a ángulo como `(valor − 1) · 45°` | 0 |
| 8 | 4 | experiencia, little endian | |
| 12 | 4 | experiencia del próximo nivel | |
| 16 | 2 | puntos para repartir | |
| 18 | 8 | fuerza, agilidad, vitalidad y energía (2 bytes cada una) | |
| 26 | 8 | vida, vida máxima, maná y maná máximo (2 bytes cada uno) | |
| 34 | 4 | BP y BP máximo (2 bytes cada uno) | |
| 40 | 4 | zen | |
| 44 | 1 | nivel de PK | 2 |
| 45 | 1 | `CtlCode` | 0 |
| 46 | 2 | puntos agregados | |
| 48 | 2 | máximo de puntos agregados | |
| 50 | 2 | **Leadership (MyDll)**; el cliente lo lee como el Comando | `00 00`; en otra sesión, `FF FF` |

Los campos de 2 y 4 bytes son little endian. Los de 2 bytes que el cliente lee en el offset 52 (`+0x34` a `+0x37`) **caen fuera del paquete**: no los manda nadie, y el cliente los toma de lo que haya en memoria (Q-C144). Ejemplos: [`client-enter-f303.hex`](../../../tests/fixtures/gameserver/client-enter-f303.hex) y [`server-enter-result-f303.hex`](../../../tests/fixtures/gameserver/server-enter-result-f303.hex). GameServer: `PMSG_CHARMAPJOINRESULT`, el mismo que el 0.97 de OpenMU (`paquetes.md`).

Al cargar el personaje, `gObjSetCharacter` eleva la vida y el maná a 1 si están por debajo de ese valor (repack `7253ea15`, `user.cpp:1348–1351`). El paquete de entrada respeta el máximo de cada recurso.

### `F3 10`, el inventario — cable
`C2 <largo:2> F3 10 <cantidad> <entrada:8>…`, **cifrado como C4** siempre, aunque sea corto: el GameServer lo arma con cabecera `C4` (leído: `DSProtocol.cpp`, el que manda `PMSG_INVENTORYLISTCOUNT`) y el cliente lee la cantidad en el byte 5, donde la pone un C2. `main.exe`: `0x4c55a0`. Cada entrada: el lugar (1 byte) y 7 bytes del ítem. El equipo del héroe sale de acá: del lugar 0 al 11 es el equipo; del 12 en adelante, el inventario. El cliente mira solo la cantidad y el stride de 8 (no mira el largo). Cable: 37 ítems, 6 + 37 · 8 = 302 bytes. Con una captura de 5 ítems (de otra sesión) mide 46. Ejemplo: [`server-inventory-f310.hex`](../../../tests/fixtures/gameserver/server-inventory-f310.hex).

### `F3 30`, las opciones — cable

El cliente envía los 15 bytes de opciones y 9 bytes de relleno en un mensaje de 28 bytes. El formato del pedido se deduce de [OptionData.h](https://github.com/ealujan/modern-mu-client-season-1/blob/c77d676/Client/src/game/Protocol/Player/OptionData.h#L12-L40). La captura de 19 bytes corresponde a la respuesta del servidor.

`C1 13 F3 30 <teclas:10> <banderas> <Q> <W> <E> <chat>`. `main.exe`: `0x4dd570`. Diez teclas rápidas (un número de skill, `FF` si no hay), una bandera (bit 0: ataque automático; bit 2: sonido de los avisos; bit 4: carteles apagados), las ranuras Q, W y E, y un byte del chat (el nibble alto por 3 son los renglones; el bajo por 0,1 la transparencia). Lo manda el servidor justo después de entrar. Ejemplo: [`server-options-f330.hex`](../../../tests/fixtures/gameserver/server-options-f330.hex).

### `A0`, el estado de las misiones — cable
- **Cliente a servidor:** `C1 03 A0`, como C3. Lo manda el cliente solo, 2 ms después del `F3 03`.
- **Servidor a cliente:** `C1 <largo> A0 <cantidad> <estados…>`. El GameServer manda `cantidad` = el índice de la última misión cargada (3, con las cuatro del `quest.bmd`) y largo `cantidad / 4 + 4`, que con cuatro misiones es 4, **sin ningún byte de estado** (Q-C840). El cliente copia igual los 3 bytes que siguen en su memoria, que son basura.

Ejemplos: [`client-quest-request-a0.hex`](../../../tests/fixtures/gameserver/client-quest-request-a0.hex) y [`server-quest-state-a0.hex`](../../../tests/fixtures/gameserver/server-quest-state-a0.hex).

### `12` y `14`, quién entra a la vista y quién sale
- **`14`, salir de la vista — cable** (`main.exe` `0x4ca780`): `C1 <largo> 14 <cantidad> <clave:2>…`. Cada clave son 2 bytes, el alto primero. Sirve para jugadores y monstruos: el cable trae `C1 06 14 01 02 EE` (un monstruo). El bit 15 de la clave no se usa: las claves van enteras. Ejemplo: [`server-viewport-destroy-14.hex`](../../../tests/fixtures/gameserver/server-viewport-destroy-14.hex).
- **`12`, entrar a la vista — leído** (`main.exe` `0x4c8860`): `C2 <largo:2> 12 <cantidad> <registro:0x2c>…`. **No hay un solo `12` en la captura**: había un solo jugador. Lo que lee el cliente de cada registro de 44 bytes:

  | Pos. del registro | Largo | Campo |
  |---:|---:|---|
  | 0 | 2 | la clave del jugador, alto primero; el bit 15 marca al recién llegado |
  | 2 | 2 | la celda X e Y |
  | 4 | 1 | el estado en el nibble de abajo (0: aparición normal; 1: teleport; 2 a 4: otras acciones) y la clase en el de arriba, con la fórmula de la lista |
  | 5 | 17 | el equipo, los mismos bytes que la lista de personajes |
  | 22 | 2 | no se leen |
  | 24 | 4 | las banderas de efectos, el bajo primero |
  | 28 | 10 | el nombre, sin terminador |
  | 38 | 2 | la celda a la que camina |
  | 40 | 1 | la dirección en el nibble alto y el PK en el bajo |
  | 41 | 3 | no se leen |

  El estado cero omite las acciones especiales. El estado 1 llama a
  `0x0053d930` (animación `0x93`, efecto `0x5c6`, sonido `0x76`), separado del
  bit de recién llegado. Se contrastó con el build original `c32bbd5f…`;
  [lectura y prueba de regresión](../2026-12-19-aparicion-sin-teleport.md).
  El ejemplo sintético de abajo usa `0x21`: representa Dark Knight con
  teleport, no una aparición normal.

  El ejemplo [`server-viewport-create-12.hex`](../../../tests/fixtures/gameserver/server-viewport-create-12.hex) está **armado con esta lectura, no visto**. **El GameServer reconstruido manda otra cosa:** `PMSG_VIEWPORTCREATE` mide `0x20` (32), con el equipo en 11 bytes, un WORD de estados y el nombre en el offset `0x12`. Una captura del laboratorio con un solo jugador viendo a otro (`14-transformacion-en-vmxp.md`) trajo un `12` con registros de 32 bytes, contra los 44 que lee el cliente. Qué bytes tiene que mandar el servidor nuevo para que el cliente real los lea bien **no está resuelto** y es lo primero que mide la tarea 23 con dos clientes. Para el `45` (transformado) pasa lo mismo (22 contra 28 bytes).

### `D3`, caminar (cliente a servidor) — cable
`C1 <largo> D3 <X> <Y> <P0> <pasos…>`; en el cable, **`A3`** (la capa). Largo = 6 + (pasos >> 1). `main.exe`: `0x56acd0`.

| Pos. | Largo | Campo |
|---:|---:|---|
| 3 | 1 | X de la celda de la que sale (la que el cliente cree que es la suya) |
| 4 | 1 | Y |
| 5 | 1 | `P0`: la dirección final en el nibble alto y la cantidad de pasos en el bajo |
| 6 | (pasos + 1) / 2 | los pasos, de a dos por byte, el nibble alto primero |

Las direcciones de cada paso: 0 (−1,−1), 1 (0,−1), 2 (+1,−1), 3 (+1,0), 4 (+1,+1), 5 (0,+1), 6 (−1,+1), 7 (−1,0). Un camino de 0 pasos es un giro. **El cliente manda como mucho 14 pasos** (con un camino de 15 celdas dice 14). La captura (cable): 59 pedidos de 0 a 3 pasos, el más largo mide 8 bytes. Ejemplo: [`client-walk-d3.hex`](../../../tests/fixtures/gameserver/client-walk-d3.hex): sale de (141,73), dirección 1, dos pasos al norte.

### `D3`, caminar (servidor a cliente) — cable
`C1 08 D3 <clave:2> <X> <Y> <dirección << 4>`. `main.exe`: `0x4c6790`.

El servidor contesta **cada** pedido con uno de estos para el que camina, con **la celda final del camino que le mandaron y la dirección de `P0`** (cable: los 212 ecos encontrados coinciden), y el mismo paquete a cada jugador que lo ve. La clave son los dos bytes del índice, el alto primero y **sin tocar el bit 15**. La dirección se lee sin máscara: un nibble de 15 se queda en 15. El ejemplo [`server-walk-d3.hex`](../../../tests/fixtures/gameserver/server-walk-d3.hex) es el eco del pedido de arriba: el jugador `0x12C0` termina en (141,71) mirando a 1.

Los `D3` de monstruos (`02B4`, `02B5`, …) y los del propio jugador son iguales. En el cable, `D3` es el paquete más frecuente: 229 de los 553.

## Resultados que entiende el cliente

El servidor solo manda el número. **El texto sale del `Text.bmd` del cliente** (se leyó el de `Client/assets/Data/Local/Text.bmd`, SHA-256 `5a596bebcc77…`, del laboratorio; otro cliente puede traer otros textos). El aviso se abre solo en el login y en la selección; en el juego no.

### Ingreso, `F1 01`

| Resultado | Qué quiere decir (JoinServer o GameServer) | Texto | Lo que muestra el cliente | Después |
|---:|---|---:|---|---|
| 1 | aceptado | — | nada | pasa a la selección |
| 0 | la clave no coincide | 407 | «Senha invalida tente novamente» | vuelve a abrir la cuenta, con foco en la clave |
| 2 | la cuenta no existe | 414 | «Sua conta e invalida» | con foco en la cuenta |
| 3 | la cuenta ya está conectada | 415 | «Sua conta ja esta conectada» | con foco en la cuenta |
| 4 | no se pudo registrar el ingreso, o servidor lleno | 416 | «Servidor esta cheio - MuLords Power ^^» | con foco en la cuenta |
| 5 | cuenta bloqueada | 417 | «Essa conta foi bloqueada pelo ADM» | con foco en la cuenta |
| 6 | versión incompatible (no se encontró quién lo manda; el cliente lo trata así) | 405 y 406 | «Versao incompativel por favor» y «acesse: www.mulords.com.br» | **se cierra el juego** |
| 8 | cuarto pedido de ingreso en la misma conexión (tres intentos fallidos antes); el GameServer corta | 409 | «Conexao fechada apos 3 tentativas falhas.» | **se cierra el juego** |
| 9 | sin facturación | 433 | «Nenhuma alteracao» | con foco en la cuenta |
| 10 a 13 | suscripción vencida (cuenta o IP) | 410 a 413 | «Sua assinatura acabou» y «A assinatura deste IP acabou» | con foco en la cuenta |
| 192 y 208 | sin más fechas (208 es el `0xD0` del JoinServer, cuenta vencida) | 597 | «Punto - no hay más fechas » | con foco en la cuenta |
| 193 y 209 | sin más puntos (209 es el `0xD1` del JoinServer) | 598 | «Ponto - no more points left» | con foco en la cuenta |
| 194 y 210 | IP prohibida | 599 | «Su IP se ha prohibido » | con foco en la cuenta |
| 17 | edad no permitida | 435 | «Somente jogadores acima de 15 anos podem jogar neste servidor» | con foco en la cuenta |
| 7, 14, 15, 16, 18 y cualquier otro | genérico | 408 | «Erro de conexao» | con foco en la cuenta |

(Los textos de resultado 0 a 9 y 408 son los que pedía el plan. Los nombres de los resultados 0, 2, 3, 4, 5 y 9 salen de lo que manda el JoinServer, leído en `joinserver/docs/decomp/00408d1e.md`; el 6, el 8 y el 17 los pone el GameServer. El «MuLords» del texto 416 es de este cliente.)

### Crear, `F3 01`

| Resultado | Qué quiere decir (DataServer) | Aviso (id y texto) | Lo que muestra el cliente |
|---:|---|---|---|
| 1 | creado | — | dibuja al personaje nuevo |
| 0 | nombre inválido, o no se pudo crear | `0x36`, texto 1716 | **un cuadro vacío**: el texto 1716 está en blanco en este `Text.bmd`, y también el 1715 (palabra prohibida) y del 1711 al 1713 |
| 2 | no hay lugar (el máximo de 5) | `0x37`, texto 396 | «No puedo crear otro Char límite de 5 » |
| otro | nada | — | no pasa nada |

### Borrar, `F3 02`

| Resultado | Qué quiere decir | Aviso (id y texto) | Lo que muestra el cliente |
|---:|---|---|---|
| 1 | borrado | `0x60`, texto 1714 | borra al elegido de la lista; **el texto 1714 está en blanco** |
| 0 | borrado de gremios apagado, o cuenta o nombre vacío | `0x92`, texto 1654 | «Voce nao pode apagar o personagem que pertence a Guild» |
| 3 | ítems de la cuenta bloqueados | `0x62`, texto 439 | «Este Char foi bloqueado pelo ADM» |
| otro, **incluido el 2 del código personal equivocado** | | `0x89`, texto 401 | «ID Invalido, deixei em braco e clique em OK» |

**El número que manda el GameServer con el código personal equivocado es el 2.** Para el jugador es igual que cualquier otro valor que no sea 0, 1 ni 3.

## Lo que no es paquete

### Dónde nace cada clase
- **Todas, en el mismo lugar.** El DataServer crea cada personaje en el mapa 0 (Lorencia), celda (182, 128), dirección 0, sea cual sea la clase (leído, `ds_handlers.cpp`, `MX_CreateCharacter(… 0, 182, 128, 0)`). Esa celda es caminable y fuera de zona segura en `Terrain1.att` (valor 0).
- **Al entrar por primera vez**, el GameServer vuelve a elegir la posición para todo personaje de nivel menor que 6. La elfa va a Noria (mapa 3, X de 174 a 186, Y de 101 a 124). Las demás clases van a Lorencia (mapa 0, X de 130 a 150, Y de 116 a 136). Prueba hasta 50 veces con una celda al azar hasta encontrar una caminable. Se leyó en el repack `7253ea15`, `user.cpp:1232–1244` y `MapClass.cpp:22–25,72–99,143–174`. `DSProtocol.cpp:703,722–725` envía al cliente esa posición después de la selección.
- **Al caminar**, una elfa de nivel inferior a 10 que esté fuera de Noria pasa por la puerta 27 hacia esa ciudad (X de 171 a 177, Y de 108 a 117). Es una comprobación aparte, en `gObjCheckXYMapTile` y `gate.txt`.
- **Todos, a la puerta 17 si la celda no es válida.** Si el nivel no alcanza para el mapa (`MapMinUserLevel`), o la celda es pared u hueco (bits 4 u 8) y las cuatro celdas a 2 pasos también, el personaje va a la puerta 17: mapa 0, entre (133,118) y (151,135).

### Los números con que nace cada clase
Del GameServer (`DefaultClassInfo.cpp`, `Init`; leído). Son la vida y el maná iniciales y lo que sube cada nivel:

| Clase | Fuerza | Agilidad | Vitalidad | Energía | Vida | Maná |
|---|---:|---:|---:|---:|---:|---:|
| Dark Wizard (0) | 18 | 18 | 15 | 30 | 60 | 60 |
| Dark Knight (1) | 28 | 20 | 25 | 10 | 110 | 20 |
| Fairy Elf (2) | 22 | 25 | 20 | 15 | 80 | 30 |
| Magic Gladiator (3) | 26 | 26 | 26 | 26 | 110 | 60 |

**El maná coincide en las cuatro clases.** La lectura anterior tomaba la vida máxima por el maná. La tabla corregida del DataServer en `dataserver/src/reconstructed/mfc-vc6/ds_classdata.h:12–14,27–31` distingue los campos y confirma los cuatro valores de arriba.

**El Dark Lord no tiene números propios.** El DataServer saca la clase del byte del cliente (la clase por 16) y, si es mayor que 3, **la deja en 1**: el Dark Lord nace con los números y el equipo del Dark Knight, y queda un aviso «Class over value» en el registro (leído, `0x40ba4d`). El GameServer escribe una quinta clase con los mismos números que el Magic Gladiator en un vector de 4 lugares. El [error 28](../errores-del-1.02i.md) fija los cinco atributos propios del Dark Lord. Para la generación inicial el usuario eligió 110 de vida y 60 de maná de la tabla del GameServer. Son ajustes por servidor.

### Crecimiento y BP al entrar

La generación declara en `content/classes.toml` el aumento por nivel, por cada punto de vitalidad o energía por encima del inicial y los cinco pesos del BP. Los aumentos deben ser finitos y no negativos. Los pesos son porcentajes enteros no negativos en orden de fuerza, agilidad, vitalidad, energía y comando. Se suman los aportes antes de truncar el BP máximo. El personaje entra con la mitad.

| Clase | Vida por nivel | Maná por nivel | Vida por vitalidad | Maná por energía | Pesos del BP |
|---|---:|---:|---:|---:|---|
| Dark Wizard | 1 | 2 | 2 | 2 | 20, 30, 30, 20, 0 |
| Dark Knight | 2 | 0,5 | 3 | 1 | 15, 20, 30, 100, 0 |
| Fairy Elf | 1 | 1,5 | 2 | 1,5 | 30, 20, 30, 20, 0 |
| Magic Gladiator | 1 | 1 | 3 | 2 | 20, 25, 30, 15, 0 |
| Dark Lord | 1,5 | 1 | 2 | 1,5 | 30, 20, 10, 15, 0 |

Las primeras cuatro filas corresponden al repack `7253ea15` (`DefaultClassInfo.cpp:20–23`, `user.cpp:1076–1093,1375`). La quinta sigue los coeficientes de OpenMU que usa esta generación, salvo el peso del mando, que queda en 0: en el 1.02i el mando no cambia el AG. La fila 4 de `DefaultClassInfo.cpp:24` repite el crecimiento del Magic Gladiator. Falta verificar los valores del Dark Lord con el cliente original.

### Desbloqueo de clases

**Lo que muestra el cliente.** MyDLL compara el nivel más alto de los personajes con los umbrales de `mx_config.ini`. Una cuenta vacía tiene máximo 0. Con un umbral de 1 hace falta al menos un personaje (`MyDLL-Research` en `56a39acd`, `clean-mydll/src/game/account/character_packets.cpp:49–57,79–90`).

| Clase | El binario (`mx_config.ini` sin tocar) | El `mx_config.ini` del repack |
|---|---|---|
| Magic Gladiator (`Lv01`) | 220 | **1** |
| Dark Lord (`Lv02`) | 300 | **1** |

**Lo que exige el servidor.** El DataServer calcula si la cuenta tiene un personaje de nivel 220 o superior y el GameServer lo exige para Magic Gladiator. Para Dark Lord no hay ese control ([creación de personajes](../servidores/dataserver.md)). Hay cinco lugares por cuenta. El DataServer da error 2 al sexto.

### El alcance de la vista de un jugador
Un jugador ve a otro (jugador, monstruo, ítem) si (leído, `gObjCheckViewport`, `user.cpp`):
1. está **a 15 celdas o menos** en X y en Y (una caja de 31 por 31), **y**
2. cae dentro de un cuadrilátero fijo (el «frustum») que no depende de adónde mire. Sus cuatro esquinas, en celdas desde el jugador, son (−16, 0), (0, 16), (9, −1) y (1, −9). Salen de constantes del servidor (`InitFrustrum`: 2400, 1190, 550, rotadas 45°) con una cuenta que se hizo acá, no de un dato medido.

La lista de vecinos de un jugador tiene 75 lugares y la de un monstruo, 20 (`VpPlayer2`). **No se midió en el cable** (con un jugador solo no hay con quién). El plan puede empezar con la caja de 15 y dejar el cuadrilátero para la tarea 23.

**Cuándo cambia la lista de vecinos.** El repack `7253ea15` revisa el movimiento cada 300 ms y la vista cada 1000 ms, con temporizadores separados. Primero quita y agrega vecinos según las posiciones actuales y después envía los avisos. Se lee en `gameserver/src/reconstructed/win32-vc6/GameServer.cpp:134,141,370–383` y `user.cpp:278–324,8897–8917,9037–9050,9216–9238`. La versión integrada conserva esos temporizadores y pasadas (`integrated/win32-vc6/GameServer.cpp:139,146,375–388`).

OpenMU `83d04c2` actualiza los sectores de interés según el destino antes de iniciar los pasos del personaje. El caminante actualiza después sus coordenadas y su orientación. Se lee en `src/GameLogic/PlayerMovement.cs:190–192`, `BucketAreaOfInterestManager.cs:84–121,138–143,170–198` y `Walker.cs:456–478`.

**Deducción para dos jugadores que avanzan en paralelo.** Si ambos dan un paso en la misma pasada de movimiento del repack, la siguiente revisión de vista encuentra la misma distancia. Esto no se midió con dos clientes. En este proyecto, `simultaneous` agrupa los pasos que vencen juntos en cada mapa. Con `sequential` se revisa la vista tras cada paso y el orden puede producir apariciones breves. Ambos son criterios propios de la simulación.

### El tiempo por paso y el pedido más largo
- **El GameServer controla dos tiempos distintos.** Al recibir, ignora sin contestar un pedido a menos de 100 ms del último que superó ese control (leído en `protocol.cpp:6262–6271`). En el cable hubo intervalos de 2 y 92 ms entre pedidos.
- **Avance del personaje.** En el repack `7253ea15`, `gameserver/src/reconstructed/win32-vc6/GameServer.cpp:141,370–371` programa una revisión cada 300 ms. En `user.cpp:278–317` avanza como máximo una celda cuando el tiempo desde el último avance supera 400 ms en línea recta o 520 ms en diagonal, sin efectos. Son umbrales leídos en el código. El intervalo efectivo entre pasos no se midió en el cliente.
- **Desfase al comenzar.** OpenMU `83d04c2`, `src/GameLogic/PlayerMovement.cs:512–562`, mide la distancia euclídea al origen informado y puede adoptar esa celda si es transitable. Su tolerancia admite ajustes por demora y por redondeo. En este proyecto el límite lo fija el mapa. Para un recorrido con pasos se comprueban las celdas intermedias hasta el origen y todo el recorrido antes de cambiar la posición.
- **El paso en el cliente.** MuRet `c77d676`, `Client/docs/research/06-render-escenas-y-ui.md:11664–11697`, calcula 3 celdas por segundo caminando en línea recta y 3,75 corriendo. Para caminar, OpenMU `83d04c2`, `PlayerMovement.cs:623–648`, da el mismo valor al dividir 100 unidades por 12 y multiplicar por 40 ms.
- **El ritmo de los pedidos del cliente:** mediana de 0,35 s entre dos pedidos seguidos de un mismo recorrido (44 pares). No es un tiempo por paso: el cliente manda un camino por cada clic.
- **El pedido más largo:** el cliente manda hasta 14 pasos (13 bytes con la cabecera). El GameServer acepta un nibble de hasta 15 pasos y lo cuenta una vez de más: con 15 llena un arreglo de 15 con 16 celdas (leído; *deducido* que es un desborde). La generación inicial fija 14 pasos en `longest_path_steps`. El lector interpreta el contador y comprueba que estén los bytes. `game` aplica el límite del mapa antes de aceptar el camino.

### Qué manda el GameServer cuando rechaza un camino
**Lo mismo que cuando lo acepta, pero con la celda actual.** Si el fin del camino (`TX`, `TY`) está a 15 celdas o más del fin del camino anterior en X o en Y (`gObjPositionCheck`, `Seam_461800`), el GameServer vacía el camino y manda `D3` (el eco) **con la celda donde estaba**: el cliente vuelve a esa celda. No manda un aviso aparte. Hace lo mismo con un jugador en una zona que el camino no deja pasar (`m_SkillHarden`) y con el Blood Castle (manda además un `18` con la acción `0x66`). Si el pedido llega antes de 100 ms, o con el jugador revivendo (`RegenOk`), o teletransportándose, **no contesta nada**.

En `protocol.cpp:6441–6467`, cuando falla la comprobación de distancia, también se envía la posición corregida a quienes observan al personaje. En este proyecto, el rechazo (`WalkRefused`) se envía al jugador. Si el rechazo interrumpe una caminata activa ya anunciada, cada observador actual recibe un `Walking` con la celda de parada y la orientación actual.

**Lo que no revisa el GameServer:** que las celdas del camino sean caminables (paredes, huecos). Mira solo la celda de partida y las cuatro vecinas a 2 pasos (arriba). El servidor nuevo, según el plan, rechaza el camino que cruza una pared: la diferencia con el 1.02i se documenta en [`differences.md`](../../differences.md).

### Los bits de `Terrain<N>.att`
El servidor lee 3 bytes de cabecera (`00 FF FF` en Lorencia: el primero no se usa y los otros dos son el ancho y el alto, 255 y 255, así que la columna 255 y la fila 255 cuentan como fuera del mapa) y 65 536 celdas de un byte, **por fila** (`celda = Y · 256 + X`), de `Terrain1.att` (65 539 bytes, SHA-256 `1cfcb78d…`). Lo que cuenta cada bit (leído, `MapClass.cpp`):

| Bit | Quiere decir | En Lorencia |
|---:|---|---:|
| `0x01` | zona segura | 1 574 celdas con solo este bit y 954 con el 4 |
| `0x02` | ocupada (lo pone el servidor en tiempo de ejecución, no viene en el archivo) | 1 celda (un valor suelto del archivo) |
| `0x04` | pared: no se camina | 16 954 celdas solo con este bit, y las 954 de arriba |
| `0x08` | hueco o agua: no se camina | ninguna |

Se camina si ni el 4 ni el 8 están prendidos (el 2, la ocupada, se tiene en cuenta aparte). Fuera del mapa (X o Y negativos, o mayores que el ancho o alto), la celda vale 4. Las otras 46 053 celdas valen 0.

**Archivos de esta generación.** Los terrenos de Lorencia y Noria se convirtieron desde el original `data.rar`. En los dos casos, los bytes de cada archivo coinciden con los de `Terrains.zip` y las huellas coinciden con `Client/assets/ServerData.sha256` de MuRet `c77d676`. La huella de Lorencia es distinta de la del laboratorio usada para los recuentos anteriores. La relación entre archivo y número de mapa se lee en `GameMain.cpp:324–333`. La fila y la columna 255 son paredes en ambos archivos. En Lorencia, la celda (0, 0) es una pared: el primer byte después de la cabecera vale `0x04`.

| Terreno | Mapa | SHA-256 del archivo recibido |
|---|---|---|
| `Terrain1.att` | Lorencia (0) | `89527d3955caf0484aef15d7d4139387436f436b26324cf78600fe6d4623c42c` |
| `Terrain4.att` | Noria (3) | `362c93e110f92dcac7e0bb34269bf015f70c5441b12039058c50c2f47ee493a9` |

### Qué códigos de mundo sabe mostrar el `main.exe`
La lista de mundos llega como `F4 06` (ya cubierta en la etapa 1). El cliente (`0x4c1860`) agrupa por `código / 20`: **25 grupos, de 0 a 24**, y los muestra por lugar en una tabla fija. **Solo se ve el grupo 20 y los que le siguen sin saltos** en el orden 20, 16, 15, 14, 13, 11, 19, 18, 17, 10, 9 a 0, 12; una lista sin el grupo 20 no muestra ningún botón. Los códigos del `main.exe` van de 400 a 419 para el grupo 20: **el mundo 0 del ConnectServer llega como 400** porque FoxAnti le suma 400 (los de 0 a 9 llevan 400; el delta depende de `(código + 1) / 11`). El nombre del grupo es el texto `540 + grupo` (el 559 para el 12, el 552 para el 19, el 1829 para el 20), y cada servidor se nombra con su número, `código % 20 + 1`. Un código de 500 o más lee la tabla fuera de la pila (Q-C62): el servidor nuevo no manda más de 499.

## Sin comprobar y deducido

**Falta ver en el cable** (la tarea 23 con el cliente original, o una captura nueva con dos jugadores):
1. **El `12` y el `45`:** qué registro de qué largo manda el GameServer con MyDll, y si el cliente lo lee bien. La investigación del cliente tiene 44 bytes (y 28 para el `45`); el GameServer y una captura del laboratorio, 32 (y 22).
2. **Crear un personaje (`F3 01`) y su respuesta:** no hay ninguna creación grabada. El largo de 44 bytes y la posición del nivel y la clase salen de la reescritura de MyDLL. Falta confirmarlos en el cable.
3. **Borrar (`F3 02`), el resultado 2 y el código personal:** leído en el GameServer; no grabado.
4. **Salir (`F1 02`):** la captura se cortó antes. El tiempo de 5 s es del código.
5. **El `71`:** no apareció en 3,5 minutos.
6. **Paquetes de entrada.** En la etapa 2, `mu-world` envía `F3 03` con vida, maná y BP y luego `F3 10` con el inventario vacío. Responde a `A0` sin misiones. La tarea 19 agrega `F3 30` después del inventario si hay opciones guardadas. El GameServer también envía una actualización y luego la [lista de habilidades](etapa-4.md#qué-cambia-entre-el-gameserver-y-el-cliente) (ambas `F3 11`), los recursos por separado (`26` y `27`) y la comprobación del ejecutable (`03`). La etapa 2 omite esos cuatro tipos de paquete. Falta comprobar con el cliente original si entra y muestra los valores correctos.
7. **Cuántos pasos por pedido y cuánta distancia caben antes de que el servidor lo rechace:** la regla de 15 celdas es del código; en el cable no hay ningún pedido rechazado.
8. **El alcance de la vista:** el cuadrilátero sale de una cuenta hecha sobre constantes leídas.
9. **El Dark Lord.** El DataServer le da 110 de vida y 20 de maná como al Dark Knight. En la tabla del GameServer figuran 110 y 60 (`DefaultClassInfo.cpp:24`). En OpenMU `83d04c2`, `ClassDarkLord.cs:37–43`, figuran 90 y 40. Ninguno de esos pares se confirmó con una creación en el cliente original.
10. **Qué cambia MyDll en los demás paquetes** (`kShortPackets`, `kLongPackets`): el archivo `net/protocol_send.cpp` que cita `paquetes.md` no está en los repositorios del proyecto.
11. **Que OpenMU coincida con las claves y la tabla XOR32:** lo afirma `paquetes.md`; acá no se repitió.
12. **El Text.bmd de otros clientes:** los textos de arriba son los de este laboratorio.
13. **Un C1 del cliente de 186 bytes o más:** el cliente lo manda como C4 (leído: `0x4e22a8`) con el XOR32 hecho como C1. El GameServer arma todo C4 como C2 (`0x43f667`) y deshace el XOR32 desde el byte 4 (`0x43ffaa`, `XorData`), así que lo lee corrido un byte, y además el C4 del cliente solo le llega entero en 9 largos (error de orden de los bytes del largo). El servidor nuevo abre un C4 como C2, igual que el original, y no reproduce el error del largo. Ningún paquete del cliente de la etapa 2 pasa de 52 bytes, así que no se resuelve. Quien mande uno tiene que decidir cómo distinguirlo de un C2.

**Lo que se dedujo sin ninguna de las dos pruebas:** que el desborde de 15 pasos existe de verdad (se lee en el código, no se probó); que los remaps de FoxAnti y de MyDll no son inversos y no importan para la etapa 2; que el cliente que no recibe el `03` no contesta ni se queja; y que el `A0` lo manda solo el cliente.
