# Protocolos por versión: cómo se guardan y se documentan

**Estado: propuesta del 2026-12-16, con sus tres decisiones tomadas por el usuario ese día:** el código sale de los archivos, los textos van en español, y `WorldCode` solo identifica y se hace en la etapa 2. Lo demás lo propone Claude. No trae código.

Pedido del usuario (2026-12-16): que todos los protocolos queden bien documentados y guardados por versión de MU y por tipo de protocolo, porque el 1.02i no tiene los mismos paquetes que una season 2 o 3. Que eso sirva para portar el servidor a versiones futuras. Y tomar lo mejor de OpenMU, de los servidores de WoW y de otros parecidos.

## En corto
- **Un perfil por cliente, en una carpeta con su nombre:** `protocols/custom-1.02.09/`. Adentro, una carpeta por tipo de protocolo (`connect`, `game`) y un archivo por mensaje.
- **Cada archivo dice todo lo del paquete:** código, sentido, campos por posición, cuándo se manda, qué provoca, de dónde se sabe y un ejemplo con bytes reales.
- **De esos archivos sale todo lo demás:** el código que lee y escribe, las pruebas, una página por mensaje y un índice por perfil que muestra cuánto falta.
- **Portar a otra versión es copiar la carpeta, corregirla contra el cliente nuevo y mirar la diferencia.** El perfil viejo no se toca y sus pruebas siguen dando lo mismo.
- Sigue la [arquitectura D](arquitecturas.md): es su «perfil de protocolo por cliente», con forma concreta.

## Qué hay hoy

| | |
|---|---|
| Código | 7 mensajes de la entrada (3 pedidos y 4 respuestas), a mano, en `crates/protocol/src/login.rs`. El nombre no dice de qué versión son |
| Documentación | [`evidencia/connectserver.md`](evidencia/connectserver.md) y 18 archivos `.hex`. Es investigación, no una referencia por paquete |
| El cliente de hoy | Lo que agrega FoxAnti vive aparte, en `crates/obfuscation`, y se puede apagar |
| Lo que falta | El cliente 1.02 lee 211 códigos del GameServer y manda 8 que no lee (tabla de MuRet, `GameServerOpcodes.cpp`, 219 filas). El GameServer viejo tiene 147 structs y MyDll reescribe 32 mensajes ([`paquetes.md`](paquetes.md)) |

**Reglas ya tomadas que esta propuesta respeta:**
- La generación nombra su protocolo (`protocol = "custom-1.02.09"`) y no lleva número de orden ([`arquitecturas.md`](arquitecturas.md)).
- Ningún código pregunta qué season es (`AGENTS.md`).
- La posición se anota paquete por paquete, y ningún struct se copia a la red ([`paquetes.md`](paquetes.md)).
- Un comentario ocupa una línea (`tests/architecture/tests/comments.rs`). Por eso la documentación de un paquete no puede vivir en el código.
- Nada se crea antes de que haga falta.

## Nombres de perfiles

Un protocolo oficial usa `mu-XX.YY.ZZ` con una versión de lanzamiento verificada. Quien mantiene un protocolo propio o modificado elige su número bajo `custom-XX.YY.ZZ`. El perfil del repack usa `custom-1.02.09` para reflejar el valor `10209` observado en el saludo y el login. Su módulo de Rust es `custom_1_02_09`.

La generación `season-1` selecciona `custom-1.02.09`. Al iniciar, el servidor convierte el alias `webzen-1.02i` al ID canónico para admitir manifiestos de generación ya desplegados. Un perfil desconocido o incompatible produce un error de configuración.

La proyección de inventario, equipo y apariencia vive dentro del perfil receptor. Ese perfil decide cómo representar sockets, 380 y refinamientos en sus bytes; el modelo conserva las propiedades semánticas del objeto sin fijar su codificación de cliente.

## Cómo lo resolvieron otros
Leído en el código de cada proyecto el 2026-12-16. De los GPL se toman ideas, nunca código.

