# Codificación del texto: qué manda el cliente y cómo leerlo

**Estado: decidido por el usuario el 2026-12-16: la opción D, elegible por servidor, antes de la tarea 14 de la etapa 2.** Es un análisis que pidió él. No trae código. Lo que opina Claude está marcado; lo demás son hechos, con su fuente. Cómo se hace queda en la [tarea 13b del plan](planes/2026-12-16-etapa-2-entrar-y-caminar.md).

Pedido del usuario (2026-12-16): evaluar si se puede usar UTF-8, como hacen OpenMU y los emuladores de WoW. Si no, que cada servidor que se levante pueda elegir su codificación.

## En corto
- **Adentro del servidor y en la base, UTF-8: sí, y ya es así.** Rust y PostgreSQL trabajan en UTF-8.
- **En el cable no elige el servidor: elige el cliente.** El 1.02i manda los bytes de la página de códigos del Windows del jugador, y el paquete no dice cuál es. En un Windows occidental es Windows-1252: «ñ» viaja como `F1`, un byte. En UTF-8 serían dos, `C3 B1`.
- **OpenMU y los emuladores de WoW usan UTF-8 porque su cliente lo manda.** No es una decisión del servidor que se pueda copiar con otro cliente.
- **Leer como UTF-8 lo que manda el 1.02i rompe todo lo que no sea ASCII:** se rechaza, o dos textos distintos quedan iguales.
- **Elegir la codificación por servidor se puede.** Es un valor de la configuración, y `utf-8` es uno de sus valores, para un cliente que lo mande.
- **Hoy el servidor lee solo ASCII, pero al escribir deja salir UTF-8 crudo** (ejecutado). Un aviso con tilde llegaría roto al cliente.
- **Decidido por el usuario (2026-12-16):** la opción D, elegible por servidor. El mecanismo, antes de la tarea 14 de la etapa 2, que manda el primer aviso con texto propio. Qué letras se aceptan en contraseñas y nombres sigue como hoy hasta la tarea 23. Coincidió con la opinión de Claude.

## Hechos

### Qué manda el cliente 1.02i
Sale de la investigación del cliente (`Client/docs/research/12-codificacion.md` y `08-pendientes.md`, en `ealujan/modern-mu-client-season-1` `c77d676`), hecha sobre el `main.exe` `c32bbd5f` en una máquina con XP.

| Hecho | Fuente |
|---|---|
| Las ventanas de texto y el dibujo usan las funciones ANSI de Windows (`GetWindowTextA`, `TextOutA`). El texto es una cadena de bytes | `12-codificacion.md`, «Qué hace el binario» |
| Al arrancar, el programa toma la página ANSI **del sistema** (`GetACP`). No trae una fija | ídem, `6a6c70` y `6a6a2c` |
| En la máquina del laboratorio esa página es la 1252 | ídem, «Estado efectivo» |
| Pegando texto en una ventana del cliente: `é` da `E9`, `€` da `80`, y `漢`, que no existe en la página, da `3F` (un `?`) | ídem, «Entradas discriminantes» |
| Cuenta y contraseña no tienen filtro: hasta 10 bytes, copiados tal cual al `F1 01` | `08-pendientes.md`, P-C549 |
| Los textos del propio cliente (`Text.bmd`): 258 tienen bytes altos. **Ninguno es UTF-8 válido y los 258 son Windows-1252 válidos** | `12-codificacion.md`, «Text.bmd» |
| El paquete fija largos en bytes y no lleva ninguna marca de codificación | ídem |
| **Sin comprobar:** el acento escrito con el teclado (se probó pegando), un Windows de dos bytes por letra (coreano, chino), y esos bytes vistos en el cable contra un servidor | ídem, «Siguen abiertos». El cable es el paso de la tarea 23 |

**Consecuencia:** la página no es del ejecutable, es de la máquina. Dos jugadores con el mismo `main.exe` y distinto Windows mandan bytes distintos para la misma letra, y cada uno ve mal lo que escribió el otro. El original no lo resuelve: da por hecho que todos los jugadores de un servidor tienen la misma página (deducido de que solo copia bytes).

