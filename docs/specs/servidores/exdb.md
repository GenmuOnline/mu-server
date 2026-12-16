# ExDB: el servidor de gremios

Investigado el 2026-12-15, solo leyendo código. **Sin marca: comprobado en el código. (V): además, visto en vivo en el laboratorio. (S): suposición.**
`EX:` es ExDB decompilado (`exdb/ghidra/out/all/`); `GS:`, el GameServer (`gameserver/src/integrated/win32-vc6/`); `OR:`, su ejecutable decompilado (`gameserver/ghidra/out/all/`); `DS:`, el DataServer (`dataserver/src/reconstructed/mfc-vc6/`).

## En una línea
Guarda los gremios en la base, los tiene todos en memoria y repite cada cambio a todos los GameServer. **Con un solo mundo no hace falta: es un módulo de `mu-world`.** Lo que vale son las reglas, y casi todas están en el GameServer.

## 1. Mensajes
En `GS:EDSProtocol.cpp:74-645`; del otro lado los reparte `EX:404220`.

| Código | Para qué | Datos | ¿Se usa? |
|---|---|---|---|
| `00` | Presentarse | puerto, número y nombre del servidor | Sí |
| `02` | Salió un miembro | personaje, gremio | Sí |
| `30` | Crear | gremio, maestro, escudo de 32 bytes | Sí |
| `31` | Deshacer | gremio, maestro | Sí |
| `32`, `33` | Sumar, sacar | gremio, personaje | Sí |
| `34` | Guardar todo | escudo, puntaje, cantidad | **Resto:** nadie lo llama y ExDB lo ignora |
| `35` | Entró un personaje | vuelve su gremio y su servidor | Sí |
| `36` | Miembros y dónde están | solo lo manda ExDB | Sí |
| `37` | Puntaje | gremio, total | Sí |
| `38` | Aviso | gremio, 60 bytes | Sí |
| `40`, `41` | Todos los gremios; principio y fin | número, nombre, maestro, escudo, puntaje | Una vez por arranque |

**Quién manda de verdad: ExDB.** Recibe todos los pedidos de gremio. El DataServer tiene el mismo código, pero solo le llega algo al borrar un personaje (`DS:ds_handlers.cpp:964-974`), y sus consultas usan una conexión que nunca se abre (S: su revisión pide verificarlo).

**Alianzas:** van por MyDll y CustomDB. ExDB no las conoce: al deshacer un gremio no toca `UnionMember` (`EX:404ce0`). Enemistades no encontré: MyDll solo escribe la relación 1 (`clean-mydll/src/wire/packet_layout.h:325`) y no hay tabla.

## 2. Qué más pasa por ahí
**Nada.** El GameServer no atiende amigos, correo ni salas de chat. La tabla `Friend` tiene 543 filas y no se sabe quién la usa. Los avisos generales llegan por el JoinServer (`GS:JSProtocol.cpp:59`). No hay cambio de mapa entre servidores.

**Cruzan de un mundo a otro:** altas, bajas, puntaje, aviso y conectados. **No cruzan:** el chat `@` (`GS:protocol.cpp:919`), los susurros ni la guerra.

## 3. Las reglas
- **Crear:** nivel mínimo configurable (400 en el servidor en uso), nombre de 3 a 8 bytes (`GS:protocol.cpp:4888`), sin espacios, apóstrofos, palabras prohibidas ni nombres de ítems, monstruos o habilidades (`EX:4044b0`). Un nombre prohibido no recibe respuesta.
- **Entrar:** nivel 6, sin gremio, con el maestro presente, aceptando pedidos y sin guerra (`GS:protocol.cpp:4592-4650`).
- **Límite:** nivel del maestro ÷ 5: 80 con nivel 400. Las tablas admiten 100; antes del repack, 35.
- **Cargos:** solo maestro y miembro. `G_Level` se lee y se tira (`EX:404860`).
- **Deshacer:** el maestro, sacándose a sí mismo. No puede pasar el mando.
- **Aviso:** el maestro escribe `@>texto`, de 1 a 58 bytes. Se ve al entrar y al cambiarlo.
- **Guerra** (`GS:protocol.cpp:5046`, `user.cpp:12631`): los dos maestros en el mismo mundo y ninguno asesino. Matar vale 1; al maestro, 2; gana quien llega a 20. En fútbol el gol vale 20, se juega a 100 y entra solo el grupo del maestro. Si se va un maestro, termina.
- **Puntaje:** el ganador suma 1; 2 o 3 si pasó del tope y el rival hizo 10 o menos, o cero. Robarle un ítem al perdedor está anulado (`user.cpp:12809`).
- **Conectados:** la lista muestra en qué servidor está cada miembro.
- **Arranque:** el GameServer no «deja» de anunciarse: **nace callado** (`GameMain.cpp:10,1374`) y habla recién cuando ExDB manda el fin de la lista (`EDSProtocol.cpp:721`). Mientras uno carga, nadie puede crear gremios (`EX:4025c0`).

## 4. Qué está mal