| Proyecto | Dónde está escrita la versión | Lo que no cambió entre versiones | Dónde se corta |
|---|---|---|---|
| **OpenMU** `7dd03ea` (MIT) | En el **nombre** del paquete: `ConnectionInfoRequest075`. El XML no tiene un campo de versión. Cuál usa cada cliente lo dice el código: `[MinimumClient(season, episodio, idioma)]`, y gana el más alto que el cliente alcance | No lleva sufijo: es de la season 6 | La página de un paquete no dice de qué versión es. Las versiones van en una sola línea. 47 códigos tienen más de una definición (117 de las 619) |
| **wow_messages** `ca78c57` (MIT o Apache, Rust) | En cada definición: `versions = "1.12 2.4.3"`. La entrada va aparte: `login_versions` | El mismo nombre se declara otra vez para la otra versión, y el compilador rechaza que dos se pisen | Es un lenguaje propio, con su compilador. 1.038 mensajes en 1.389 declaraciones |
| **WowPacketParser** `68949b5` (GPL) | El mensaje tiene nombre, y cada versión trae su tabla de nombre a número (111 tablas). Cada lector lleva un rango «desde, hasta» | Un rango sobre versiones ordenadas, y condiciones dentro del lector | Necesita un orden. Las condiciones quedan repartidas |
| **vMaNGOS** `89a0aef` (GPL) | Una constante al compilar: `SUPPORTED_CLIENT_BUILD` | `#if` | 967 líneas con esa condición, en 166 archivos. Un programa por versión |
| **rAthena** `1c33058` (GPL), de Ragnarok | La fecha del cliente, al compilar: `PACKETVER` | `#if PACKETVER >=` | 170 veces solo en la tabla de paquetes |
| **CMaNGOS** y **TrinityCore** (GPL) | Un repositorio por expansión (`mangos-classic`, `-tbc`, `-wotlk`, `-cata`) o una rama (`3.3.5`, `master`, `cata_classic`, `wotlk_classic`) | No se comparte: se copia | Cada arreglo se hace una vez por copia |
| **minecraft-data** `b06b0d8` | Una carpeta por versión, con su `protocol.json`. Un archivo dice qué carpeta usa cada versión para cada tipo de dato | Se comparte la carpeta entera: 72 versiones usan 59 carpetas de protocolo | Entre carpetas hay copia |

**Qué generan a partir de sus definiciones.** OpenMU: el código que lee y escribe, una página por paquete (619) y pruebas de largo. wow_messages: las crates de Rust, la documentación, un JSON para otros lenguajes y el disector de Wireshark; además trae 197 pruebas con bytes escritas al lado de la definición. Los dos dejan una salida para lo que no se puede describir: OpenMU tiene 5 archivos a mano y 6 campos marcados «a medida»; wow_messages, una carpeta `manual/`.

### Qué se toma de cada uno

| De | Se toma | No se toma |
|---|---|---|
| OpenMU | El paquete como dato, con la posición de cada campo, «se manda cuando» y «qué provoca». Una página por paquete. La lógica dice «mostrar ítem» y el perfil elige los bytes | La versión en el nombre. Las versiones en una línea |
| wow_messages | La versión escrita en el dato. La entrada versionada aparte del juego. Las pruebas con bytes al lado de la definición. La salida a mano | Un lenguaje propio |
| WowPacketParser | Nombre por lo que significa, número por versión | Condiciones por versión dentro del código |
| TrinityCore y AzerothCore | La tabla que dice en qué estado de la conexión vale cada pedido. Ya está en el [diseño](2026-12-15-servidor-rust-design.md) | Una rama por expansión |
| minecraft-data | Una carpeta completa por versión. Compartir por entero, no por pedazos. Datos que otro lenguaje puede leer | |
| vMaNGOS y rAthena | | La versión como constante al compilar |

Los que ordenan las versiones en una línea (OpenMU, WowPacketParser, vMaNGOS, rAthena) no sirven acá: un repack no está en esa línea, y la arquitectura D ya lo descartó.

## La propuesta

### Las palabras

| Palabra | Qué es | Ejemplo |
|---|---|---|
| **Perfil** | Un cliente tal como es, identificado por sus ejecutables. Tiene nombre, no número de orden | `custom-1.02.09`: los dos `main.exe` 1.02 del laboratorio, `c32bbd5f` y `2f16a9c6`, que tienen las mismas instrucciones y distintas constantes (investigación de MuRet). Sin FoxAnti |
| **Tipo de protocolo** | Cada conversación distinta de un perfil | `transport`: cabeceras y cifrado, en `profile.toml`. `connect`: con `mu-login`. `game`: con `mu-world` |
| **Mensaje** | Lo que se dice, con un nombre del juego y sin versión | `WorldList` |
| **Paquete** | Cómo viaja ese mensaje en un perfil | `C2 F4 06`, la cantidad en la posición 5 y los mundos desde la 7 |
| **Capa** | Lo que un cliente modificado le cambia a un perfil. No es un perfil | FoxAnti: la lista sale como `F4 02` |