### Qué hacía el servidor original
- **No interpreta el texto: compara y copia bytes.** La contraseña, con `strcmp` (JoinServer, `0x401cea`). El chat, con `strlen` y `memcpy` (GameServer, `0x415b90`).
- **Tenía un valor por servidor, `Language`** (`commonserver.cfg`: 0 Corea, 1 inglés, 2 Japón, 3 China, 4 Taiwán). No convierte texto: elige archivos de nombres y algunas reglas (`ds_namecheck.cpp:287`). El del laboratorio usa 3.
- **La base vieja mezcla páginas:** tablas con orden chino (CP936) en un Windows 1252. No se rompió nada porque **no hay un solo nombre fuera de ASCII** (`database/docs/00_EVIDENCE_PACK.md`, P5).
- La base nueva empieza vacía ([`decisiones-abiertas.md`](decisiones-abiertas.md), punto 3): no hay texto viejo que convertir.

### Qué hace hoy `mu-server`

| | Qué hace | Dónde |
|---|---|---|
| Leer | `Reader::text` y `Reader::secret` rechazan cualquier byte fuera de ASCII (`NotText`) | `crates/protocol/src/profiles/wire.rs:156` y `:174` |
| Escribir | `Writer::text`, `text_to_the_end` y `secret` copian los bytes UTF-8 del `String` y miden el largo en UTF-8. **No comprueban que sea ASCII** | `wire.rs:273`, `:287` y `:310` |
| Consecuencia | Escribir «sesión» en un mensaje de hoy da `73 65 73 69 C3 B3 6E`, y el propio servidor no lo puede volver a leer (ejecutado con `WorldAddress`). El cliente mostraría `sesiÃ³n` (deducido) | Los primeros avisos con texto propio salen en las tareas 14 (la cuenta regresiva al apagar) y 15 (la base no contesta) |
| Contraseña por consola | De 1 a 10 ASCII imprimibles. El hash se hace sobre esos bytes | PR 50, `apps/mu-login/src/accounts.rs:147` y `:177` |
| Nombres de personaje | Un patrón configurable. Hoy, letras y números ASCII | [`reglas-de-nombres-de-jugadores.md`](reglas-de-nombres-de-jugadores.md) |
| Base | No repetir «sin distinguir mayúsculas» es un índice sobre `lower(name)` | [`sql/schema_draft.sql`](sql/schema_draft.sql) |
| Configuración | `[client]` ya dice cómo es el cliente de ese servidor: `obfuscation`, `launcher_version` | `config/mu-login.example.toml` |

### Qué hacen los otros
Leído en el código de cada uno el 2026-12-16.

| Proyecto | Qué manda su cliente | Cómo lo lee el servidor | Qué deja elegir |
|---|---|---|---|
| **OpenMU** `7dd03ea` | UTF-8: MuMain (`4f3c732`), su cliente, usa la misma librería de paquetes y escribe con `Encoding.UTF8` (`ClientLibrary/ConnectionManager.ClientToServer.Custom.cs:55-68`) | Todo texto como UTF-8, fijo en el código generado: 322 líneas con `Encoding.UTF8` y ninguna otra codificación (`ByteSpanExtensions.cs:110-137`, `LogInHandlerPlugIn.cs:65`). Lo inválido pasa a `U+FFFD` (así trabaja .NET; deducido, no ejecutado) | La codificación, no. El patrón de nombres sí, y de fábrica es ASCII: `^[a-zA-Z0-9]{3,10}$` (`GameConfigurationInitializerBase.cs:57`) |
| **AzerothCore** `557c5d4` | UTF-8: el cliente de WoW lo manda así | UTF-8 estricto: lo inválido se rechaza (`AccountMgr.cpp:34-47`, `ObjectMgr.cpp:9423`). Los largos se cuentan en letras | La codificación, no. **El alfabeto de los nombres, por reino:** `RealmZone` y `StrictPlayerNames` (`worldserver.conf.dist:1000` y `:2034`) |
| AzerothCore, la consola | | Tiene una función que pasa texto de la página de la consola a UTF-8, solo en Windows (`consoleToUtf8`, `Util.cpp:466`). No se miró quién la llama | |
| **MuRet**, el cliente moderno del usuario | Windows-1252, con la conversión de XP reconstruida. También en cuenta y contraseña (P-C549) | | Su ADR 0016 dice que el cable no pasa a UTF-8 |
| El 1.02i original | La página del Windows del jugador | No interpreta | `Language`, que no convierte |

