# Protocolos por versión: cómo se guardan y se documentan

**Estado: propuesta del 2026-12-16, sin aprobar.** No trae código. Las tres decisiones del final son del usuario.

Pedido del usuario (2026-12-16): que todos los protocolos queden bien documentados y guardados por versión de MU y por tipo de protocolo, porque el 1.02i no tiene los mismos paquetes que una season 2 o 3. Que eso sirva para portar el servidor a versiones futuras. Y tomar lo mejor de OpenMU, de los servidores de WoW y de otros parecidos.

## En corto
- **Un perfil por cliente, en una carpeta con su nombre:** `protocols/webzen-1.02i/`. Adentro, una carpeta por tipo de protocolo (`connect`, `game`) y un archivo por mensaje.
- **Cada archivo dice todo lo del paquete:** código, sentido, campos por posición, cuándo se manda, qué provoca, de dónde se sabe y un ejemplo con bytes reales.
- **De esos archivos sale la documentación:** una página por mensaje y un índice por perfil que muestra cuánto falta. Con la opción B, también el código y las pruebas.
- **Portar a otra versión es copiar la carpeta, corregirla contra el cliente nuevo y mirar la diferencia.** El perfil viejo no se toca y sus pruebas siguen dando lo mismo.
- Sigue la [arquitectura D](arquitecturas.md): es su «perfil de protocolo por cliente», con forma concreta. De lo ya escrito, solo puede cambiar la regla 2 de [`paquetes.md`](paquetes.md).

## Qué hay hoy

| | |
|---|---|
| Código | 7 mensajes de la entrada (3 pedidos y 4 respuestas), a mano, en `crates/protocol/src/login.rs`. El nombre no dice de qué versión son |
| Documentación | [`evidencia/connectserver.md`](evidencia/connectserver.md) y 18 archivos `.hex`. Es investigación, no una referencia por paquete |
| El cliente de hoy | Lo que agrega FoxAnti vive aparte, en `crates/obfuscation`, y se puede apagar |
| Lo que falta | El cliente 1.02 lee 211 códigos del GameServer y manda 8 que no lee (tabla de MuRet, `GameServerOpcodes.cpp`, 219 filas). El GameServer viejo tiene 147 structs y MyDll reescribe 32 mensajes ([`paquetes.md`](paquetes.md)) |

**Reglas ya tomadas que esta propuesta respeta:**
- La generación nombra su protocolo (`protocol = "webzen-1.02i"`) y no lleva número de orden ([`arquitecturas.md`](arquitecturas.md)).
- Ningún código pregunta qué season es (`AGENTS.md`).
- La posición se anota paquete por paquete, y ningún struct se copia a la red ([`paquetes.md`](paquetes.md)).
- Un comentario ocupa una línea (`tests/architecture/tests/comments.rs`). Por eso la documentación de un paquete no puede vivir en el código.
- Nada se crea antes de que haga falta.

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
| **Perfil** | Un cliente tal como es, identificado por su ejecutable. Tiene nombre, no número de orden | `webzen-1.02i`: el `main.exe` 1.02 (`c32bbd5f`), sin FoxAnti |
| **Tipo de protocolo** | Cada conversación distinta de un perfil | `transport`: cabeceras y cifrado, en `profile.toml`. `connect`: con `mu-login`. `game`: con `mu-world` |
| **Mensaje** | Lo que se dice, con un nombre del juego y sin versión | `WorldList` |
| **Paquete** | Cómo viaja ese mensaje en un perfil | `C2 F4 06`, la cantidad en la posición 5 y los mundos desde la 7 |
| **Capa** | Lo que un cliente modificado le cambia a un perfil. No es un perfil | FoxAnti: la lista sale como `F4 02` |

**Por qué separar por tipo:** cambian a ritmos distintos. En OpenMU, de la 0.75 a la season 6, el ConnectServer tiene 11 definiciones y 3 son variantes viejas; el juego tiene 601. Los cifrados son 4 para todas las versiones. wow_messages también versiona la entrada aparte del juego.

### Dónde se guarda

