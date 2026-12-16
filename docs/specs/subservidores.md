# Subservidores: PvP, sin PvP y otros

Pedido del usuario (2026-12-15): poder tener subservidores, con y sin PvP, sin duplicar programas ni datos.

## Decisión
**2026-12-16, el usuario: reiniciar uno no puede desconectar a los de los otros.** Es la opción B: cada subservidor corre aparte, sobre la misma base.

- **Es el mismo programa, abierto varias veces.** Uno por entrada de la lista. No hay carpetas copiadas.
- **Los datos del juego son una sola carpeta.** Cada subservidor tiene un archivo chico con lo suyo:

```toml
# worlds/vip.toml — datos de muestra
id       = 3
name     = "VIP"
port     = 55903
pvp      = false
requires = { vip = 1 }
```

- **Las cuentas, los personajes, los baúles y los gremios son de todos.** Un personaje no puede estar en dos a la vez: lo impide la sesión única (`account_sessions`).
- **No hacen falta canales dentro de un programa** (opción A). Se agregan si algún día hay muchos subservidores chicos y la memoria molesta.

### Qué cruza de uno a otro
**El usuario (2026-12-16): estando en el 1 se tiene que poder hablar con alguien del 4.** Cruzan:

| | Hoy | Acá |
|---|---|---|
| Mensaje privado | No | **Sí** |
| Chat de gremio, y el de alianza por el mismo camino | No | **Sí** |
| Altas, bajas, puntaje, aviso y conectados del gremio | Sí ([`exdb.md`](servidores/exdb.md)) | Sí |
| Dueño del castillo | Cada GameServer lo lee de la base | Sí |
| Chat común, grupo y comercio | No | No: hace falta estar en el mismo mapa |

En OpenMU el chat de gremio y de alianza cruza, pero **el mensaje privado no**: contesta que no encontró al personaje (`ChatMessageWhisperProcessor.cs`). ToCloud9 cruza los dos.