**Por qué separar por tipo:** cambian a ritmos distintos. En OpenMU, de la 0.75 a la season 6, el ConnectServer tiene 11 definiciones y 3 son variantes viejas; el juego tiene 601. Los cifrados son 4 para todas las versiones. wow_messages también versiona la entrada aparte del juego.

### Dónde se guarda

```
protocols/
  custom-1.02.09/
    profile.toml          quién es: el ejecutable, el cifrado y los tipos que tiene
    connect/
      world-list.toml     un mensaje por archivo
      select-world.toml
    game/
      …
  layers/
    obfuscation/          qué le cambia FoxAnti a qué perfil; se documenta igual
docs/protocols/
  custom-1.02.09/           las páginas y el índice, que salen de lo de arriba
```

### Qué dice cada archivo
Boceto con un mensaje que ya existe. El formato final se cierra con los primeros paquetes del juego.

```toml
message   = "WorldList"
direction = "server-to-client"
header    = "C2"
code      = 0xF4
subcode   = 0x06
status    = "verified"
sent_when = "El cliente pidió la lista con F4 02."
effect    = "El cliente muestra los mundos, agrupados por código / 20."
evidence  = ["main.exe 0x4c1860", "docs/specs/evidencia/connectserver.md"]

[[field]]
at   = 5
type = "u16-be"
name = "count"

[[field]]
at    = 7
type  = "list"
name  = "worlds"
count = "count"

  [[field.each]]
  at   = 0
  type = "u16-le"
  name = "code"

  [[field.each]]
  at   = 2
  type = "u8"
  name = "load"

  [[field.each]]
  at   = 3
  type = "hole"

[[example]]
source = "tests/fixtures/connectserver/server-world-list-client.hex"
bytes  = "C2 00 0B F4 06 00 01 00 00 00 00"
value  = { worlds = [{ code = 0, load = 0 }] }
```

- **Los textos van en español y los nombres en inglés** (decidido por el usuario): los nombres terminan en el código.
- **`at` es la posición desde el principio del paquete,** como en OpenMU. No se calcula: el cliente 1.02 no alinea ([`paquetes.md`](paquetes.md)).
- **`hole`** es un hueco: se escribe en cero y al leer no se mira.
- **`status`** separa lo comprobado contra el ejecutable o una captura (`verified`) de lo deducido (`inferred`).
- **Cada ejemplo dice de dónde salieron sus bytes.** Son las pruebas: `AGENTS.md` pide que los valores esperados vengan de la evidencia.
- **Lo que no se pueda describir** se escribe a mano, y el archivo lo dice (`manual = true`). Sigue teniendo página y ejemplos.

### Qué sale de ahí
Una página por mensaje, con la tabla de campos, el ejemplo y la evidencia. Y un índice por perfil:

```
custom-1.02.09 · game        211 códigos que lee el cliente · 14 descritos · 9 comprobados

| Código   | Mensaje       | Sentido            | Estado     | En el servidor |
| C3 F1 01 | Login         | cliente a servidor | comprobado | sí             |
| C1 F3 00 | CharacterList | servidor a cliente | deducido   | no             |
```

Los datos del boceto son de muestra. El índice es lo que deja ver si «todos los protocolos están documentados».

### El generador
Que exista lo decidió el usuario, con la opción B. Cómo es, lo propone Claude, y se cierra en el plan.