```
protocols/
  webzen-1.02i/
    profile.toml          quién es: el ejecutable, el cifrado y los tipos que tiene
    connect/
      world-list.toml     un mensaje por archivo
      select-world.toml
    game/
      …
  layers/
    foxanti/              qué le cambia a qué perfil; se documenta igual
docs/protocols/
  webzen-1.02i/           las páginas y el índice, que salen de lo de arriba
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

- **`at` es la posición desde el principio del paquete,** como en OpenMU. No se calcula: el cliente 1.02 no alinea ([`paquetes.md`](paquetes.md)).
- **`hole`** es un hueco: se escribe en cero y al leer no se mira.
- **`status`** separa lo comprobado contra el ejecutable o una captura (`verified`) de lo deducido (`inferred`).
- **Cada ejemplo dice de dónde salieron sus bytes.** Son las pruebas: `AGENTS.md` pide que los valores esperados vengan de la evidencia.
- **Lo que no se pueda describir** se escribe a mano, y el archivo lo dice (`manual = true`). Sigue teniendo página y ejemplos.

### Qué sale de ahí
Una página por mensaje, con la tabla de campos, el ejemplo y la evidencia. Y un índice por perfil:

```
webzen-1.02i · game        211 códigos que lee el cliente · 14 descritos · 9 comprobados