El autor de OpenMU lo dice en su issue 355 (junio de 2023): el cliente inglés original usa un byte por letra, y para otro idioma el cliente tiene que escribir los paquetes con otra codificación. TrinityCore y CMaNGOS no se volvieron a leer para este análisis.

## El problema en un ejemplo
«José» sale del cliente 1.02i, en un Windows occidental, como `4A 6F 73 E9`.

| Quién lee esos 4 bytes | Resultado |
|---|---|
| El servidor original | Los mismos 4 bytes, sin interpretar |
| Como UTF-8 con reemplazo (OpenMU) | `Jos�`. **`4A 6F 73 F1`, «Josñ», da el mismo texto:** dos nombres o dos contraseñas distintas quedan iguales |
| Como UTF-8 estricto (AzerothCore) | Rechazado |
| `mu-server` hoy | Rechazado (`NotText`) |
| Como Windows-1252 | `José`, y al escribirlo vuelven los mismos 4 bytes |

La segunda y la última fila se ejecutaron con `encoding_rs` 0.8.44 (abajo). En OpenMU es deducido.

## Las opciones

> **Elegida por el usuario (2026-12-16): la D.**

| | A. Solo ASCII | B. UTF-8 fijo | C. Windows-1252 fija | D. Elegible por servidor | E. Bytes sin interpretar |
|---|---|---|---|---|---|
| Qué es | Lo de hoy, cerrando también la escritura | Leer y escribir todo como UTF-8, como OpenMU | Una sola página, escrita en el código | Cada servidor declara la suya. `utf-8` es un valor más | Como el original: guardar y comparar bytes |
| ñ y tildes con el cliente 1.02i | No | No: se rechazan | Sí | Sí | Sí |
| Otro alfabeto (cirílico, coreano) | No | Solo con un cliente que mande UTF-8 | Entre clientes llega bien, porque todo byte vuelve igual. En la base y en la consola se lee mal | Sí, declarando su página | Entre clientes sí. En la base son bytes |
| Un cliente que mande UTF-8 | Solo ASCII | Sí | No | Sí, con `utf-8` | Entre clientes sí |
| Base, consola, registro y Lua | Texto | Texto | Texto | Texto | Bytes: no se puede buscar, aplicar el patrón de nombres ni comparar sin mayúsculas fuera de ASCII |
| Dependencia nueva | No | No | No: una tabla de 32 valores a mano | `encoding_rs` | No |
| Cuesta | Un servidor en español sin ñ en el chat, los nombres ni los avisos. Es una diferencia con el 1.02i que el jugador nota | No le sirve al cliente de hoy. En 10 bytes entran menos letras: «ñ» ocupa 2 y una letra coreana 3 | Otro público obliga a tocar el código | Un valor que hay que declarar bien. Código en el borde y en el generador | Contradice «la base guarda UTF-8» ([`base-de-datos.md`](base-de-datos.md)) y el patrón de nombres ya decidido |

**Lo que se miró y no es una opción:**
- **Adivinar** (probar UTF-8 y, si falla, la página): la misma letra tendría dos formas en bytes, y al reenviar hay que elegir una sola igual.
- **Una codificación por conexión:** el 1.02i no dice cuál usa, así que no hay de dónde sacarla. Con D queda posible para un cliente que la declare, porque la codificación entra como dato. Mezclar páginas en un servidor tiene además un costo fijo: un nombre tiene que entrar en 10 bytes en todas.