- **Es un programa del repositorio que se usa al desarrollar.** Lee `protocols/` y escribe archivos. No corre en el servidor, y `crates/protocol` sigue sin tocar archivos.
- **No suma dependencias:** usa `toml` y `serde`, que el proyecto ya tiene.
- **Lo que escribe se guarda en el repositorio,** como hacen OpenMU y wow_messages: el Rust en `crates/protocol` y las páginas en `docs/protocols/`. Así el código generado se lee y se revisa como cualquier otro.
- **El CI lo vuelve a correr y falla si algo cambia.** Hoy un cambio que solo toca `.md` no corre el trabajo de Rust: la tarea que crea el generador suma `docs/protocols/` a lo que lo dispara.
- **Genera solo lo que el servidor usa:** leer lo que manda el cliente y escribir lo que manda el servidor.
- **El código generado cumple las reglas del escrito a mano:** las de clippy, sin `unsafe`, errores que dicen qué falló y con qué, y la regla 3 de [`paquetes.md`](paquetes.md) para huecos y largos.
- **Antes de escribir, revisa los archivos:** que dos campos no se pisen, que entren en el largo, que exista el campo de cantidad de una lista, y que un perfil no tenga dos mensajes con el mismo código y sentido.
- **De cada ejemplo sale una prueba:** los bytes de un pedido se leen y dan esos valores; los valores de una respuesta se escriben y dan esos bytes.
- **Lo marcado `manual = true` no genera código.** Genera la página y las pruebas, que corren contra el código escrito a mano.
- Es un programa nuevo: entra en la tabla de arquitectura de `AGENTS.md` en la tarea que lo crea.

### Cómo lo usa el código
Propuesta de Claude, sobre cómo lo separa OpenMU.

- `crates/protocol` conserva lo común: las cabeceras y cortar el flujo en paquetes.
- **Por perfil, un módulo generado:** un tipo por paquete, con sus campos tal como viajan; el código que lo lee o lo escribe; y la tabla que dice qué pedido es cada código.
- **El paso entre esos tipos y lo que el juego quiere decir se escribe a mano, por perfil.** Ahí queda lo que no es posición: cómo se arma un ítem en 7 bytes, o qué `WorldCode` es un número. OpenMU hace lo mismo: genera los paquetes, y escribe a mano el plugin de cada versión que los llena.
- **Los archivos no nombran tipos del juego.** Solo tipos de campo y listas de valores declaradas en los mismos archivos.
- `game` no ve paquetes, códigos ni versiones. `mu-login` usa directo los tipos del perfil, porque en la entrada el paso es casi uno a uno.
- **El nombre del mensaje es lo que comparten dos perfiles:** `WorldList` se llama igual en los dos, aunque viaje distinto. Por ese nombre se comparan.
- Un mensaje que el perfil no tiene, no se manda.
- Elegir el perfil por configuración nace con el segundo perfil. Hoy hay uno y se usa directo.

