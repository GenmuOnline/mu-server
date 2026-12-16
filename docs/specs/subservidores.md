# Subservidores: PvP, sin PvP y otros

Pedido del usuario (2026-12-15): poder tener subservidores, con y sin PvP, sin duplicar programas ni datos. Hechos y opciones, sin recomendación. El orden no significa nada.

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

## Qué falta decidir
1. Cuál de las opciones, o qué combinación.
2. Qué puede cambiar un subservidor además del PvP: experiencia, premios, nivel para entrar, VIP, eventos.
3. Si el castillo y los eventos son uno para todos, o uno por subservidor.
4. Si se puede cambiar sin salir a la lista.
5. Qué pasa con un asesino en un subservidor sin PvP. Hoy no puede ni atacar monstruos.