## Cómo es la D
Propuesta de Claude, que el usuario no discutió punto por punto: se aprueba con el merge de este documento y se ajusta con las pruebas.

### Dónde se declara

| Lugar | A favor | En contra |
|---|---|---|
| `profile.toml`, el perfil del cliente | Ahí vive lo que es del cliente | El ejecutable no fija la página: la pone el Windows. Dos servidores con el mismo cliente pueden necesitar páginas distintas |
| El manifiesto de la generación | Es «el servidor que se levanta» | Todavía no existe. La página no es contenido ni reglas |
| `[client]`, en la configuración de cada programa | Ya describe al cliente de ese servidor, y existe hoy | `mu-login` y `mu-world` tienen que decir lo mismo |

**Opinión de Claude:** en `[client]`, como `text_encoding = "windows-1252"`. El perfil dice la regla: en el 1.02i la página queda abierta y la elige quien levanta el servidor; un cliente que mande UTF-8 la fija en su perfil. Eso segundo nace con ese perfil.

### Los valores
Una lista cerrada, propia. Al principio `ascii` (lo de hoy), `windows-1252` y `utf-8`. Cada página nueva es una línea y su prueba.

No se usan los nombres de la librería tal cual: no reconoce `cp949` ni `cp936`, y toma `ascii` y `latin1` como Windows-1252 (ejecutado).

Las páginas de dos bytes por letra (coreano, chino, japonés) no se abren hasta probarlas con un cliente así: en 10 bytes entran 5 letras, y no está comprobado que las tablas de la librería sean las de Windows.

### Las reglas
1. **Se convierte en el borde, una sola vez.** Adentro todo es `String`: el juego, Lua, la base, la consola y el registro. `protocol` recibe la codificación como dato; no lee la configuración.
2. **Estricto en los dos sentidos.** Lo que no se puede leer o no entra en la página se rechaza. Nunca `U+FFFD`, `?` ni la letra más parecida.
3. **Un texto que no se puede leer se contesta como lo entiende el cliente** (contraseña equivocada, nombre inválido). No corta la conexión.
4. **Los largos se miden en bytes ya codificados.** Hoy se miden en UTF-8, que solo coincide en ASCII.
5. **El texto que escribe el servidor** (avisos, y más adelante Lua) **se comprueba al cargar.** Si no entra en la página, el programa no arranca y dice qué texto fue.
6. **El archivo de cada paquete separa dos clases de campo:** identificadores, que son ASCII en cualquier servidor (versión, serial, dirección, cuenta), y texto del jugador (contraseña, nombres, chat, avisos).
7. **Codificación no es alfabeto.** Qué letras acepta un nombre lo sigue diciendo el patrón configurable, ahora sobre texto ya leído. Es lo que hace AzerothCore con `RealmZone`: el cable es uno y el alfabeto se elige por reino.
8. **Los caracteres de control los rechaza cada campo,** no la codificación: en Windows-1252 cinco bytes (`81`, `8D`, `8F`, `90`, `9D`) se leen como controles.

### Contraseñas
- **El hash se hace sobre el texto ya leído, no sobre los bytes del cable.** Así una contraseña es la misma venga del cliente, de la consola o de una página web.
- **No hay nada que migrar:** en ASCII, el texto y los bytes del cable son iguales, y el PR 50 ya guarda eso.
- **Límite:** si un servidor cambia de página, las contraseñas con letras fuera de ASCII dejan de coincidir y hay que ponerlas de nuevo.
- La cuenta sigue en letras y números ASCII, y el código personal en 7 dígitos. Nada de esto los cambia.

### Base de datos
`lower(name)` trabaja «según las reglas de la localización de la base» (documentación de PostgreSQL 18). Antes de aceptar nombres con tilde hay que fijar esa localización y probar que «José» y «JOSÉ» no puedan convivir. **Sin comprobar** en la base del proyecto.