### De dónde sale la evidencia
- **No está en este repositorio.** Las capturas del cable, el `main.exe` decompilado y los structs del GameServer están en los repositorios de investigación ([de dónde salen las citas](README.md#de-dónde-salen-las-citas)).
- **Antes de describir un grupo de paquetes, se trae su evidencia acá, como archivos.** Es lo que hizo la etapa 1 con [`evidencia/connectserver.md`](evidencia/connectserver.md) y sus conversaciones. Es la primera tarea del plan.
- **Las capturas del cable pasaron por FoxAnti y por el cifrado.** El ejemplo de un paquete del perfil lleva los bytes sin la capa, y dice de qué captura salió.
- Un paquete sin captura ni lectura del ejecutable queda `inferred` hasta tenerla. Si hace falta capturar con el cliente del usuario, se le pide, como en la tarea 9 de la etapa 1.

### Portar a otra versión
1. Copiar la carpeta del perfil más parecido, con el nombre nuevo.
2. Revisar cada mensaje contra el cliente nuevo: marcar los que siguen igual, corregir los que cambiaron, agregar los nuevos y borrar los que ya no están.
3. Regenerar. El índice dice cuánto falta, y `diff -r` entre las dos carpetas es la lista de lo que cambió.
4. Un mensaje nuevo que el juego todavía no sabe decir es un sistema para construir, no un tema del protocolo.

El perfil viejo queda como estaba.

## Las opciones que se compararon

> **Elegida por el usuario (2026-12-16): la B.**

En las tres hay perfil, carpeta por tipo, una página por mensaje y ejemplos con bytes. Cambia de dónde sale el código.

| | A. Archivos y código a mano | B. Los archivos generan el código | C. El código anotado es la fuente |
|---|---|---|---|
| Qué es | Se escribe el archivo y, aparte, la lectura y la escritura en Rust. Una prueba corre los ejemplos contra el código | Un programa del repositorio lee los archivos y escribe el Rust, las páginas y las pruebas. Es lo que hacen OpenMU y wow_messages | Cada paquete es un struct con atributos (`binrw` o `deku`, ver [`librerias.md`](librerias.md)). La documentación se saca del código |
| Se gana | No hay programa nuevo. Un paquete raro no molesta | Una sola fuente: la documentación no se puede desactualizar. Un paquete nuevo es un archivo. Portar es editar datos. Otros programas pueden leer los mismos archivos | No hay formato ni programa propios. El compilador revisa los tipos |
| Cuesta | Dos lugares para cada paquete, unas 200 veces. Si el archivo y el código difieren en algo que ningún ejemplo toca, nadie avisa | Hay que escribir y mantener el generador, y diseñar el formato. El código generado tiene que cumplir las mismas reglas de clippy | Una dependencia nueva. El texto largo de cada paquete no entra en el código, por la regla de comentarios. Solo sirve para Rust |
| Cambia `paquetes.md` | Poco: el archivo se escribe antes que el código | La regla 2: el código sale del archivo, salvo lo marcado a mano | La regla 2: se anota en vez de escribir |

**A y B usan los mismos archivos.** Se puede empezar por A y pasar a B sin tirar nada. De C a las otras, no.

**Opinión de Claude, antes de la elección:** B. A es más barata hoy, y C es la que menos cosas propias agrega.

**Cómo se hace la B** (propuesta de Claude): el generador se construye al empezar la etapa 2. Primero con los 7 mensajes de la entrada, que ya están comprobados. Enseguida con los primeros del juego: el login de 49 bytes, la lista de personajes, la entrada al mundo y caminar. Son los casos difíciles, y ahí se ve si el formato alcanza. Si el generador cuesta más de lo que ahorra, se le avisa al usuario: queda la opción A con los mismos archivos.

## `WorldCode`
Pregunta que quedó del review de la etapa 1: el código de mundo es un `u16` suelto en el protocolo, la ofuscación y `mu-login`, y `AGENTS.md` pide un tipo propio.

**Hechos**

| Quién pone el límite | Cuánto | Dónde está hoy |
|---|---|---|
| El paquete | 0 a 65.535: son 2 bytes | |
| El ConnectServer original | Arriba de 999 lo toma como mundo 0 (`0x40c35d`) | `HIGHEST_CODE = 999`, en `apps/mu-login/src/config.rs` |
| El `main.exe` 1.02 | Agrupa por código / 20 (`0x4c1860`, investigación de MuRet). **No está medido qué códigos sabe mostrar** | En ningún lado |
| FoxAnti | Solo 0 a 20 vuelven iguales al elegir | `HIGHEST_WORLD_CODE = 20`, en `crates/obfuscation` |

Son tres dueños distintos. El 999 es del servidor viejo, no del cliente ni del paquete.

| Opción | Se gana | Cuesta |
|---|---|---|
| A. `WorldCode` solo identifica. Cada límite lo declara su dueño: el perfil el suyo, la capa el suyo. La configuración les pregunta a los dos, como hoy | No se puede confundir con un puerto o una carga. Sirve igual para otro perfil | El límite se sigue comprobando al leer la configuración, no al crear el valor |
| B. `WorldCode` no se puede crear arriba de 999 | Un código fuera de rango no puede existir | Mete en un tipo común un número que es de un servidor que no se usa. Otro perfil obliga a cambiarlo. El 20 de la capa igual queda aparte |
| C. Dejarlo como `u16` | Nada que hacer | No cumple `AGENTS.md` |

> **Elegida por el usuario (2026-12-16): la A, en la etapa 2.**

Se hace en la tarea que crea el módulo del perfil. Ahí el perfil pasa a declarar su límite, y la configuración se lo pregunta a él y a la capa en vez de tener el 999 escrito. El 20 sigue en la capa.

**El número del perfil:** hay que medir en el `main.exe` decompilado qué códigos sabe mostrar; ese es el límite real. Mientras no esté medido, el perfil declara 999, como hoy, y no cambia qué configuraciones cargan. Si el medido es otro, se anota en `docs/differences.md`.

## Qué queda afuera
- **Los protocolos internos del servidor viejo** (JoinServer, DataServer, ExDB y los avisos por UDP). El servidor nuevo no los habla. Siguen en [`servidores/`](servidores).
- **Un segundo perfil,** y con él cómo se comparte lo que no cambió: copia, compartir la carpeta entera de un tipo, o etiquetas por mensaje. Se elige con el caso real, como ya dice [`arquitecturas.md`](arquitecturas.md).
- **Un disector de Wireshark o que MuRet lea los mismos archivos.** Quedan posibles porque son datos. No se hacen.
- **Un lenguaje de descripción ya hecho.** Kaitai Struct escribe solo en Java y Python (versión 0.11); para Rust hoy no alcanza.

## Cuándo nace cada cosa

| Pieza | Nace cuando |
|---|---|
| La evidencia de los primeros paquetes del juego, traída a este repositorio | Primera tarea de la etapa 2 |
| El generador, con `protocols/custom-1.02.09/connect/` y los 7 mensajes de la entrada | La tarea siguiente. Esos mensajes pasan a salir de sus archivos, y los `.hex` de hoy muestran que los bytes no cambiaron |
| El módulo de Rust del perfil, y `WorldCode` | Esa misma tarea |
| `protocols/custom-1.02.09/game/`, con los primeros paquetes del juego | Enseguida después. Ahí se ve si el formato alcanza |
| `layers/obfuscation/` | Se documente la capa para el juego |
| Elegir el perfil por configuración | Exista el segundo perfil |
| Compartir entre perfiles | Exista el segundo perfil |

## Qué cambia en otros documentos
- **Ya cambiado, con la elección de la B:** la regla 2 de [`paquetes.md`](paquetes.md), el último punto de «Paquetes» del [diseño](2026-12-15-servidor-rust-design.md), y [`librerias.md`](librerias.md), donde `binrw` y `deku` pasan a descartadas.
- **En el PR que crea `protocols/`:** la regla de idioma de `AGENTS.md` suma los textos de esos archivos y sus páginas a lo que va en español. Hoy solo nombra specs y planes.
- **En la tarea que crea el generador:** `AGENTS.md` suma una línea que dice que un paquete se describe en `protocols/` antes de programarlo, y la fila del generador en su tabla. El CI suma el control de lo generado. Antes no, porque hoy esas reglas no se podrían cumplir.
- El plan de la etapa 2 empieza por esto.

## Riesgos

| Riesgo | Control |
|---|---|
| El formato no alcanza para un paquete raro | La salida a mano, marcada en el archivo. OpenMU la necesitó en 5 archivos y 6 campos, sobre 619 definiciones |
| El generador cuesta más de lo que ahorra | Se construye con paquetes reales. Si no rinde, se le avisa al usuario y queda la opción A con los mismos archivos |
| La documentación queda vieja | Sale de los archivos, y el CI comprueba que regenerar no cambie nada |
| Diseñar de más para otra versión | Hay un solo perfil. Nada del segundo se hace hasta que exista |

## Decisiones del usuario
Tomadas el 2026-12-16. En las tres coincidió con la opinión de Claude.

| | Decidido | Lo que se descartó |
|---|---|---|
| De dónde sale el código | **B:** los archivos lo generan | Código a mano (A). Structs anotados con `binrw` o `deku` (C) |
| Idioma de los textos de cada archivo | **Español.** Los nombres, en inglés | Todo en inglés, que podía leer gente de OpenMU o de otros proyectos |
| `WorldCode` | **Solo identifica, y se hace en la etapa 2** | Hacerlo ahora. Un tope de 999 adentro del tipo. Dejarlo como `u16` |

## Fuentes
- OpenMU: `src/Network/Packets/*.xml`, `PacketDefinitions.xsd`, `Generate*.xslt`, `docs/Packets/`, `src/GameServer/MinimumClientAttribute.cs`, `PlugInTypeExtensions.cs`, `RemoteView/ViewPlugInContainer.cs`, `src/Network/PlugIns/`.
- wow_messages: `wow_message_parser/wowm/`, `wowm_language/src/versioning-with-tags.md`, `README.md`.
- WowPacketParser: `WowPacketParser/Enums/Version/`, `Parsing/ParserAttribute.cs`, las carpetas `WowPacketParserModule.V*`.
- vMaNGOS: `src/shared/Progression.h`. rAthena: `src/config/packets.hpp`, `src/map/clif_packetdb.hpp`.
- minecraft-data: `data/dataPaths.json`.
- Kaitai Struct: [serialización](https://doc.kaitai.io/serialization.html).
- MuRet: `Client/src/game/Session/GameServerOpcodes.cpp` y `Client/docs/research/04-protocolo.md`, en `ealujan/modern-mu-client-season-1` `c77d676`.