| Código   | Mensaje       | Sentido            | Estado     | En el servidor |
| C3 F1 01 | Login         | cliente a servidor | comprobado | sí             |
| C1 F3 00 | CharacterList | servidor a cliente | deducido   | no             |
```

Los datos del boceto son de muestra. El índice es lo que deja ver si «todos los protocolos están documentados».

### Cómo lo usa el código
- `crates/protocol` conserva lo común (cortar el flujo en paquetes) y los mensajes por su significado. Suma un módulo por perfil, que los lee y los escribe.
- `game` y los programas hablan en mensajes. No ven códigos ni versiones.
- Un mensaje que el perfil no tiene, no se manda.
- Elegir el perfil por configuración nace con el segundo perfil. Hoy hay uno y se usa directo.

### Portar a otra versión
1. Copiar la carpeta del perfil más parecido, con el nombre nuevo.
2. Revisar cada mensaje contra el cliente nuevo: marcar los que siguen igual, corregir los que cambiaron, agregar los nuevos y borrar los que ya no están.
3. Regenerar. El índice dice cuánto falta, y `diff -r` entre las dos carpetas es la lista de lo que cambió.
4. Un mensaje nuevo que el juego todavía no sabe decir es un sistema para construir, no un tema del protocolo.

El perfil viejo queda como estaba.

## Las opciones
En las tres hay perfil, carpeta por tipo, una página por mensaje y ejemplos con bytes. Cambia de dónde sale el código.

| | A. Archivos y código a mano | B. Los archivos generan el código | C. El código anotado es la fuente |
|---|---|---|---|
| Qué es | Se escribe el archivo y, aparte, la lectura y la escritura en Rust. Una prueba corre los ejemplos contra el código | Un programa del repositorio lee los archivos y escribe el Rust, las páginas y las pruebas. Es lo que hacen OpenMU y wow_messages | Cada paquete es un struct con atributos (`binrw` o `deku`, ver [`librerias.md`](librerias.md)). La documentación se saca del código |
| Se gana | No hay programa nuevo. Un paquete raro no molesta | Una sola fuente: la documentación no se puede desactualizar. Un paquete nuevo es un archivo. Portar es editar datos. Otros programas pueden leer los mismos archivos | No hay formato ni programa propios. El compilador revisa los tipos |
| Cuesta | Dos lugares para cada paquete, unas 200 veces. Si el archivo y el código difieren en algo que ningún ejemplo toca, nadie avisa | Hay que escribir y mantener el generador, y diseñar el formato. El código generado tiene que cumplir las mismas reglas de clippy | Una dependencia nueva. El texto largo de cada paquete no entra en el código, por la regla de comentarios. Solo sirve para Rust |
| Cambia `paquetes.md` | Poco: el archivo se escribe antes que el código | La regla 2: el código sale del archivo, salvo lo marcado a mano | La regla 2: se anota en vez de escribir |

**A y B usan los mismos archivos.** Se puede empezar por A y pasar a B sin tirar nada. De C a las otras, no.

**Opinión de Claude:** B, construido en la primera tarea de la etapa 2 con los primeros paquetes del juego: el login de 49 bytes, la lista de personajes, la entrada al mundo y caminar. Son los casos difíciles, y ahí se ve si el formato alcanza. Si el generador cuesta más de lo que ahorra, queda A con los mismos archivos. Es una opinión: A es más barata hoy, y C es la que menos cosas propias agrega.

## `WorldCode`
Pregunta que quedó del review de la etapa 1: el código de mundo es un `u16` suelto en cuatro lugares, y `AGENTS.md` pide un tipo propio.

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

**Opinión de Claude:** A, en la misma tarea que le pone el nombre del perfil al módulo, porque esa tarea ya mueve esas constantes. Antes, medir en el `main.exe` qué códigos sabe mostrar: ese es el límite real del perfil.

## Qué queda afuera
- **Los protocolos internos del servidor viejo** (JoinServer, DataServer, ExDB y los avisos por UDP). El servidor nuevo no los habla. Siguen en [`servidores/`](servidores).
- **Un segundo perfil,** y con él cómo se comparte lo que no cambió: copia, compartir la carpeta entera de un tipo, o etiquetas por mensaje. Se elige con el caso real, como ya dice [`arquitecturas.md`](arquitecturas.md).
- **Un disector de Wireshark o que MuRet lea los mismos archivos.** Quedan posibles porque son datos. No se hacen.
- **Un lenguaje de descripción ya hecho.** Kaitai Struct escribe solo en Java y Python (versión 0.11); para Rust hoy no alcanza.

## Cuándo nace cada cosa

| Pieza | Nace cuando |
|---|---|
| `protocols/webzen-1.02i/connect/`, con los 7 mensajes de la entrada, y su índice | Se apruebe esto. Son datos y documentos |
| El generador (B) o la prueba que corre los ejemplos (A) | Primera tarea de la etapa 2, con los primeros paquetes del juego |
| El módulo de Rust con el nombre del perfil, y `WorldCode` | Esa misma tarea |
| `layers/foxanti/` | Se documente la capa para el juego |
| Elegir el perfil por configuración | Exista el segundo perfil |
| Compartir entre perfiles | Exista el segundo perfil |

## Si se aprueba, cambia
- [`paquetes.md`](paquetes.md), regla 2, según la opción elegida.
- El [diseño](2026-12-15-servidor-rust-design.md): el último punto de «Paquetes» y la línea de `protocol` en «Organización del código».
- `AGENTS.md`: una línea que diga que un paquete se describe en `protocols/` antes de programarlo.
- El plan de la etapa 2 empieza por esto.

## Riesgos

| Riesgo | Control |
|---|---|
| El formato no alcanza para un paquete raro | La salida a mano, marcada en el archivo. OpenMU la necesitó en 5 archivos y 6 campos, sobre 619 definiciones |
| El generador cuesta más de lo que ahorra | Se construye con paquetes reales. Si no rinde, queda la opción A con los mismos archivos |
| La documentación queda vieja | Sale de los archivos, y el CI comprueba que regenerar no cambie nada |
| Diseñar de más para otra versión | Hay un solo perfil. Nada del segundo se hace hasta que exista |

## Decisiones del usuario
1. **De dónde sale el código:** A, B o C. Opinión de Claude: B.
2. **Idioma de los textos de cada archivo** («se manda cuando», «qué provoca»). Los nombres van siempre en inglés, porque terminan en el código. En español quedan como el resto de los specs; en inglés los puede leer gente de OpenMU o de otros proyectos. Opinión de Claude: español.
3. **`WorldCode`:** A, B o C, y si se hace ahora o en la etapa 2. Opinión de Claude: A, en la etapa 2.

## Fuentes
- OpenMU: `src/Network/Packets/*.xml`, `PacketDefinitions.xsd`, `Generate*.xslt`, `docs/Packets/`, `src/GameServer/MinimumClientAttribute.cs`, `PlugInTypeExtensions.cs`, `RemoteView/ViewPlugInContainer.cs`, `src/Network/PlugIns/`.
- wow_messages: `wow_message_parser/wowm/`, `wowm_language/src/versioning-with-tags.md`, `README.md`.
- WowPacketParser: `WowPacketParser/Enums/Version/`, `Parsing/ParserAttribute.cs`, las carpetas `WowPacketParserModule.V*`.
- vMaNGOS: `src/shared/Progression.h`. rAthena: `src/config/packets.hpp`, `src/map/clif_packetdb.hpp`.
- minecraft-data: `data/dataPaths.json`.
- Kaitai Struct: [serialización](https://doc.kaitai.io/serialization.html).
- MuRet: `Client/src/game/Session/GameServerOpcodes.cpp` y `Client/docs/research/04-protocolo.md`, en `ealujan/modern-mu-client-season-1` `c77d676`.