### La librería
`encoding_rs` 0.8.44 (octubre de 2026), la de Firefox. Licencia `(Apache-2.0 OR MIT) AND BSD-3-Clause`, las tres ya admitidas en `deny.toml`. Pide Rust 1.88; el proyecto usa 1.97.1. Ya estaba anotada en [`librerias.md`](librerias.md) para esto. Context7 no la tiene: se leyó su código y se ejecutó.

| Ejecutado, en un programa descartable | Resultado |
|---|---|
| Windows-1250, 1251, 1252, 1254, 1256 y 1258 | Leen cualquier byte, y al escribir vuelve el mismo |
| Windows-1253, 1255, 1257 y 874 | Tienen bytes sin letra: se rechazan |
| `encode`, la función cómoda, con una letra que no entra | La cambia por `&#937;` y avisa con una bandera. Hay que mirar la bandera y rechazar |
| Lectura estricta de `4A 6F 73 E9` como UTF-8 | Falla, como se espera |
| «뮤온라인» en la página coreana; «ñandú漢» en UTF-8 | 8 bytes; 10 bytes |

Sin ella (opción C) alcanza una tabla de 32 valores, pero solo para Windows-1252.

### Qué toca
`crates/protocol` (el tipo de la codificación, leer y escribir texto), `tools/protocol-gen` y los archivos de `protocols/` (las dos clases de campo), la configuración de `mu-world` (`mu-login` la suma cuando sus contraseñas dejen de ser solo ASCII), [`docs/differences.md`](../differences.md) (el original no interpreta; el nuevo rechaza lo que no es de la página declarada) y sus pruebas. Los valores esperados salen de la tabla de la investigación: `é` es `E9` y `€` es `80`.

## Cuándo

| | Antes de la tarea 14 de la etapa 2 | Después de la etapa 2 |
|---|---|---|
| Qué se hace | Una tarea nueva: el mecanismo. Contraseñas y nombres siguen en ASCII por regla hasta la tarea 23 | En la etapa 2 solo se cierra el agujero: escribir también rechaza lo que no es ASCII |
| Se gana | Los mensajes con texto de la etapa 2 (ingreso, avisos, personajes, quién aparece) se escriben una sola vez. Los avisos pueden llevar tildes | El plan aprobado no cambia. La tarea 23 trae antes el dato del cable |
| Cuesta | Cambia un plan ya aprobado y suma una dependencia antes de lo previsto | Los avisos de la etapa 2 van sin tildes. Después hay que volver a pasar por esos mensajes y por quienes los llaman |

> **Elegido por el usuario (2026-12-16): antes de la tarea 14.**

Era también la opinión de Claude: separa el mecanismo, que no depende del dato de la tarea 23, de qué letras se aceptan, que sí conviene decidir con ese dato. Queda como la tarea 13b del plan.

## Riesgos

| Riesgo | Control |
|---|---|
| Se declara una página que no es la de los jugadores | Con una página de un byte no se pierde nada: todo byte vuelve igual y entre clientes se ve bien. Se lee mal en la base y en la consola, y se corrige convirtiendo de vuelta. Las contraseñas con letras fuera de ASCII se ponen de nuevo |
| El cliente manda otra cosa con el teclado que pegando | Un paso nuevo en la tarea 23: escribir «ñ» y «é» en el cliente original y mirar los bytes que llegan |
| Un jugador con el Windows puesto en UTF-8 (la opción «Beta: usar Unicode UTF-8» de Windows 10 y 11) | Su cliente mandaría UTF-8 (deducido, sin probar). El servidor rechaza sus letras fuera de ASCII; en ASCII no nota nada |
| Nombres parecidos: «Admin» y «Admín», espacios o guiones invisibles (`A0`, `AD`) | El patrón: letras y números. Y el nombre ya no da permisos ([`reglas-de-nombres-de-jugadores.md`](reglas-de-nombres-de-jugadores.md)) |
| Dos nombres que solo cambian en mayúsculas con tilde | Fijar la localización de la base y probarlo, antes de abrir los nombres |
| Diseñar de más | Tres valores al principio. Dos bytes por letra, una codificación por conexión y el perfil con UTF-8 no se hacen hasta que haga falta |