**Permisos** (los tres primeros, con un paquete armado; el cliente normal no lo mandaría (S))
- **Cualquier miembro puede echar a cualquiera, incluso al maestro** (`OR:00420bf0.c`). Ni el GameServer ni ExDB miran el cargo, y el repack anuló el código personal.
- **Cualquier miembro puede meter a quien no lo pidió** (`OR:00420670.c`), sin control de nivel ni de límite.
- **Se puede crear sin el nivel**, mandando directo el último paquete (`OR:004211b0.c`).
- **El maestro puede meter SQL desde el chat:** el aviso se pega sin filtrar en la consulta (`EX:406b20`). Y con un simple apóstrofo el aviso se ve, pero no se guarda: el error se ignora (`EX:4054d0`).

**Datos que dejan de coincidir**
- **Borrar un personaje no lo saca del gremio.** El gremio se toma de lo que quedó en memoria y no del personaje borrado (`GS:protocol.cpp:1550-1561`), nunca se reconoce al maestro porque su nombre ya está en blanco (`user.cpp:2570`), y la baja va al DataServer. Quien cree otro con ese nombre hereda el gremio (S).
- **Si un GameServer se cae, sus miembros siguen «conectados»** (`EX:402440` solo libera el lugar).
- **Un gremio nuevo tiene puntaje −1 en la memoria de ExDB** (`EX:4044b0`): el GameServer que arranque después lo recibe así.
- **Deshacer mientras otro GameServer carga** borra la base, no la memoria (`EX:402810`): el gremio reaparece.
- **El recién sumado lleva el número de gremio 1** hasta volver a entrar (`EDSProtocol.cpp:336`).

**Hijo de su época**
- **La lista se pide una sola vez** (`GameServer.cpp:148,356`). Si ExDB no está en ese momento, el mundo anda pero no aparece en la lista hasta reiniciarlo.
- **Una consulta lenta frena los gremios de todos los mundos:** el SQL corre con el candado general de la red tomado (`exdb/ESPECIFICACION.md` §2).
- Usuario y contraseña fijos en el programa (`EX:4063d0`). En el laboratorio ese usuario no existía, y crear un gremio contestaba «ya tenés gremio» (V).

## 5. Cómo lo hacen los demás
- **AzerothCore y TrinityCore:** cada mundo es un reino con sus propios personajes, así que no hay nada que sincronizar. Cargan todo en pocas consultas y limpian huérfanos (AzerothCore, `GuildMgr.cpp:99,177`). «Conectado» se averigua buscando al jugador (`Guild.cpp:2231`). Si se borra al jefe, asciende el de mayor rango (`Guild.cpp:2370`).
- **OpenMU:** un solo dueño de los gremios para todos los mundos. Carga cada uno con su primer miembro y lo suelta con el último (`GuildServer.cs:395-424`). Repartido, publica los cambios y el chat cruza mundos (`Dapr/Common/EventPublisher.cs:68`). Si un mundo se cae limpia las cuentas; no encontré que limpie los miembros.

## 6. Qué hacer

| Qué | Decisión | Por qué |
|---|---|---|
| Reglas, aviso, lista, filtros de nombre | Rescatar | Es lo que ve el jugador |
| Permisos | Rehacer | Comprobar cargo y pedido pendiente |
| Altas, bajas, deshacer | Rehacer | Una transacción; se avisa cuando la base confirma |
| Conectados | Rehacer | Se deduce de las sesiones, no se copia |
| Identidad por nombre | Rehacer | Con claves, borrar el personaje lo saca |
| Chat y guerra por mundo | Igual al principio | Cruzar mundos sería un cambio |
| Proceso, puerto, copia completa, `34` | Descartar | Existían por tener varios procesos |
| Amigos y correo | Descartar | Esta versión no los tiene |

## 7. Qué le falta al diseño y al borrador
1. **Se contradice con varios mundos.** Dice que otro reino sería otro esquema y que «no hace falta agregar nada», pero `worlds` y `account_sessions` permiten varios `mu-world` en el mismo esquema, o sea con los mismos personajes y gremios. Si se prohíbe, no falta nada. Si se permite, hay que avisar los cambios entre mundos (por la base, con un número de versión por gremio) y saber quién está dónde: `account_sessions` no guarda el personaje.
2. **Etapa 1:** sin ExDB, el GameServer viejo no avisa, y la lista vacía parecerá un error de `mu-login`.
3. **`guilds.name`** admite 2 letras; la regla es 3 a 8 **bytes**, en la codificación del cliente.
4. **Nada obliga a tener maestro.** El índice impide dos, no cero: borrar al maestro en cascada deja el gremio sin dueño. Hay que elegir: impedirlo, deshacer o ascender.
5. **`assistant`** no existe en 1.02i.
6. **`emblem`** debería exigir 32 bytes, y **`notice`**, un tope. El escudo viejo puede ser nulo: se guarda aparte, después de crear.
7. **Número de gremio:** viaja en 16 bits en el protocolo original (32 con MyDll) y la clave es `bigint`. Hace falta uno corto en memoria, como OpenMU (`GuildServer.cs:1017`).
8. **Importador:** el maestro sale de `Guild.G_Master`; `G_Level` queda nulo en los miembros. Faltan los puntajes nulos o −1 y los miembros sin personaje.
9. **«Guardado»** no nombra los gremios.

Está bien: un gremio por personaje, nombres sin distinguir mayúsculas y claves en lugar de nombres.

## Sin comprobar
- **Si hay gremios que migrar:** la copia del 2026-10-16 tiene 0 filas en `Guild` y en `GuildMember`.
- Los errores de la sección 4 no se reprodujeron jugando.