**Propuesta: avisar por la misma base** (`NOTIFY` de PostgreSQL), sin otro programa.
- **Cambios de gremio:** [se entregan cuando la operación se confirma, y en orden](https://www.postgresql.org/docs/18/sql-notify.html), así que nadie se entera de algo que no pasó. El aviso dice qué cambió, y cada mundo lo lee de la base.
- **Mensajes:** van en el aviso mismo, y no se guardan. La sesión dice en qué mundo está cada personaje (`account_sessions.character_id`); si no está en ninguno, se contesta «no está conectado», como hoy.
- **Si a un mundo se le corta la conexión con la base,** [pierde los avisos de ese rato](https://docs.rs/sqlx/latest/sqlx/postgres/struct.PgListener.html). Al volver recarga los gremios; los mensajes de ese rato se pierden.
- No se midió con mucho chat. Si llegara a molestar, los mensajes pasan a una conexión directa entre mundos, y lo demás queda igual.

### Reiniciar uno
1. Cuenta regresiva para los de ese subservidor, como en WoW.
2. No entra nadie más, y en la lista aparece cerrado.
3. Se guarda lo pendiente, se borran sus sesiones y se apaga.
4. Al volver, borra solo sus propias sesiones y aparece en la lista.

**Lo que sigue siendo común:** la base. Si se cae, se frenan todos. Y si una versión nueva cambia tablas de una forma que la anterior no entiende, hay que reiniciarlos a todos.

### Cómo lo hacen los demás

| | Reiniciar uno | Mismos personajes en todos | Qué hace falta |
|---|---|---|---|
| **AzerothCore, TrinityCore** | No toca a los otros | **No.** Cada reino tiene su base de personajes | Un programa y una base por reino |
| **[ToCloud9](https://github.com/walkline/ToCloud9)** (`7fa8f2c`) | No toca a los otros, **y los del reiniciado tampoco se desconectan**: un intermediario espera y los pasa a otro | Sí | 11 programas propios, más NATS y Redis. Banco de gremio y arenas sin hacer. [AzerothCore](https://www.azerothcore.org/wiki/cluster-mode) lo llama experimental |
| **OpenMU repartido** | No toca a los otros | Sí | Un programa central, más Dapr y RabbitMQ. Lo marcan experimental |
| **Hoy** | No toca a los otros | Sí | Un GameServer y su carpeta, más cuatro programas |

**Por qué no se puede usar lo de WoW tal cual:** dos mundos sobre la misma base de personajes se pisan. Al arrancar, cada uno marca a **todos** como desconectados (AzerothCore `Main.cpp:522`, TrinityCore `Main.cpp:691`), y numera los ítems desde el más alto que encontró, en su propia memoria (`ObjectMgr.cpp:7718`): los dos darían el mismo número. Acá no pasa: cada mundo borra solo sus sesiones, y el identificador del ítem es único sin ponerse de acuerdo.

**Qué se toma de cada uno:** de WoW, la cuenta regresiva; de OpenMU, un proceso por servidor con la misma base; de ToCloud9, la idea de **pasar a la gente a otro subservidor antes de reiniciar**, para más adelante. El cliente tiene con qué (`B1`), sin probar.

## El asedio
**Decidido por el usuario (2026-12-16): la opción 1, en un subservidor fijo. El salto automático (la 2) se ve después.**

### Cómo lo hace OpenMU
- **Un solo castillo por base:** una ficha con dueño, impuestos y tesoro (`CastleSiegeData.cs`).
- **Pero cada servidor corre su propio asedio** (`CastleSiegePlugIn.cs`), y todos guardan en esa ficha. Con dos servidores con el mapa del castillo, gana el que guarda último. Sus pruebas aclaran que apuntan a un solo servidor (`docs/CastleSiegeTesting.md`).
- **Para juntar a todos, comparte el mapa:** se deja en un solo servidor, y el que entra desde otro aparece ahí sin desconectarse. [Solo anda si todos corren en el mismo proceso](https://github.com/MUnique/OpenMU/blob/master/docs-website/docs/admin-panel/servers.md). Separados haría falta que el cliente cambie de servidor, y no lo tienen hecho. El autor avisa que en el servidor original ese cambio daba demoras y permitía duplicar ítems ([#818](https://github.com/MUnique/OpenMU/issues/818)).
- **Opciones que trae:** prendido o no, calendario de cada fase, nivel (200) y miembros (20) para anotarse, atacantes (3), segundos en la corona (30), impuestos, cuota de Land of Trials, precios y mejoras de puertas y estatuas, premio por participar. Desde el panel: forzar una fase, poner dueño, reiniciar el ciclo, sacar una inscripción.

**En el MU oficial:** [un solo castillo por grupo de servidores](https://muonline.webzen.com/en/gameinfo/guide/detail/118), y el dueño cobra impuestos de todo el grupo.
**Hoy en el repack:** se prende en cada GameServer (`city_war`, en `city_war.cpp:64`) y todos usan la misma base: con dos prendidos, el mismo problema que OpenMU.

### Opciones acá

| | Se gana | Cuesta |
|---|---|---|
| **1. En un subservidor fijo.** El que quiere ir, entra a ese por la lista | Un dueño para todos. Anda sin probar nada nuevo del cliente | Hay que salir y volver a entrar con la contraseña |
| **2. Igual, con salto.** Al ir a Loren, el cliente pasa solo a ese subservidor, y vuelve al salir (`B1`) | Lo más cómodo. Es para lo que Webzen hizo ese paquete | Hay que probarlo con el cliente. Guardar antes de saltar, por lo que avisa OpenMU |
| **3. Uno por subservidor** | Cada uno con su dueño; nadie se mueve | Divide a los gremios, y multiplica premios e impuestos |

Pasar de la 1 a la 2 no obliga a rehacer nada: cambia solo cómo se llega.

**En la 1 y la 2:**
- Se elige con una línea en el archivo del subservidor. Tiene que ser uno donde pueda entrar cualquiera, no el VIP.
- Loren y Land of Trials existen solo ahí, y ahí siempre se puede pelear, aunque el subservidor sea sin PvP.
- Los impuestos se cobran en todos y van al mismo tesoro.
- Ese día se junta todo el mundo en un programa: hay que medirlo antes.

## Los otros eventos
**Decidido por el usuario (2026-12-16): como OpenMU.** Cada evento dice en qué subservidores corre: todos, cada uno con el suyo, o solo algunos.

### Cómo lo hacen los demás
- **OpenMU:** cada evento tiene una lista de servidores donde corre (`PeriodicTaskConfiguration.AllowedServerIds`). Vacía quiere decir en todos, cada uno con el suyo. También elige si el mapa es uno para todos, uno por grupo o uno por jugador (`MiniGameMapCreationPolicy`). Crywolf corre en un solo servidor y su resultado vale para todos (`CrywolfContext.cs`).
- **MU oficial:** las guías no lo dicen. Una lo deja ver: [Chaos Castle](https://muonline.webzen.com/en/gameinfo/guide/detail/37) abría 4 veces por día en los canales comunes y 8 en los dorados, y el White Wizard solo aparecía en los dorados. ~O sea, por canal, con horarios distintos. Aparte, un [Chaos Castle para varios servidores](https://muonline.webzen.com/en/gameinfo/guide/detail/164) corría en un servidor propio.
- **Hoy:** cada GameServer hace los suyos. Blood Castle y Devil Square se configuran en `commonserver.cfg`, que es común a todos. Chaos Castle lo agrega MyDll y se prende en el `mx_config.ini` de cada GameServer.

### Cómo queda
Cada evento tiene su archivo, y ahí dice dónde corre. Se cambia con `reload`.

```toml
# events/blood_castle.toml — datos de muestra
worlds = "all"                  # uno por subservidor
# worlds = ["principal"]        # uno solo para todos
times  = ["00:30", "02:30"]

[world.vip]                     # opcional: lo que cambia en ese subservidor
times  = ["00:30", "01:30", "02:30"]
```

- **Con uno solo para todos,** el aviso de que abre sale en todos los subservidores y dice dónde es. Para ir hay que entrar a ese, como en el asedio; cuando se pruebe el salto, lleva solo.
- **Entradas por día: sin tope,** como hoy y como OpenMU: no encontré uno en ninguno de los dos. Con horarios distintos, alguien podría ir cambiando de subservidor para entrar a más. Si molesta, se agrega un tope por personaje, contado en la base para todos.

**Para arrancar:** Blood Castle, Devil Square, Chaos Castle e invasiones, uno por subservidor, como hoy y como trae OpenMU. Los lugares son pocos (hoy, 15 por puente en Blood Castle y 70 por nivel en Chaos Castle): uno solo para todos podría dejar gente afuera. El asedio, uno solo.

## Asesinos en un subservidor sin PvP
Siguiendo a OpenMU, **juegan normal**: nadie puede atacar a otro jugador, y nada más. Cada evento dice si deja entrar asesinos (`ArePlayerKillersAllowedToEnter`). Es una diferencia con el 1.02i, donde tampoco pueden atacar a los monstruos (`ObjAttack.cpp:214`).

**No copiar cómo lo comprueba OpenMU.** Por lo que se lee en `Player.cs:867`, con el PvP apagado solo frena el golpe si el que lo recibe está en un evento que no permite matar. En un mapa común no lo frena, y adentro de ese evento frena también a los monstruos. No se probó corriéndolo. Acá la regla mira a los dos: si son jugadores y el mapa no permite pelear, no hay daño.

## Qué falta decidir
Qué puede cambiar un subservidor además del PvP, el permiso y los eventos: experiencia, premios, nivel.

# Lo que se comparó antes de decidir
Hechos y opciones, como se le presentaron al usuario. El orden no significa nada.

## Cómo se hace hoy
Cada subservidor es **un GameServer entero, en otra carpeta**: otro proceso, otro puerto, otras cuatro conexiones (JoinServer, DataServer, ExDB y CustomDB), y todos los mapas y monstruos cargados otra vez.

Lo propio de cada uno son **cuatro valores** en `Serverinfo.dat` (`GameMain.cpp:970-981`, `1035`): nombre, código, `NonPK` y si usa una lista de cuentas permitidas. Los demás, unos cien, salen de `commonserver.cfg` y sus archivos, que son comunes: para que un subservidor tenga otra experiencia u otros premios, hay que duplicar también la carpeta de datos.

`NonPK = 1` cambia tres cosas (`ObjAttack.cpp:194`, `214`; `JSProtocol.cpp:115`): nadie puede atacar a otro jugador, un asesino no puede atacar ni a los monstruos, y no se controla la edad.

## Cómo lo hacen los demás

| | Cómo | Dónde se ve |
|---|---|---|
| **OpenMU** | Un subservidor es una ficha: número, nombre, experiencia, PvP sí o no, requisitos para entrar y su puerto. Todos corren en un proceso, con las mismas reglas y los mismos personajes. Cada uno tiene sus propias copias de los mapas. También se pueden repartir en varios procesos | `GameServerDefinition.cs`; `Player.cs:867` |
| **AzerothCore, TrinityCore** | El reino entero tiene un tipo: normal, PvP, o todos contra todos. Otro tipo es otro reino, con otros personajes | `GameType` en `worldserver.conf.dist` |
| **TrinityCore** | **El mismo mapa puede estar abierto varias veces en un proceso.** La clave es mapa más número de copia; algunos mapas usan una copia por bando | `MapManager.cpp:246-253` |
| **TrinityCore, versión actual del juego** | El jugador prende o apaga el PvP, solo en la ciudad y fuera de combate | `Player.cpp:31008` |
| **WoW oficial** | Desde 2018 el «modo guerra» lo elige cada jugador, en la ciudad. Quien lo tiene solo se cruza con otros que lo tienen. Da 10% más de experiencia y oro | [Blizzard](https://worldofwarcraft.blizzard.com/en-us/news/21901729/), [soporte](https://support.blizzard.com/article/000171707) |
| **Guild Wars 2** | Abre otra copia de un mapa cuando se llena, sola | [ArenaNet](https://www.guildwars2.com/en/news/introducing-the-megaserver-system/) |

## Qué permite el cliente 1.02i
Leído en el cliente, a través de MuRet. No se probó jugando.

- **La lista:** agrupa por código (`código / 20`) y numera adentro del grupo. El servidor manda códigos y carga, no nombres.
- **«(Non-PVP)» lo decide el cliente,** por el número: el 1 y el 15 de cada grupo, menos el primer grupo de la pantalla (`0x447c70`).
- **Con FoxAnti no aparece nunca.** FoxAnti corre los códigos, y ninguno de los 21 que funcionan (0 a 20) cae en esos lugares. Calculado, no visto.
- **Al entrar, el cliente no dice qué eligió.** Se sabe por el puerto al que se conecta: cada subservidor necesita el suyo, aunque sea el mismo programa.
- **Puede saltar a otra dirección sin volver a pedir la contraseña** (`B1 00` y `B1 01`, pensados para el asedio). El GameServer de hoy no los usa.

## Opciones

### A. Canales dentro de un solo programa
`mu-world` abre varios canales. Cada uno tiene un nombre, un puerto, sus reglas y sus copias de los mapas. Las cuentas, los personajes, los baúles, los gremios y el castillo son de todos. Como OpenMU en un proceso.

```toml
# Datos de muestra
[[channel]]
code = 0
name = "Principal"
port = 55901
pvp  = true

[[channel]]
code = 1
name = "Sin PvP"
port = 55902
pvp  = false

[[channel]]
code = 2
name = "VIP"
port = 55903
pvp  = false
experience = 1.5
required_level = 200
```

- **Se gana:** un subservidor nuevo son unas líneas. Un solo lugar para los datos. Gremios y chat entre canales sin avisos por red. Se puede cambiar de canal sin desconectarse, moviendo al jugador a la copia del mapa de otro canal (por probar con el cliente).
- **Cuesta:** todos comparten el techo y los reinicios del programa. Cada canal carga sus monstruos.

### B. Canales repartidos en varios programas
Lo mismo, pero cada `mu-world` atiende uno o más canales, con una sola base. Como OpenMU repartido.

- **Se gana:** se reinicia un programa sin tocar los otros. Más techo, y se puede usar más de una máquina.
- **Cuesta:** avisar entre programas los cambios de gremio, alianza, chat y conectados. Decidir cuál tiene el castillo. Cambiar de canal entre programas necesita `B1` o volver a la lista.

### C. El PvP lo elige cada jugador
Sin subservidores para esto. El jugador lo prende o apaga en la ciudad, con un comando o un NPC, porque el cliente no tiene un botón. Dos formas:

| | Se gana | Cuesta |
|---|---|---|
| C1. Todos en el mismo mapa, y solo se atacan los que lo tienen prendido | La gente no se divide | Un jugador sin PvP puede molestar a uno que sí, sin riesgo: ocupar lugares, sacarle monstruos |
| C2. Dos copias de cada mapa, como el WoW oficial | Cada uno ve solo a los suyos | Divide a la gente, igual que un subservidor |

- **En las dos:** es lo más distinto del 1.02i, donde eso se elige en la lista.

### D. El PvP depende del mapa
Algunos mapas, o algunas zonas, son PvP y otros no.

- **Se gana:** todos juntos, y quien quiere pelear sabe a dónde ir.
- **Cuesta:** no se puede jugar todo el contenido de las dos formas, salvo con copias. Distinto del 1.02i.

**Se pueden combinar.** A y D, por ejemplo: canales con distinta regla general, y mapas que siempre son PvP. A se puede empezar y después pasar a B. Abrir copias cuando un mapa se llena sirve con cualquiera, y es otro tema.

## Qué cambia en el resto

| | A | B | C | D |
|---|---|---|---|---|
| Duplicar programas o datos | no | programas sí, datos no | no | no |
| Se ve en la lista del cliente | sí | sí | no | no |
| Otra experiencia u otros premios por subservidor | sí | sí | no | por mapa |
| Reiniciar uno solo | no | sí | no hay | no hay |
| Un mapa abierto varias veces | sí | sí, uno por programa | solo C2 | no |
| Tablas nuevas | ninguna | avisos entre programas | una columna | ninguna |

**Cambiar de canal no puede duplicar ítems:** en todas, el personaje termina de guardar antes de entrar al otro lado.