## Qué está comprobado

| | |
|---|---|
| **Leído en el código** | El cliente (investigación de MuRet), el servidor original, `mu-server`, OpenMU, MuMain y AzerothCore, en las versiones y líneas citadas |
| **Ejecutado** | El comportamiento de `encoding_rs` 0.8.44 de la tabla de arriba. Que `mu-server` escribe hoy UTF-8 crudo y no lo puede volver a leer |
| **Deducido** | Que OpenMU deja iguales dos textos distintos con un cliente de un byte por letra. Que un Windows en UTF-8 hace que el 1.02i mande UTF-8. Que el cliente muestra `Ã³` al recibir `C3 B3` |
| **Sin comprobar** | El acento escrito con el teclado y visto en el cable. Las páginas de dos bytes. `lower` en la base del proyecto |

## Decisiones del usuario

| | Decidido | Cuándo |
|---|---|---|
| Qué se hace con el texto que no es ASCII | **D:** cada servidor declara su codificación | 2026-12-16, por tarjeta |
| Cuándo | **Antes de la tarea 14** de la etapa 2 | 2026-12-16, la misma tarjeta |
| Tildes y ñ en contraseñas y nombres | **Siguen en ASCII hasta la tarea 23.** Se decide con el dato del cable | 2026-12-16, la misma tarjeta |
| Se suma `encoding_rs` | **Sin decidir por separado.** La tarjeta no la nombraba. Claude la propone, y la aprueba el merge de este documento con su tarea. La otra opción es una tabla a mano, que alcanza para los tres valores del principio y obliga a escribir otra por cada página nueva | |

## Fuentes
- MuRet: `Client/docs/research/12-codificacion.md`, `08-pendientes.md` (P-C549) y `06-render-escenas-y-ui.md`, en `ealujan/modern-mu-client-season-1` `c77d676`.
- Servidor original: `gameserver/src/reconstructed/win32-vc6/protocol.cpp`, `dataserver/src/reconstructed/mfc-vc6/ds_namecheck.cpp`, `database/docs/00_EVIDENCE_PACK.md` y `client-research/mu-golden/servidor-en-uso-vm2003/commonserver.cfg`, en `EmaNLJN/mu-server-repack-research-102i`.
- OpenMU `7dd03ea`: `src/Network/Packets/ByteSpanExtensions.cs`, `ClientToServer/ClientToServerPackets.cs`, `ServerToClient/ServerToClientPackets.cs`, `src/GameServer/MessageHandler/Login/LogInHandlerPlugIn.cs`, `src/Persistence/Initialization/GameConfigurationInitializerBase.cs`, y el [issue 355](https://github.com/MUnique/OpenMU/issues/355).
- MuMain `4f3c732`: `ClientLibrary/ConnectionManager.ClientToServer.Custom.cs` y `MUnique.Client.Library.csproj`.
- AzerothCore `557c5d4`: `src/common/Utilities/Util.cpp` y `Util.h`, `src/server/game/Accounts/AccountMgr.cpp`, `src/server/game/Globals/ObjectMgr.cpp`, `src/server/apps/worldserver/worldserver.conf.dist`.
- `encoding_rs` 0.8.44: su código (`src/lib.rs`) y la [norma de codificaciones](https://encoding.spec.whatwg.org/) que implementa.
- Microsoft: [usar UTF-8 como página de códigos](https://learn.microsoft.com/en-us/windows/apps/design/globalizing/use-utf8-code-page).
- PostgreSQL 18: [funciones de texto](https://www.postgresql.org/docs/18/functions-string.html).
