# Etapa 2: entrar y caminar. Plan de implementación

> **Para quien lo ejecute con agentes:** SUB-SKILL OBLIGATORIA: usar superpowers:subagent-driven-development o superpowers:executing-plans, tarea por tarea. Los pasos llevan casillas (`- [ ]`).

**Estado: aprobado. El usuario lo mergeó el 2026-12-16.** El mismo día se sumó la tarea 13b, la codificación del texto, por decisión suya: [`codificacion-del-texto.md`](../codificacion-del-texto.md). Lo escribió Claude con lo ya decidido. Lo que propuso por su cuenta está marcado, y se aprobó con el resto, sin discutirlo punto por punto: se ajusta con las pruebas.

**Objetivo:** que dos clientes 1.02i originales entren con su cuenta a `mu-world`, creen un personaje y se vean caminar en Lorencia. Las cuentas, los personajes y la lista de mundos viven en PostgreSQL.

**Arquitectura:** cada paquete se describe en un archivo de `protocols/custom-1.02.09/`, y un generador del repositorio escribe el Rust, las pruebas y las páginas. `mu-world` tiene un hilo común, sin `async`, que es dueño del mundo (`game`): las conexiones y la base son tareas de tokio que le mandan mensajes y reciben hechos, y el hilo nunca espera a nadie. Todo el SQL está en `storage`. `mu-login` y `mu-world` no se hablan: se encuentran en la base.

**Tecnología:** la de la etapa 1, más `sqlx` 0.9, `uuid` 1, `argon2` 0.6, `regex` 1, `slotmap` 1.1, `ratatui` 0.30, `crossterm` 0.29 y `encoding_rs` 0.8 (versiones de [`librerias.md`](../librerias.md)). PostgreSQL 18.

**Diseño:** [`2026-12-15-servidor-rust-design.md`](../2026-12-15-servidor-rust-design.md)
**Lo que este plan lleva a tareas:** [`protocolos-por-version.md`](../protocolos-por-version.md), [`librerias.md`](../librerias.md), [`caidas-y-respaldos.md`](../caidas-y-respaldos.md) (lo que pone en la etapa 2), [`reconexion.md`](../reconexion.md), [`entrada-y-vip.md`](../entrada-y-vip.md) (entrar, sin el permiso), [`base-de-datos.md`](../base-de-datos.md), [`reglas-de-nombres-de-jugadores.md`](../reglas-de-nombres-de-jugadores.md), [`codificacion-del-texto.md`](../codificacion-del-texto.md), [`registro.md`](../registro.md) y los errores 4, 18 a 21, 25 y 28 de [`errores-del-1.02i.md`](../errores-del-1.02i.md).
**Contrato con el original:** lo trae la tarea 1 a `docs/specs/evidencia/gameserver.md` (en adelante, «la evidencia»). Hasta entonces está en los repositorios de investigación.

## Revisiones por tramos

El primer corte queda después de la tarea 5 o 7. Los siguientes quedan después de las tareas 10, 15 y 20, y al final de la etapa. En cada corte se hace una revisión con GPT-6.2 Sol en `xhigh` y se ejecuta `desloppify` una vez. Si un corte coincide con el final de la etapa, se hace una sola revisión de ese tramo y se ejecuta `desloppify` una vez.

La última revisión de tramo y el [cierre de etapa](#cuándo-está-terminada) pueden hacerse en la misma reunión. [Guía de revisión](../../../AGENTS.md#review-checkpoints).

## Qué entra y qué no

| Entra | Queda para |
|---|---|
| El generador de paquetes, con los 7 de la entrada y los del juego que usa esta etapa | |
| Cifrado (SimpleModulus y XOR32) y la capa de ofuscación del juego | |
| PostgreSQL: cuentas, mundos, personajes y sesiones | Ítems, baúles e historial: etapa 3 |
| Cuentas por consola, en `mu-login` | Roles y GM, direcciones bloqueadas: etapa 6 |
| La lista de mundos sale de la base | El permiso para entrar a un mundo (VIP): con el primer mundo que lo pida |
| Ingreso, una sesión por cuenta, doble ingreso y reconexión | Preguntarle a una conexión de otro mundo: con los avisos entre mundos |
| Lista de personajes, crear, borrar (borrado suave) | Con qué equipo nace cada clase: etapa 3 |
| Entrar al mundo, verse y caminar en Lorencia y Noria | Los demás mapas, monstruos, NPC, habilidades, chat y acciones: etapas 3 a 5 |
| Apagado pedido, pánico, vigilante, reinicio y limpieza de sesiones | **Guardar la posición, el guardado de cada minuto y la base caída a mitad del juego: etapa 3** |
| La pantalla de `mu-world` | Recargar datos con `reload`: con el primer dato que cambie en caliente |
| Prueba de carga con cifrado | Control de velocidad al caminar: etapa 4, incluidos los desplazamientos repetidos al origen declarado |

**En esta etapa no se guarda la posición:** el personaje vuelve a entrar donde nació. Es lo que dice [`caidas-y-respaldos.md`](../caidas-y-respaldos.md), que pone el guardado en la etapa 3.

## Decisiones

**Del usuario, ya tomadas**

| Decisión | Cuándo |
|---|---|
| El código de cada paquete sale de sus archivos; los textos en español y los nombres en inglés; `WorldCode` solo identifica | 2026-12-16, [`protocolos-por-version.md`](../protocolos-por-version.md) |
| La pantalla con `ratatui` entra en esta etapa, con `mu-world` | 2026-12-16, [`librerias.md`](../librerias.md) |
| Ante un pánico el mundo se cae y se reinicia; borrado suave de personajes | 2026-12-16, [`caidas-y-respaldos.md`](../caidas-y-respaldos.md) |
| El personaje queda 60 segundos en el mundo si se corta la conexión; el doble ingreso se resuelve preguntando con `71` | 2026-12-16, [`reconexion.md`](../reconexion.md) |
| **Se acepta la licencia Zlib, y la base se usa con `sqlx`** | 2026-12-16, al escribir este plan |
| **Los mapas van convertidos, dentro del repositorio:** un archivo propio en `generations/season-1`, sacado del `Terrain<N>.att` del servidor. Se preguntó por Lorencia; Noria sigue el mismo criterio porque ahí nace la elfa | 2026-12-16, al escribir este plan |
| **El nombre de un personaje borrado queda reservado** los 30 días | 2026-12-16, al escribir este plan |
| **El texto del cliente se lee en la codificación que declara cada servidor.** El mecanismo, antes de la tarea 14. Contraseñas y nombres siguen en ASCII hasta la tarea 23 | 2026-12-16, [`codificacion-del-texto.md`](../codificacion-del-texto.md) |

**Propuestas de Claude, aprobadas con este plan**

| Tema | Propuesta | La otra opción |
|---|---|---|
| Cuenta o contraseña equivocada | El mismo resultado, 0 («contraseña incorrecta»), y el mismo tiempo de respuesta | Distinguirlas, como hoy: deja averiguar qué cuentas existen (error 19) |
| La base no contesta al ingresar | Un aviso `0D` con texto propio y el resultado genérico (7) | El 2, «no existe»: es lo que el diseño prohíbe |
| Dónde se cuentan los fallos de contraseña | En la memoria de cada `mu-world`, por cuenta y por dirección | En la base: vale entre mundos, pero es una tabla más |
| Código personal, para borrar un personaje | Se carga al crear la cuenta por consola, y se guarda como la contraseña | No pedirlo |
| Quién crea las tablas | `mu-login` y `mu-world` aplican las migraciones al arrancar | Un comando aparte |
| Fechas | Las comparaciones se hacen en SQL. No se suma `time` ni `chrono` | Sumar una de las dos |
| `num_enum`, `bitflags`, `governor`, `rand` | No se suman todavía: nada de esta etapa las necesita | |
| Pantalla | En `runtime`, detrás de una característica que prende `mu-world`. `mu-login` sigue con líneas | Las dos con pantalla |
| Cuántos jugadores tiene que aguantar un mundo | **Sin meta: solo lo sabe el usuario.** La tarea 22 mide y anota | Fijar una meta antes |

## Qué aprueba este plan
`AGENTS.md` pide preguntar antes de sumar una crate, un programa o una dependencia, y antes de cambiar el esquema o la tabla de arquitectura. **El merge de este plan aprobó lo de esta lista, y nada más.** Lo que aparezca después se pregunta.

| | |
|---|---|
| Programas y crates | `apps/mu-world`, `tools/protocol-gen`, `crates/storage`, `crates/game`, `crates/content` |
| Dependencias | `sqlx`, `uuid`, `argon2`, `regex`, `slotmap`, `ratatui`, `crossterm`. En el CI, `sqlx-cli`. **`encoding_rs`, sumada con la tarea 13b:** la aprueba el merge del PR que la trae, no el del plan original. El usuario aprobó `regex-syntax` para validar patrones en la 14b |
| Licencia | Zlib, en `deny.toml` |
| Esquema | Migraciones con `accounts`, `worlds`, `characters` y `account_sessions`, como en [`schema_draft.sql`](../sql/schema_draft.sql), con tres cambios: `worlds.is_listed`, `worlds.is_accepting_players` y `characters.deleted_at` (un personaje borrado no ocupa lugar: su `slot` queda vacío) |
| Tabla de `AGENTS.md` | `protocol-gen`: nada nuestro. `storage` y `game`: nada nuestro. `content`: `game`. `mu-login` suma `storage`. `mu-world`: todas |
| Datos del juego en el repositorio | Las celdas de Lorencia y Noria, y los números con que nace cada clase |

## Reglas para todas las tareas
Valen las de la [etapa 1](2026-12-15-etapa-1-lista-de-mundos.md). Se agregan:

- Un PR por tarea, contra `main`; apilado si depende de otro sin mergear. No se mergea: lo hace el usuario.
- **Un paquete se describe en `protocols/` antes de programarlo.** El Rust de un paquete no se escribe a mano, salvo lo marcado `manual = true`.
- `game` no conoce red, archivos, reloj, azar ni base, y no ve paquetes ni códigos. El tiempo le llega como dato.
- El SQL vive solo en `storage`, en operaciones con nombre. «No hay» es un valor; «falló» y «no contesta» son errores distintos.
- El hilo del mundo no espera a la red, a la base ni a una contraseña.
- La contraseña y el código personal no se escriben nunca: ni en el registro, ni en la consola, ni en un error.
- La evidencia entra sin cuentas, contraseñas ni nombres de personajes reales. Las direcciones, `192.0.2.10`.
- Los bytes esperados salen de la evidencia. Si una captura trae datos privados, el ejemplo se arma con `c3c4_reference.py` de la investigación, nunca con el código de este repositorio.
- Las pruebas que usan la base corren con `#[sqlx::test]`, cada una en una base vacía.
- Cada número de la tabla de abajo sale de la configuración.
- La versión de una dependencia que usan dos crates va en la tabla del workspace.

## Números iniciales
Los que dicen «propuesta» no tienen otra base que el criterio de Claude.

| Qué | Valor | De dónde sale |
|---|---|---|
| Tiempo para ingresar; tiempo callado | 30 s; 60 s | GameServer, `user.cpp:9881`. El cliente manda `0E` cada 20 s |
| Intentos de contraseña por conexión | El cuarto corta | JoinServer, `JSProtocol.cpp:147` |
| Fallos por cuenta y por dirección | 5 y 20, en 15 minutos | Propuesta |
| Contraseñas comprobándose a la vez | 4 | Propuesta |
| Pregunta `71` a la conexión vieja | 2 veces, 3 s cada una | [`reconexion.md`](../reconexion.md) |
| Personaje sin conexión | 60 s; 10 s en zona segura | [`reconexion.md`](../reconexion.md) |
| Cuenta para salir | 5 s | GameServer, `gObjCloseSet` |
| El mundo renueva su fila; sin renovar, figura cerrado | Cada 10 s; a los 30 s | Propuesta |
| Un `mu-world` nuevo no toma un número que otro renovó hace | 30 s o menos (`[registry] takeover_seconds`, igual a `seen_within_seconds` de `mu-login`); si el viejo se retiró, entra de una | Emanuel, 2026-12-16 |
| Sesiones de un mundo que no renueva | Dejan de bloquear a los 2 min | [`caidas-y-respaldos.md`](../caidas-y-respaldos.md), punto 9 |
| Vigilante; límite del apagado; `stop_grace_period`; terminar lo pedido tras una caída | 60 s; 60 s; 90 s; 15 s | El mismo punto 9 |
| Personajes por cuenta; nivel para el Magic Gladiator | 5; 220 | DataServer, `0x409070` y `0x40b776` |
| Nombre de personaje | `^[A-Za-z0-9]{3,10}$` | [`reglas-de-nombres-de-jugadores.md`](../reglas-de-nombres-de-jugadores.md) |
| Personaje borrado | 30 días, con el nombre reservado | Punto 9, y el usuario |
| Cola de salida por jugador | 64 KiB de bytes lógicos | El 1.02i cerraba la conexión al pasar 2 999 bytes de cable pendientes durante un envío. Leído en el repack `7253ea15`, `gameserver/src/reconstructed/win32-vc6/giocp.cpp:712,732` y `giocp.h:10`. El límite nuevo se ajusta en la tarea 22. |
| Mensajes por jugador en una vuelta; pedidos por segundo | 20; 50 | Propuesta; se ajustan en la tarea 22 |
| Distancia tolerada entre donde el cliente dice estar y donde está | 3 celdas | Propuesta |
| Alcance de la vista; tiempo por paso; pedido más largo | 15 celdas, intervalo por paso configurable y 14 pasos por pedido | [La evidencia](../evidencia/gameserver.md#lo-que-no-es-paquete). Los 100 ms del receptor son entre pedidos. La vista original agrega un cuadrilátero que no se midió en el cable |

## En qué fijarse al revisar

1. **La base se cae o tarda en medio de un ingreso.** El jugador lee que no se pudo comprobar su cuenta, nunca «no existe», y el mundo sigue dando vueltas. (Tareas 7 y 15)
2. **La misma cuenta ingresa dos veces a la vez,** o un segundo `mu-world` arranca con el mismo número. Queda uno solo. (Tareas 9, 12 y 16)
3. **Un cliente manda un camino imposible:** empieza lejos de donde está, cruza una pared o dice más pasos de los que trae. El recorrido rechazado nunca se anuncia. Se respetan los pasos ya vencidos y, si se cancela una marcha en curso, los observadores reciben la celda de parada. (Tareas 6, 10 y 18)
4. **Un cliente no lee, o manda miles de pedidos por segundo.** Se lo desconecta a él; su cola tiene tope y el mundo no lo espera. (Tareas 13 y 18)
5. **Llega un C3 repetido, salteado o cambiado.** Se cierra esa conexión y nada de su contenido se atiende. (Tareas 4 y 13)
6. **`mu-world` muere con gente adentro.** Vuelve, y cada uno entra sin que lo frene su sesión vieja. (Tareas 14 y 20)
7. **Mil ingresos a la vez.** Las contraseñas se comprueban de a pocas y la memoria no se dispara. (Tarea 15)

## Archivos

```
mu-server/
  protocols/custom-1.02.09/{profile.toml,connect/*.toml,game/*.toml}
  docs/protocols/custom-1.02.09/        generated: one page per message and the index
  tools/protocol-gen/                 reads protocols/, writes Rust, tests and pages
  crates/protocol/src/{world_code.rs,text_encoding.rs,cipher/,profiles/custom_1_02_09/{mod,connect,game}.rs}
  crates/obfuscation/src/game.rs
  crates/runtime/src/{outbox,watchdog}.rs  crates/runtime/src/screen/
  crates/storage/{migrations/,src/{lib,database,accounts,worlds,characters,sessions}.rs}
  crates/game/src/{lib,cell,terrain,view,walk,world}.rs
  crates/content/src/{lib,generation,maps,classes}.rs
  generations/season-1/{generation.toml,content/{maps,classes,characters}.toml,content/maps/*.cells}
  apps/mu-world/src/{main,lib,args,config,program,command,countdown,report,registry,world_thread,supervision,session,login,presence,characters,profile}.rs
  apps/mu-world/tests/{behavior/,load.rs}
  config/mu-world.example.toml
  tests/fixtures/gameserver/*.hex
  docs/specs/evidencia/{gameserver.md,gameserver-wire.json,etapa-2.md}
```

**Orden:** el bloque A (tareas 1 a 6) y el B (7 a 9) no dependen entre sí. El C necesita los dos.

**PR de la limpieza de la etapa 1 que este plan toca:** el 29 (`LoginLayer` lee la lista con `protocol`), ya en `main`; el 30 (anotar qué falló antes de cerrar) y el 31 (`runtime` no conoce las órdenes ni los motivos de `mu-login`), abiertos al 2026-12-16. El plan sigue su criterio y usa sus nombres (`command.rs`, `Refused`). Si alguno no entra, la tarea que lo toca hace esa parte.

---

## A. Protocolo

### Tarea 1: la evidencia del juego

**Archivos:** `docs/specs/evidencia/gameserver.md`, `docs/specs/evidencia/gameserver-wire.json`, `tests/fixtures/gameserver/*.hex`. Solo documentos y datos.

**De dónde se trae:** la investigación de MuRet (`Client/docs/research/03-red-y-cifrado.md` y `04-protocolo.md`, en `ealujan/modern-mu-client-season-1` `c77d676`); la sesión real del 2026-10-30 (`reports/gameserver-passive-2026-10-30/`, PR 45 de `mu-online-reverse-lab`); y, de `mu-server-repack-research-102i`, `gameserver/src/reconstructed/win32-vc6/gs_protocol.h`, `gameserver/evidence/keyfiles/`, `mydll-gameserver/decompilacion-completa/reimpl/ANALISIS_FOXANTI_PACKETS.md`, `client-research/analysis/mainexe/scripts/c3c4_reference.py` y `client-research/mu-golden/servidor-en-uso-vm2003/`.

- [x] **Paso 1: la conversación,** de la conexión a `mu-world` hasta salir (la captura no llega a salir: queda hasta caminar), en `gameserver-wire.json`: cada paquete en claro (sin cifrado, sin XOR32 y sin la capa), con su sentido, su orden y de qué captura salió. Sin la cuenta, la contraseña ni los nombres: se reemplazan por `test` y `Tester`.
- [x] **Paso 2: una tabla por paquete** en `gameserver.md`, con cada campo y su posición, la función del `main.exe` que lo lee o lo arma, y si está comprobado en el cable o solo leído. Los de esta etapa: `F1 00`, `F1 01`, `F1 02`, `0E`, `71`, `0D`, `F3 00` a `F3 03`, `F3 10`, `F3 30`, `A0`, `12`, `14` y `D3`.
- [x] **Paso 3: los resultados que entiende el cliente,** con el texto que muestra para cada uno (`Text.bmd`): los del ingreso (0 a 9, y el genérico 408), los de crear (0, 1, 2) y los de borrar (0, 1, 3 y «otro»).
- [x] **Paso 4: el transporte.** Las cuatro claves de SimpleModulus y la de XOR32 comparadas con las constantes de OpenMU (la comparación es la de `paquetes.md`; acá quedan los números); cómo se cuenta el serial; qué C1 del cliente no llevan XOR32.
- [x] **Paso 5: la capa del juego.** Qué cambia FoxAnti en cada sentido (el XOR `AA`, los cinco códigos que cambia al mandar, el byte que agrega al `F3 11`) y qué reescribe MyDll en los paquetes de esta etapa (la lista de personajes y los bytes 50 y 51 de la entrada al mundo).
- [x] **Paso 6: lo que no es paquete.** Dónde nace cada clase (mapa y celda), con qué vida y maná nace el Dark Lord, qué muestra hoy el repack para crear un Magic Gladiator y un Dark Lord (`Lv01` y `Lv02` de `mx_config.ini`), el alcance de la vista de un jugador, el tiempo por paso, qué manda el GameServer cuando rechaza un camino, los bits de `Terrain<N>.att` que lee el servidor, y qué códigos de mundo sabe mostrar el `main.exe` (`0x4c1860`).
- [x] **Paso 7: los `.hex`,** uno por paquete, con una línea que diga de dónde sale. Los C3 con datos privados se arman de nuevo con `c3c4_reference.py`.
- [x] **Paso 8:** una lista de lo que quedó deducido y sin comprobar. Commit `docs: evidence for the first game packets`.

### Tarea 2: el generador, con los 7 mensajes de la entrada

**Archivos:** `tools/protocol-gen/`, `protocols/custom-1.02.09/profile.toml`, `protocols/custom-1.02.09/connect/*.toml` (7), `crates/protocol/src/profiles/`, `docs/protocols/custom-1.02.09/`, `apps/mu-login/src/{session,directory}.rs`, `crates/obfuscation/src/login.rs`, `tests/architecture/tests/dependencies.rs`, `.github/workflows/ci.yml`, `AGENTS.md`. Se borra `crates/protocol/src/login.rs`.

**Usa:** `protocol::Packet`. **Deja listo:**

```sh
cargo run -p protocol-gen               # checks protocols/ and writes the Rust, the tests and the pages
cargo run -p protocol-gen -- --check    # writes nothing; fails if a file would change
```

```rust
// crates/protocol/src/profiles/custom_1_02_09/connect.rs, generated
pub struct SelectWorld { pub code: u16 }
pub struct WorldList { pub worlds: Vec<WorldListWorld> }
pub struct WorldListWorld { pub code: u16, pub load: u8 }
pub enum ClientMessage { LauncherVersion(LauncherVersion), WorldListRequest(WorldListRequest), SelectWorld(SelectWorld) }
pub fn read(packet: &Packet) -> Result<Option<ClientMessage>, ReadError>;   // None: a code this profile does not describe
impl WorldList {                                                            // every message can be written and read
    pub fn write(&self) -> Result<Packet, WriteError>;
    pub fn read(packet: &Packet) -> Result<Option<WorldList>, ReadError>;   // None: another message
}
```

- El formato de cada archivo es el de [`protocolos-por-version.md`](../protocolos-por-version.md). Tipos de campo de esta tarea: `u8`, `u16-le`, `u16-be`, `text` con su largo, `list`, `hole` y `const`.
- Lo generado lleva una sola línea de cabecera, pasa `rustfmt` (el generador lo llama) y cumple clippy: una función por paquete, y la tabla de códigos como datos, no como un `match` largo.
- Cada mensaje se puede escribir y leer, en los dos sentidos: lo que manda el servidor lo leen la capa de ofuscación (`LoginLayer`, PR 29) y el cliente de las pruebas.
- De cada `[[example]]` sale una prueba en `crates/protocol/tests/custom_1_02_09_connect.rs`. El índice `docs/protocols/custom-1.02.09/README.md` cuenta descritos y comprobados.
- `AGENTS.md`: la fila del generador, la regla «un paquete se describe antes de programarlo», y los textos de `protocols/` y `docs/protocols/` entre lo que va en español. El CI corre `--check` y suma `protocols/` y `docs/protocols/` a lo que dispara el trabajo de Rust.

- [ ] **Paso 1: pruebas que fallan,** del generador:

```rust
#[test] fn rejects_two_fields_that_overlap()
#[test] fn rejects_a_field_past_the_declared_length()
#[test] fn rejects_a_list_without_its_count_field()
#[test] fn rejects_two_messages_with_the_same_code_and_direction()
#[test] fn rejects_an_example_whose_bytes_do_not_match_its_value()   // the error names the file and the field
#[test] fn names_file_and_line_of_an_unknown_key()
#[test] fn writes_nothing_when_one_file_is_wrong()
#[test] fn check_fails_after_a_generated_file_is_edited_by_hand()
```

- [ ] **Paso 2:** `cargo test -p protocol-gen`. Falla. **Paso 3:** implementar el generador y escribir los 7 archivos, cada uno con el ejemplo de su `.hex` de `tests/fixtures/connectserver/`.
- [ ] **Paso 4:** `mu-login` pasa a usar los tipos del perfil. **Las pruebas de `apps/mu-login/tests/behavior` no cambian y pasan:** son la prueba de que los bytes son los mismos.
- [ ] **Paso 5:** pasa todo, con y sin `obfuscation`. Commit `protocol: the entry messages come from their files`.

### Tarea 3: `WorldCode` y el límite de cada dueño

**Archivos:** `crates/protocol/src/world_code.rs`, `crates/protocol/src/profiles/custom_1_02_09/mod.rs`, `crates/obfuscation/src/login.rs`, `apps/mu-login/src/{config,directory,session}.rs`

**Deja listo:**

```rust
pub struct WorldCode(u16);
impl WorldCode { pub const fn new(number: u16) -> WorldCode; pub const fn number(self) -> u16; }
pub const HIGHEST_WORLD_CODE: WorldCode;     // protocol::profiles::custom_1_02_09, from profile.toml
pub const HIGHEST_WORLD_CODE: WorldCode;     // obfuscation: 20
```

- [ ] **Paso 1: pruebas que fallan,** en `config`: `rejects_a_code_above_what_the_profile_shows` (el mensaje nombra el perfil y su límite) y `rejects_a_code_the_obfuscated_client_cannot_choose` (nombra la capa y el 20). El 999 escrito en `config.rs` desaparece.
- [ ] **Paso 2:** falla. **Paso 3:** implementar. El perfil declara lo que midió la tarea 1; si no se pudo medir, 999, marcado `inferred`.
- [ ] **Paso 4:** pasa. Si el número medido no es 999, se anota en `docs/differences.md`. Commit `protocol: a world code is its own type`.

### Tarea 4: cifrado

**Archivos:** `crates/protocol/src/cipher/{mod,simple_modulus,xor32,keys}.rs`, `crates/protocol/Cargo.toml` (característica `client`)

**Usa:** `protocol::Packet`. **Deja listo:**

```rust
pub struct Inbound;     // what one client sends
impl Inbound { pub fn new() -> Inbound; pub fn open(&mut self, packet: Packet) -> Result<Packet, CipherError>; }
pub struct Outbound;    // what the server sends to one client
impl Outbound { pub fn new() -> Outbound; pub fn seal(&mut self, packet: Packet) -> Result<Packet, CipherError>; }
pub enum CipherError { WrongSerial { expected: u8, found: u8 }, BadChecksum, BadLength { length: usize } }
pub mod client { pub struct Outbound; pub struct Inbound; }   // feature "client": the client's side, for tests only
```

- `open`: a un C3 o C4 lo descifra, comprueba el serial y la suma, lo corta al largo real y le saca el XOR32. A un C1 o C2 solo le saca el XOR32. **El resultado conserva su tipo:** un C3 abierto sigue siendo C3, y así la sesión sabe que llegó cifrado.
- `seal`: cifra los C3 y C4 con el serial que sigue. Los C1 y C2 salen como están.
- Las claves son constantes en `keys.rs`, citadas de OpenMU (MIT). No se suben los `.dat`.

- [ ] **Paso 1: pruebas que fallan**

```rust
#[test] fn opens_a_walk_sent_in_c1()                  // C1 08 D3 EC 23 E2 0B 08 -> C1 08 D3 B6 73 73 76 70
#[test] fn opens_the_character_list_request()         // C1 04 F3 7A -> C1 04 F3 00
#[test] fn a_three_byte_packet_stays_as_it_is()       // C1 03 71
#[test] fn opens_the_login()                          // the 68-byte C3 -> 49 bytes, "10209" at 28, the serial at 33
#[test] fn opens_the_keepalive_without_its_padding()  // the 24-byte C3 -> 12 bytes: C3 0C 0E 00 ...
#[test] fn counts_the_serial_from_zero()              // three C3 in a row
#[test] fn rejects_a_repeated_serial()                // WrongSerial { expected: 1, found: 0 }
#[test] fn rejects_a_block_that_was_changed()         // BadChecksum
#[test] fn seals_the_entry_to_the_world_as_the_client_opens_it()   // 0x34 bytes -> the C3 of the fixture
#[test] fn sends_c1_and_c2_untouched()
#[test] fn the_client_side_writes_the_captured_login()             // feature "client"
proptest! { fn never_panics(bytes in vec(any::<u8>(), 0..512)) }
```

- [ ] **Paso 2:** `cargo test -p protocol --features client`. Falla. **Paso 3:** implementar. **Paso 4:** pasa. **Paso 5:** commit `protocol: SimpleModulus and XOR32`.

### Tarea 5: la capa de ofuscación del juego

**Archivos:** `crates/protocol/src/layer.rs`, `crates/obfuscation/src/game.rs`

**Usa:** `protocol::{ClientLayer, Packet, cipher}`. **Deja listo:**

```rust
pub trait ClientLayer: Send + Sync {
    fn inbound(&self, packet: Packet) -> Result<Packet, LayerError>;    // after opening
    fn outbound(&self, packet: Packet) -> Result<Packet, LayerError>;   // before sealing
    fn wire(&self, _bytes: &mut [u8]) {}                                 // the last step before the socket
}
pub struct GameLayer;
```

`GameLayer` devuelve los cinco códigos que FoxAnti cambia al mandar (`A3` a `D3`, `A4` a `D7`, `1D` a `10`, `A5` a `19`, `A6` a `1E`) y le aplica XOR `AA` a todo lo que sale.

- [ ] **Paso 1: pruebas que fallan**

```rust
#[test] fn a_walk_arrives_with_webzens_code()         // C1 08 A3 B6 73 73 76 70 -> C1 08 D3 B6 73 73 76 70
#[test] fn gives_back_the_five_codes_foxanti_changes()
#[test] fn leaves_every_other_code_alone()
#[test] fn everything_sent_is_xored_with_aa()         // C1 05 F1 01 01 -> 6B AF 5B AB AB
#[test] fn the_captured_walk_reads_as_webzens()       // wire C1 08 A3 9C 53 92 7B 78 -> open -> inbound -> C1 08 D3 B6 73 73 76 70
```

- [ ] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa, y `cargo build -p mu-login --no-default-features` también. **Paso 5:** commit `obfuscation: the game layer`.

### Tarea 6: los primeros paquetes del juego

**Archivos:** `protocols/custom-1.02.09/game/{hello,login,login-result,character-list-request,character-list,select-character,enter-world,walk,moved}.toml`, y lo que el generador escribe: `crates/protocol/src/profiles/custom_1_02_09/game.rs`, `crates/protocol/tests/custom_1_02_09_game.rs`, `docs/protocols/custom-1.02.09/game/`. A mano, `crates/protocol/src/profiles/custom_1_02_09/walk.rs`.

**Suma al formato:** `encrypted = true`; los tipos `u32-le`, `bytes` y `secret` (un texto con el XOR `FC CF AB`, que empieza de nuevo en cada campo y no se imprime nunca); y `manual = true` para el camino, que viaja de a medio byte.

**Deja listo,** además de un tipo por paquete:

```rust
pub struct Walk { pub from_x: u8, pub from_y: u8, pub facing: u8, pub steps: Vec<u8> }   // by hand: every step is a direction, 0 to 7
impl Walk { pub fn read(packet: &Packet) -> Result<Walk, ReadError>; }
```

- [ ] **Paso 1:** escribir los 9 archivos con la evidencia de la tarea 1, cada uno con su ejemplo. Las pruebas generadas fallan: no hay código.
- [ ] **Paso 2: pruebas a mano, que fallan**

```rust
#[test] fn the_password_is_never_printed()            // {:?} of a Login shows neither the text nor its bytes
#[test] fn reads_a_path_of_three_steps()              // C1 08 D3 B6 73 73 76 70 -> from (0xB6, 0x73), steps [7, 6, 7], facing 7
#[test] fn reads_the_longest_path_the_client_sends()  // C1 0D D3 64 64 3D 33 33 33 33 33 33 30 -> 13 steps of 3, facing 3
#[test] fn reads_a_turn_without_steps()               // C1 06 D3 64 64 30 -> no steps, facing 3
#[test] fn rejects_a_path_shorter_than_it_says()
#[test] fn writes_where_a_character_goes()            // key 0x1234 to (0xB3, 0x74) facing 7 -> C1 08 D3 12 34 B3 74 70
```

- [ ] **Paso 3:** generar, y escribir `walk.rs`. **Paso 4:** pasa.
- [ ] **Paso 5: balance del generador,** en el PR: cuántos de los 9 salieron sin tocar el generador, cuántos pidieron un tipo nuevo y cuántos quedaron a mano. Si costó más de lo que ahorra, se le avisa al usuario antes de seguir: queda la opción A, con los mismos archivos. Commit `protocol: the first game packets`.

Los demás paquetes de la etapa se describen en la tarea que los usa.

---

## B. Base y cuentas

### Tarea 7: `storage`, las migraciones y las cuentas

**Archivos:** `crates/storage/{Cargo.toml,migrations/0001_accounts.sql,src/{lib,database,accounts}.rs}`, `.sqlx/`, `deny.toml`, `.github/workflows/ci.yml`, `docs/specs/sql/{check_schema.sh,schema_draft.sql}`, `tests/architecture/tests/dependencies.rs`, `AGENTS.md`

**Deja listo:**

```rust
pub struct Database;                                    // a pool: cheap to clone
pub struct PoolLimits { pub connections: u32, pub acquire: Duration }
pub enum StorageError { Unavailable(String), Failed(String) }
pub struct AccountId(i64);
pub struct AccountForLogin { pub id: AccountId, pub password_hash: String, pub personal_code_hash: Option<String>, pub is_banned: bool }
pub enum NewAccount { Created(AccountId), NameTaken }
impl Database {
    pub async fn connect(url: &str, limits: PoolLimits) -> Result<Database, StorageError>;
    pub async fn migrate(&self) -> Result<(), StorageError>;
    pub async fn create_account(&self, login_name: &str, password_hash: &str, personal_code_hash: &str) -> Result<NewAccount, StorageError>;
    pub async fn find_account_for_login(&self, login_name: &str) -> Result<Option<AccountForLogin>, StorageError>;
    pub async fn change_password(&self, account: AccountId, password_hash: &str) -> Result<(), StorageError>;
    pub async fn ban_account(&self, account: AccountId, days: Option<u32>) -> Result<(), StorageError>;   // None: for ever
    pub async fn lift_ban(&self, account: AccountId) -> Result<(), StorageError>;
}
```

- La migración crea solo `accounts`, como está en el borrador. Cada tabla llega con la tarea que la usa, y sale del borrador: `check_schema.sh` carga las migraciones y después lo que queda del borrador.
- Las consultas usan `query!`. El CI instala el esquema desde cero en PostgreSQL 18 y valida los metadatos de `.sqlx/` en línea con `cargo sqlx prepare --check --workspace -- --all-targets`.
- **Compilación local.** Cargo usa por defecto los metadatos versionados, incluso con `DATABASE_URL` configurada. Se puede pedir la comprobación en línea con `SQLX_OFFLINE=false`. En una copia temporal, `crates/storage/tests/builds.sh` comprueba que se pueda compilar sin conexión y que Cargo detecte nuevas migraciones, cambios en los metadatos y el cambio de modo sin limpiar la compilación.
- **Historial.** Una prueba de `storage` compara la versión y la suma SHA-384 de cada migración con la lista publicada. Las migraciones que llegaron a `main` se conservan intactas. Cada migración nueva se agrega a la lista en el mismo PR.
- **Prueba de actualización.** En `cargo test`, una prueba de comportamiento de `mu-world` prepara una base aislada hasta `0002` con una cuenta y un mundo. El primer arranque del programa debe crear `characters` y `account_sessions` y completar el historial con las migraciones incluidas en el binario. El segundo debe conservar las fechas de instalación. La prueba verifica los datos originales después de cada arranque.
- Antes de escribir, consultar la documentación de `sqlx` con Context7: qué características prender y cómo se configura `#[sqlx::test]`.
- `AGENTS.md`: las filas nuevas de la tabla, y que `cargo test` pide la base (`docker compose up -d postgres`).

- [ ] **Paso 1: pruebas que fallan** (`#[sqlx::test]`)

```rust
fn finds_an_account_whatever_the_case()                 // created "Test", found as "test"
fn a_second_account_with_the_name_is_refused()          // NameTaken, also in another case
fn the_database_refuses_a_plain_text_password()         // Failed: the hash must start with $argon2id$
fn a_ban_holds_until_its_day_and_not_after()
fn no_account_is_not_an_error()                         // Ok(None)
fn a_database_that_does_not_answer_is_unavailable()     // a closed port: Unavailable, never Ok(None)
```

- [ ] **Paso 2:** `cargo test -p storage`. Falla. **Paso 3:** implementar. **Paso 4:** pasan `cargo test`, `cargo deny check` con Zlib permitida y `docs/specs/sql/check_schema.sh`. **Paso 5:** commit `storage: accounts in PostgreSQL`.

### Tarea 8: cuentas por consola, en `mu-login`

**Archivos:** `apps/mu-login/src/{command,accounts,config,program}.rs`, `config/mu-login.example.toml`, `README.md`

**Usa:** `storage::Database`. **Deja listo:** las órdenes nuevas, en `mu_login::command` (`runtime` solo entrega las líneas escritas, desde el PR 31): `account create <cuenta>`, `account password <cuenta>`, `account ban <cuenta> [días]`, `account unban <cuenta>` y `account show <cuenta>`.

```toml
[database]
url_env = "DATABASE_URL"         # the name of the variable that holds the address; never the address itself
connections = 5
acquire_seconds = 5

[passwords]                      # Argon2id; the defaults are the library's
```

- `create` y `password` piden la contraseña en la línea siguiente; `create`, además, el código personal.
- Cuenta: de 1 a 10 letras o números ASCII. Contraseña: de 1 a 10 caracteres ASCII imprimibles, sin espacio (el cliente manda la página de códigos de Windows, no UTF-8; el original distingue mayúsculas). Código personal: exactamente 7 dígitos (el campo del cliente para borrar un personaje solo deja escribir dígitos hasta 7, y el teclado del baúl exige 7; decidido por Emanuel el 2026-12-16).
- Antes de escribir, consultar la documentación de `argon2` con Context7.
- **La consola de `mu-login` es un editor con historial (`reedline`, [registro.md](../registro.md#la-consola)):** todo lo que se escribe puede quedar en el archivo de historial. Por eso `create` y `password` no reciben la contraseña en la línea de la orden; el editor tiene que dejar de guardar la línea siguiente (que no entre en el historial) antes de escribir estas órdenes. Se suma el registro de las órdenes `account` en la tabla `COMMANDS`, con su resumen.

- [ ] **Paso 1: pruebas que fallan**

```rust
#[test] fn knows_every_account_command()
#[test] fn names_what_a_command_lacks()                               // "account create" without a name
#[sqlx::test] fn a_created_account_has_an_argon2id_hash()
#[sqlx::test] fn refuses_a_name_the_packet_cannot_carry()             // 11 bytes; a space; an accent
#[sqlx::test] fn refuses_a_password_longer_than_ten_bytes()
#[sqlx::test] fn says_the_name_is_taken()
#[sqlx::test] fn a_banned_account_shows_until_when()
// with the real program
fn the_password_never_reaches_the_log_or_the_screen()
fn says_the_database_does_not_answer_and_keeps_serving()
```

- [ ] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa. **Paso 5:** `README.md`; commit `mu-login: accounts from the console`.

### Tarea 9: la lista de mundos sale de la base

**Archivos:** `crates/storage/{migrations/0002_worlds.sql,src/worlds.rs}`, `apps/mu-login/src/{directory,config,program,report}.rs`, `config/mu-login.example.toml`, `README.md`

**Usa:** `protocol::WorldCode`. **Deja listo:**

```rust
pub struct WorldId(i16);
pub struct RunId(Uuid);
pub struct WorldAnnouncement { pub id: WorldId, pub name: String, pub address: String, pub port: u16, pub max_players: u32, pub is_listed: bool }
pub struct ListedWorld { pub id: WorldId, pub name: String, pub address: String, pub port: u16, pub player_count: u32, pub max_players: u32,
                         pub is_listed: bool, pub is_accepting_players: bool, pub seconds_since_seen: Option<u32> }
pub enum Announcement { Started(RunId), Occupied { retry_after: Duration } }   // Occupied: another run renewed it within `takeover_after`
pub enum Renewal { Renewed, Replaced }                  // Replaced: another run announced this world
impl Database {
    pub async fn announce_world(&self, world: &WorldAnnouncement, takeover_after: Duration) -> Result<Announcement, StorageError>;   // a new run, not accepting yet; it does not take a world renewed within `takeover_after`, and takes at once one that retired
    pub async fn renew_world(&self, id: WorldId, run: RunId, player_count: u32, is_accepting_players: bool) -> Result<Renewal, StorageError>;
    pub async fn retire_world(&self, id: WorldId, run: RunId) -> Result<(), StorageError>;
    pub async fn list_worlds(&self) -> Result<WorldList, StorageError>;   // the rows it reads, and the ones it leaves out with why
}
```

- `[[world]]` sale de la configuración de `mu-login`. Entra `[worlds]`, con `refresh_seconds = 5` y `seen_within_seconds = 30`.
- **Estado de un mundo:** cerrado si no acepta jugadores o hace más de 30 s que no renueva; lleno si no le quedan lugares; si no, abierto, con carga igual al porcentaje de lugares ocupados, nunca más de 99.
- Si la base no contesta, sigue la última lista, envejecida con el reloj de `mu-login`: a los 30 s todos figuran cerrados.
- Una fila que no se puede leer (un `last_seen_at` infinito, que solo deja un SQL escrito a mano) queda fuera de la lista y el registro la nombra una vez; los demás mundos se siguen mostrando. Se valida en el código, no con un `CHECK` (decisión de Emanuel, 2026-12-16). `announce_world` toma un mundo con esa fecha como libre.

- [ ] **Paso 1: pruebas que fallan**

```rust
#[sqlx::test] fn a_world_that_renews_is_listed_with_its_players()
#[sqlx::test] fn a_second_run_of_a_world_replaces_the_first()         // the old run's renewal answers Replaced
#[test] fn a_world_seen_30_seconds_ago_is_open_and_at_31_closed()
#[test] fn a_world_that_does_not_accept_players_is_closed()           // load 128
#[test] fn a_world_with_no_place_left_is_full()                       // load 100
#[test] fn the_load_is_the_share_of_places_taken()                    // 50 of 200 -> 25; 199 of 200 -> 99
// with the real program
fn the_recorded_conversation_gives_the_same_bytes_from_the_database() // the world of the recording, with load 1
fn keeps_the_last_list_while_the_database_does_not_answer()
fn starts_without_a_database_and_lists_no_world()                     // without the layer, C2 00 07 F4 06 00 00
fn the_log_file_names_a_world_row_it_cannot_read_and_the_others_stay_listed()
#[sqlx::test] fn a_world_seen_at_an_infinite_time_is_left_out_and_named()   // infinity and -infinity
#[sqlx::test] fn a_second_run_takes_a_world_seen_at_an_infinite_time()
```

- [ ] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa; las demás pruebas de la etapa 1 siguen pasando con el mundo anotado en la base. **Paso 5:** commit `mu-login: the world list comes from the database`.

---

## C. El mundo

### Tarea 10: `game`, quién ve a quién y caminar

**Archivos:** `crates/game/src/{lib,cell,terrain,view,walk,world}.rs`, `tests/architecture/tests/dependencies.rs`

**Deja listo:**

```rust
pub struct Cell { pub x: u8, pub y: u8 }
pub enum Direction { /* 0 to 7, numbered as the client does */ }
pub struct Terrain;     impl Terrain { pub fn new(cells: Box<[u8; 65536]>) -> Terrain; pub fn can_walk(&self, cell: Cell) -> bool; pub fn is_safe(&self, cell: Cell) -> bool; }
pub struct MapNumber(pub u8);
pub struct ClassKey(pub String);
pub enum VisibilityUpdate { Simultaneous, Sequential }
pub struct MapRules { pub terrain: Terrain, pub view_cells: u8, pub step: Duration, pub start_tolerance_cells: u8, pub longest_path_steps: u8 }
pub struct PlayerId;    // slot and use number: a late answer never reaches whoever took the slot
pub struct Arrival { pub name: String, pub class: ClassKey, pub map: MapNumber, pub cell: Cell, pub facing: Direction }
pub struct Path { pub from: Cell, pub steps: Vec<Direction>, pub facing: Direction }
pub struct Sighting { pub player: PlayerId, pub name: String, pub class: ClassKey, pub cell: Cell, pub target: Cell, pub facing: Direction }
pub enum Fact {
    Appeared { to: PlayerId, who: Vec<Sighting> },
    Disappeared { to: PlayerId, who: Vec<PlayerId> },
    Walking { to: PlayerId, who: PlayerId, target: Cell, facing: Direction },
    WalkRefused { player: PlayerId, at: Cell },
}
impl World {
    pub fn new(maps: BTreeMap<MapNumber, MapRules>) -> World;
    pub fn with_visibility(maps: BTreeMap<MapNumber, MapRules>, visibility_update: VisibilityUpdate) -> World;
    pub fn enter(&mut self, arrival: Arrival, facts: &mut Vec<Fact>) -> Result<PlayerId, EnterError>;
    pub fn walk(&mut self, player: PlayerId, path: Path, now: Duration, facts: &mut Vec<Fact>);
    pub fn advance(&mut self, now: Duration, facts: &mut Vec<Fact>);   // the steps that are due
    pub fn leave(&mut self, player: PlayerId, facts: &mut Vec<Fact>);
    pub fn where_is(&self, player: PlayerId) -> Option<(MapNumber, Cell)>;
    pub fn is_in_a_safe_zone(&self, player: PlayerId) -> bool;
}
```

- Las direcciones son las del cliente: 0 (−1, −1), 1 (0, −1), 2 (1, −1), 3 (1, 0), 4 (1, 1), 5 (0, 1), 6 (−1, 1) y 7 (−1, 0).
- Cada mapa es dueño de sus jugadores y de su grilla. El personaje avanza una celda por cada tiempo de paso; `Walking` avisa una vez, con la celda final.
- `World::new` actualiza la vista después de aplicar todos los pasos del mapa que vencen en el mismo instante. `World::with_visibility` permite elegir además la actualización después de cada paso. Si vencieron pasos de distintos instantes, se procesan en orden y se conservan los cambios de vista entre ellos.
- Al recibir un camino de un jugador vigente, se aplican primero todos los pasos con plazo cumplido de su mapa según el modo de visibilidad. El camino nuevo se valida desde la posición resultante.
- Se rechaza todo camino que supere `longest_path_steps` antes de planificarlo. La primera generación admite hasta 14 pasos por pedido.
- `WalkRefused` corrige al que hizo el pedido. Si el rechazo cancela una marcha en curso, los observadores que aún lo ven reciben `Walking` con la celda y la dirección actuales.

- [x] **Paso 1: pruebas que fallan**

```rust
#[test] fn two_players_in_view_see_each_other_appear()
#[test] fn a_player_out_of_view_sees_nothing()
#[test] fn a_walk_is_told_to_the_walker_and_to_whoever_sees_it()   // the path of task 6: target (0xB3, 0x74), facing 7
#[test] fn the_position_advances_one_cell_per_step_time()          // after one: (0xB5, 0x73); after three: (0xB3, 0x74)
#[test] fn walking_into_view_makes_both_appear_and_out_of_it_disappear()
#[test] fn a_path_through_a_blocked_cell_is_refused_and_nobody_sees_it()
#[test] fn a_path_that_starts_too_far_from_the_player_is_refused()  // the fact says where the player is
#[test] fn a_new_path_replaces_the_one_in_progress()
#[test] fn a_replacement_applies_due_steps_using_the_maps_visibility_mode()
#[test] fn a_refused_replacement_cancels_the_path_in_progress()
#[test] fn a_path_at_the_limit_is_accepted()
#[test] fn a_path_longer_than_the_limit_is_refused()
#[test] fn a_player_who_leaves_is_seen_to_disappear()
#[test] fn an_old_id_does_nothing_once_its_slot_was_reused()
#[test] fn nobody_enters_on_a_blocked_cell_or_an_unknown_map()
proptest! { fn whatever_the_paths_nobody_stands_on_a_blocked_cell(..) }
```

- [x] **Paso 2:** `cargo test -p game`. Falla. **Paso 3:** implementar, con `slotmap` para los identificadores (consultar su documentación con Context7). **Paso 4:** pasa. **Paso 5:** commit `game: who sees whom, and walking`.

### Tarea 11: `content`, los datos de la generación

**Archivos:** `crates/content/src/{lib,generation,maps,classes}.rs`, `crates/content/examples/import_terrain.rs`, `generations/season-1/generation.toml`, `generations/season-1/content/{maps,classes,characters}.toml`, `generations/season-1/content/maps/{lorencia,noria}.cells`

**Usa:** `game::{MapNumber, MapRules, Terrain, ClassKey, Cell, VisibilityUpdate}`. **Deja listo:**

```rust
pub struct Generation { pub name: String, pub protocol: String, pub maps: BTreeMap<MapNumber, MapRules>, pub visibility_update: VisibilityUpdate, pub classes: Vec<ClassData>, pub characters: CharacterRules }
pub struct ClassData { pub key: ClassKey, pub strength: u16, pub agility: u16, pub vitality: u16, pub energy: u16, pub command: u16,
                       pub health: f32, pub mana: f32, pub start_map: MapNumber, pub start_cell: Cell, pub needs_a_character_of_level: Option<u16> }
pub struct CharacterRules { pub per_account: u8, pub name_pattern: String }
pub fn load(folder: &Path) -> Result<Generation, ContentError>;
pub fn load_for_server(folder: &Path, settings: &Path) -> Result<Generation, ContentError>;
```

- Un `.cells` son 256 líneas de 256 dígitos hexadecimales: los bits de cada celda de `Terrain<N>.att` que lee el servidor. `import_terrain` lo escribe a partir del original, que no se sube.
- El Dark Lord tiene los cinco atributos del error 28. El usuario eligió 110 de vida y 60 de maná de la tabla del GameServer. Ambos valores se pueden ajustar por servidor.
- `load` carga la generación. `load_for_server` aplica además un [archivo de ajustes](../../../config/content.example.toml) a esa instancia. Una referencia desconocida o un dato inválido da archivo, línea y motivo. Un fallo al leer un archivo da la ruta y el motivo. Los límites de creación se configuran por clase. El ejemplo base pide nivel 220 para Magic Gladiator y no exige otro personaje para Dark Lord. El nivel 0 elimina el requisito en la generación y en los ajustes del servidor.
- La generación usa 333 ms por celda, redondeando el paso recto del cliente de 3 celdas por segundo. Cada servidor puede cambiar el intervalo. El intervalo base y los ajustes admiten desde 0 ms (movimiento inmediato) hasta el `max_step_milliseconds` que fija la generación (5000 ms en season-1). `longest_path_steps` limita la cantidad de pasos por pedido (14 en season-1). La elfa comienza en Noria (175, 112) y las demás clases en Lorencia (133, 127). Son celdas transitables dentro de las áreas de ingreso, elegidas para el ejemplo. Cada servidor puede indicar otro mapa y otra celda por clase.
- `visibility_update` admite `"simultaneous"` (predeterminado) y `"sequential"`. La generación define el criterio en `content/maps.toml` y cada servidor puede cambiarlo en su archivo de ajustes. Al crear el mundo se pasa `generation.visibility_update` a `World::with_visibility`.
- El lector y la simulación funcionan en memoria. La tarea 14b conectará los archivos con `mu-world`.

- [x] **Paso 1: pruebas que fallan**

```rust
#[test] fn reads_the_generation()                                  // name "season-1", protocol "custom-1.02.09"
#[test] fn names_file_and_line_of_a_wrong_value()
#[test] fn rejects_a_map_that_is_not_256_by_256()
#[test] fn rejects_a_class_born_on_a_blocked_cell()
#[test] fn lorencia_is_the_original_terrain()                      // (133, 127) can be walked; one safe and one blocked cell, from the evidence
#[test] fn the_classes_are_born_with_the_original_numbers()        // DW 18-18-15-30, 60 and 60; DK 28-20-25-10, 110 and 20; elf 22-25-20-15, 80 and 30; MG 26-26-26-26, 110 and 60
#[test] fn the_dark_lord_is_born_with_the_official_numbers()       // 26-20-20-15 and 25 of command
#[test] fn a_magic_gladiator_needs_a_character_of_level_220()
```

- [x] **Paso 2:** falla. **Paso 3:** implementar y convertir los dos mapas. **Paso 4:** pasa. **Paso 5:** anotar el Dark Lord en `docs/differences.md`; commit `content: the data of season 1`.

### Tarea 12: `storage`, personajes y sesiones

**Archivos:** `crates/storage/{migrations/0003_characters_sessions.sql,src/{characters,sessions}.rs}`

**Deja listo:**

```rust
pub struct CharacterId(i64);
pub struct SessionToken(Uuid);
pub struct CharacterSummary { pub id: CharacterId, pub slot: u8, pub name: String, pub class: String, pub level: u16, pub is_blocked: bool }
pub struct NewCharacter { /* name, class, the numbers it is born with, map and cell */ }
pub struct StoredCharacter { /* what the entry to the world sends */ }
pub enum Creation { Created(CharacterSummary), NameTaken, NoFreeSlot }
pub enum Deletion { Deleted, NotFound, InUse }
pub enum Restoration { Restored(CharacterSummary), NotFound, NoFreeSlot }
pub struct SessionObservation { /* private session and world state */ }
pub enum Opening { Opened(SessionToken), AlreadyOpen { world: WorldId, world_seconds_since_seen: Option<u32>, observation: SessionObservation } }
pub enum Takeover { Replaced(SessionToken), Changed }
pub enum Selection { Selected, SessionGone, CharacterUnavailable }
impl Database {
    pub async fn list_characters(&self, account: AccountId) -> Result<Vec<CharacterSummary>, StorageError>;
    pub async fn create_character(&self, account: AccountId, character: &NewCharacter, slots: u8) -> Result<Creation, StorageError>;
    pub async fn load_character(&self, account: AccountId, name: &str) -> Result<Option<StoredCharacter>, StorageError>;
    pub async fn delete_character(&self, account: AccountId, name: &str) -> Result<Deletion, StorageError>;
    pub async fn restore_character(&self, name: &str, slots: u8) -> Result<Restoration, StorageError>;
    pub async fn purge_deleted_characters(&self, older_than_days: u32) -> Result<u64, StorageError>;
    pub async fn open_session(&self, account: AccountId, world: WorldId) -> Result<Opening, StorageError>;
    pub async fn take_over_session(&self, account: AccountId, world: WorldId, observed: &SessionObservation) -> Result<Takeover, StorageError>;
    pub async fn play_character(&self, token: SessionToken, character: Option<CharacterId>) -> Result<Selection, StorageError>;
    pub async fn close_session(&self, token: SessionToken) -> Result<(), StorageError>;
    pub async fn clear_sessions_of(&self, world: WorldId, run: RunId) -> Result<u64, StorageError>;
}
```

- **Borrado.** Si el personaje sigue seleccionado, la base devuelve `InUse` y conserva la sesión. La selección y el borrado se excluyen para la misma cuenta. [OpenMU](https://github.com/MUnique/OpenMU/blob/83d04c29604ba0135dbe38a682db137620c96744/src/GameLogic/PlayerActions/Character/DeleteCharacterAction.cs#L32-L37) exige estar en la selección. [TrinityCore](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/game/Handlers/CharacterHandler.cpp#L617-L627) y [AzerothCore](https://github.com/azerothcore/azerothcore-wotlk/blob/05414bd894b554658df7ab11f4b448137d83af41/src/server/game/Handlers/CharacterHandler.cpp#L665-L671) rechazan borrar un personaje conectado.
- **Apertura y selección.** La apertura se serializa por cuenta. Consulta la sesión existente bajo ese bloqueo y devuelve `AlreadyOpen` si la hay. Para seleccionar un personaje o volver a la selección, bloquea la cuenta y su sesión. Devuelve `SessionGone` si el token perdió la sesión y `CharacterUnavailable` si el personaje no existe, está borrado o pertenece a otra cuenta.
- **Reemplazo.** Solo se puede tomar la sesión observada. Si cambió o se cerró, `Changed` obliga a volver a consultar. Al cambiar de mundo también se comprueba que el mundo anterior siga en la misma ejecución y sin renovar su registro. Es una adaptación a PostgreSQL de la [escritura condicional de OpenMU](https://github.com/MUnique/OpenMU/blob/83d04c29604ba0135dbe38a682db137620c96744/src/Dapr/CentralServer.Host/PersistentLoginServer.cs#L103-L128). La tarea 16 decide cuándo se permite el reemplazo según [caídas y respaldos](../caidas-y-respaldos.md). En el mismo mundo se conserva la selección para retomar el personaje. En otro mundo se vuelve a elegir.
- **Limpieza.** Solo la ejecución que posee el registro del mundo puede borrar sus sesiones. Se comprueba el mismo `RunId` que se usa al renovar y retirar el mundo.

- [x] **Paso 1: pruebas que fallan** (`#[sqlx::test]`)

```rust
fn five_characters_take_the_places_in_order_and_the_sixth_has_none()
fn a_name_is_taken_whatever_the_case()
fn nothing_is_created_when_the_place_cannot_be_found()         // error 4: no other character is overwritten
fn another_accounts_character_cannot_be_loaded()               // Ok(None)
fn a_deleted_character_leaves_the_list_and_frees_its_place()
fn the_name_of_a_deleted_character_stays_taken()
fn a_restored_character_takes_the_first_free_place()
fn a_purge_removes_only_what_was_deleted_long_ago()            // 31 days yes, 29 no
fn the_largest_retention_period_keeps_finite_deletion_dates()
fn a_purge_uses_elapsed_days_across_a_time_zone_change()
fn a_second_session_for_the_account_is_not_opened()            // AlreadyOpen, with its world
fn an_existing_session_can_be_observed_when_the_new_world_refuses_inserts()
fn after_a_takeover_the_old_token_can_do_nothing()
fn a_world_clears_only_its_own_sessions()
fn a_session_cannot_play_another_accounts_character()
fn a_character_in_use_cannot_be_deleted_until_it_leaves_play()
fn selection_and_deletion_cannot_both_win()
fn only_one_replacement_of_the_observed_session_wins()
fn a_world_that_renewed_after_observation_keeps_its_session()
fn a_different_world_run_with_the_same_heartbeat_keeps_its_session()
fn an_old_run_cannot_clear_the_new_runs_sessions()
```

- [x] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa, y `check_schema.sh` también. **Paso 5:** commit `storage: characters and sessions`.

### Tarea 13: conexiones del juego (`runtime`)

**Archivos:** `crates/runtime/src/{serve,connection,outbox,limits,stats}.rs`, `apps/mu-login/src/program.rs`

**Usa:** `protocol::{cipher, ClientLayer}`. **Deja listo:**

```rust
pub struct Transport { pub layer: Arc<dyn ClientLayer>, pub encrypted: bool }
pub struct Service { pub transport: Transport, pub limits: Limits, pub stats: Stats }
pub struct Outbox;      // what the server sends without being asked; cheap to clone
impl Outbox { pub fn push(&self, packet: Packet) -> Result<(), PushRefused>; pub fn close(&self); }
pub enum PushRefused { Full, Closed }
pub struct Limits { /* ... */ pub outbox_bytes: usize }
pub enum CloseReason { /* ... */ BadCipher, OutboxFull, Ended }
pub async fn serve<S: Session>(listener: TcpListener, service: Service, open: impl Fn(SocketAddr, Outbox) -> S + Send + Sync + 'static, shutdown: CancellationToken);
```

- **Al llegar:** cortar, `Inbound::open`, `layer.inbound`, sesión. **Al salir:** `layer.outbound`, `Outbound::seal`, `layer.wire`, socket.
- `push` no espera nunca. El límite `[limits].outbox_bytes` cuenta los bytes lógicos que se encolaron hasta que termina su escritura. El ejemplo de `mu-login` usa 65 536 bytes. Si un envío supera el límite, la conexión se cierra. Lo que espera sale junto, en una escritura.
- `runtime` cuenta los motivos que ve ella. Un cierre que decide el programa es `Refused` si rechazó al cliente y `Ended` si terminó bien (`Outbox::close`); el porqué lo sabe y lo cuenta el programa. Cada paquete encolado antes de que esté lista una respuesta sale primero. Al rechazar o cerrar, se vacía la cola y se envía la respuesta disponible sin despachar otro pedido.

- [x] **Paso 1: pruebas que fallan**

```rust
#[tokio::test] async fn a_c3_with_the_wrong_serial_closes_only_that_connection()
#[tokio::test] async fn what_is_pushed_arrives_in_order_between_the_replies()
#[tokio::test] async fn a_cross_thread_push_leaves_before_the_reply_it_preceded()
#[tokio::test] async fn a_push_made_before_the_reply_leaves_first_when_the_outbox_closes()
#[tokio::test] async fn pushes_that_wait_leave_in_one_write()
#[tokio::test] async fn a_client_that_does_not_read_is_closed_when_its_outbox_fills()   // and `push` returns at once
#[tokio::test] async fn a_closed_outbox_ends_the_connection_after_sending_what_was_pending()
#[tokio::test] async fn with_the_game_layer_every_byte_leaves_xored()
```

- [x] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa; las pruebas de `mu-login` no cambian. **Paso 5:** commit `runtime: encrypted connections with a bounded outbox`.

### Tarea 13b: la codificación del texto

Sumada el 2026-12-16 por decisión del usuario: [`codificacion-del-texto.md`](../codificacion-del-texto.md). Es protocolo, como el bloque A; va acá porque la tarea 14b es la primera que la usa.

**Archivos:** `Cargo.toml`, `crates/protocol/{Cargo.toml,src/{lib,text_encoding}.rs,src/profiles/wire.rs,tests/text_encoding.rs}`, `tools/protocol-gen/src/{model,check,rust,tests_out,pages}.rs`, `protocols/custom-1.02.09/game/{login,character-list,select-character}.toml`, lo que el generador vuelve a escribir, `docs/differences.md`

**Suma al formato:** `charset = "client"` en un campo `text` o `secret`: es texto del jugador y viaja en la codificación del servidor. Sin él, el campo es un identificador, y es ASCII en cualquier servidor. Lo llevan la contraseña y los nombres de personaje. La cuenta, la versión, el serial y la dirección quedan sin él.

**Deja listo:**

```rust
pub enum TextEncoding { Ascii, Windows1252, Utf8 }      // a closed list: a page joins it with its test
impl FromStr for TextEncoding                           // "ascii", "windows-1252" and "utf-8", the names the configuration uses
impl TextEncoding {
    pub fn decode(self, bytes: &[u8]) -> Option<String>;    // None: not text in this encoding
    pub fn encode(self, text: &str) -> Option<Vec<u8>>;     // None: a letter this encoding does not have
}
// a message with a `charset = "client"` field takes the encoding; the others do not change
impl Login { pub fn read(packet: &Packet, encoding: TextEncoding) -> Result<Option<Login>, ReadError>; }
impl CharacterList { pub fn write(&self, encoding: TextEncoding) -> Result<Packet, WriteError>; }
```

- **Estricto en los dos sentidos.** Lo que no se puede leer es `NotText`. Lo que no entra en la página es un error nuevo al escribir, que no muestra un secreto. Nunca `U+FFFD`, `?` ni la letra más parecida.
- **Los largos se miden en bytes ya codificados.**
- **Un identificador es ASCII al leer y al escribir.** Las direcciones de mundo admiten solo ASCII gráfico (bytes `21` a `7E`). `mu-world` rechaza valores de `host` fuera de ese rango. Si la base contiene una dirección fuera de ese rango, `mu-login` avisa y omite el mundo.
- **No cambia qué se acepta:** la contraseña sigue en ASCII imprimible y el nombre en su patrón. Eso se decide después de la tarea 23.
- Los caracteres de control los rechaza la regla de cada campo, no esta tarea.
- `crates/protocol` no lee la configuración: la codificación le llega como dato.
- Los ejemplos de los archivos siguen en ASCII, así el generador no necesita la librería. Las pruebas generadas usan `Ascii`.
- Antes de escribir, leer la documentación de `encoding_rs` en su crate (Context7 no la tiene). Su `encode` reemplaza lo que no entra por `&#NNN;` y solo avisa con una bandera; sus nombres de página toman `ascii` y `latin1` como Windows-1252.

- [x] **Paso 1: pruebas a mano, que fallan.** Los bytes salen de la investigación del cliente: pegados en una ventana del original, `é` da `E9` y `€` da `80`.

```rust
#[test] fn reads_an_accent_in_the_page_of_the_server()          // windows-1252: 4A 6F 73 E9 -> "José"
#[test] fn writes_the_euro_sign_as_the_client_does()            // windows-1252: "€" -> 80
#[test] fn refuses_to_write_a_letter_the_page_does_not_have()   // windows-1252: "漢" is an error, never 3F
#[test] fn refuses_bytes_that_are_not_utf_8()                   // utf-8: 4A 6F 73 E9 is NotText, never "Jos\u{FFFD}"
#[test] fn ascii_refuses_any_other_byte_in_both_directions()    // "sesión" is not written; E9 is not read
#[test] fn measures_a_field_in_encoded_bytes()                  // ten "ñ" fit in 10 bytes of windows-1252 and not of utf-8
#[test] fn an_identifier_is_ascii_in_every_encoding()           // a host with "ñ" is refused even with utf-8
#[test] fn any_byte_of_windows_1252_comes_back_unchanged()      // 01 to FF: what one client sends, another receives
#[test] fn a_password_with_an_accent_is_never_printed()
#[test] fn knows_only_the_names_of_the_configuration()          // "latin1" and "cp1252" are refused
proptest! { fn reading_text_never_panics(bytes in vec(any::<u8>(), 0..64)) }
```

- [x] **Paso 2:** falla. **Paso 3:** implementar y regenerar; `cargo run -p protocol-gen -- --check` pasa. **Paso 4:** pasa; las pruebas de `mu-login` no cambian. **Paso 5:** anotar en `docs/differences.md` que el original no interpreta el texto y el nuevo rechaza lo que no es de la codificación declarada; commit `feat(protocol): read and write text in the encoding of the server`.

### Tarea 14: `mu-world`, el programa y su registro en la base

**Estado: hecha** (adelantada por pedido de Emanuel, 2026-12-16, sobre el PR de la tarea 9). El programa no tiene hilo del mundo ni juego: eso es la tarea 14b.

**Archivos:** `apps/mu-world/{Cargo.toml,src/{main,lib,args,config,program,command,countdown,registry,report}.rs,tests/behavior/}`, `config/mu-world.example.toml`, `crates/storage/src/worlds.rs`, `tests/architecture/tests/dependencies.rs`, `AGENTS.md`, `README.md`

**Deja listo:** `mu-world [--config RUTA]`, con las órdenes `status`, `shutdown [segundos]`, `help` y `quit`.

```toml
[world]
id = 0
name = "Principal"
host = "192.0.2.10"              # what the client is told: 15 bytes at most
max_players = 1000
listed = true

[client]
listen = "0.0.0.0:55901"         # its port is the one announced

[registry]
renew_seconds = 10
takeover_seconds = 30            # must be longer than renew_seconds

[shutdown]
longest_countdown_seconds = 3600 # `shutdown N` refuses a longer N
```

- Las secciones `[log]`, `[console]` y `[database]` son las de `mu-login`, y las dos las leen de la crate `crates/config` (decisión de Emanuel, 2026-12-16: no esperar al tercer programa).
- **Al arrancar:** leer la configuración, abrir la consola y el registro, conectarse a la base **sin esperarla** (si falta la variable o no contesta, no arranca y dice por qué), aplicar las migraciones y anunciarse; si la base rechaza el anuncio (por ejemplo, otro número ya tiene ese nombre), se apaga y dice por qué. `Registry` (`registry.rs`) lo hace en su propia tarea: lee de un `watch` cuántos jugadores tiene y si acepta, y hoy son siempre 0 y no.
- **Regla «no pisa un mundo vivo»:** si otro `mu-world` renovó ese número hace `takeover_seconds` o menos, el nuevo espera (`Waiting`, se ve en `status`) hasta que venza; si el viejo se retiró, entra de una. Reemplaza la prueba `a_second_mu_world_with_the_same_number_makes_the_first_stop`. Si la renovación contesta `Replaced` (otro tomó el número), el mundo se apaga.
- **Renueva** cada `renew_seconds`. Si la base no contesta, o rechaza la renovación, lo anota una vez (`status` dice cuál de las dos), sigue intentando y la fila envejece hasta figurar cerrada.
- **Al apagar** (`quit`, `shutdown`, Ctrl+C en la línea de órdenes o `SIGTERM`): retira la fila y recién entonces termina. `shutdown N` espera N segundos; sin número, para de una.
- Sin `Dockerfile` ni `compose.yaml` todavía: el servicio `mu-world` entra con la 14b, cuando escuche.
- **Espera más larga:** `shutdown N` acepta N hasta `longest_countdown_seconds` (propuesta: una hora); más que eso se rechaza y el mundo sigue.

- [x] **Pruebas** (en `crates/storage/src/worlds/tests.rs` y `apps/mu-world/tests/behavior/`)

```rust
fn a_second_run_does_not_take_a_world_that_just_renewed()
fn a_second_run_takes_a_world_that_stopped_renewing()
fn a_second_run_takes_at_once_a_world_that_retired()
fn a_second_world_waits_for_the_live_one_and_does_not_stop_it()
fn a_world_that_another_one_took_stops()
fn a_world_that_stops_leaves_the_table_closed_at_once()
fn a_shutdown_past_the_longest_countdown_is_refused_and_the_world_keeps_running()
fn the_terminate_signal_leaves_the_world_closed()
fn does_not_start_without_the_database_and_says_why()
fn the_world_a_live_one_holds_is_not_taken_by_a_new_program()
fn a_world_whose_name_another_number_uses_stops_with_the_refusal()
fn a_refused_renewal_shows_refused_and_the_world_keeps_trying()
fn does_not_start_when_another_world_has_its_name_and_says_why()
```

### Tarea 14b: `mu-world`, el hilo del mundo y el juego

**Archivos:** `apps/mu-world/src/{world_thread,…}.rs`, `config/mu-world.example.toml`, `Dockerfile`, `compose.yaml`, `README.md`

**Usa:** `game::World`, `content::{load, load_for_server}`, `runtime::{accept_until, Outbox}`, y el `Registry` de la tarea 14. **Suma:** la sección `[world] generation`, `[client] obfuscation`, `version`, `serial` y `text_encoding = "windows-1252"`, y la orden `players`.

```rust
pub enum ToWorld { Enter { arrival: Arrival, player_index: u16, outbox: Outbox, entered: oneshot::Sender<Result<PlayerId, EnterError>> },
                   Walk { player: PlayerId, path: Path }, Leave { player: PlayerId }, Time(Duration), Stop }
pub struct WorldHandle;     impl WorldHandle { pub fn send(&self, message: ToWorld) -> Result<(), WorldGone>; pub fn turns(&self) -> u64; }
pub fn spawn_world(world: World, limits: WorldLimits) -> std::io::Result<(WorldHandle, std::thread::JoinHandle<()>)>;
```

- El hilo es un `std::thread` que lee con `blocking_recv`. Una tarea le manda `Time`. Cada hecho se pasa a paquetes (`profile/custom_1_02_09.rs`) y va al `Outbox` de quien lo tiene que ver.
- El saludo asigna el índice que viaja en los paquetes. El hilo publica el recuento y la lista de nombres de `players`. Las pruebas le mandan entradas y recorridos directamente. La sesión TCP envía el saludo y los avisos. El ingreso por cuenta empieza en la tarea 15 y los pedidos de caminar se conectan en la 18.
- En el ejemplo, `turn_milliseconds = 50`, `messages_per_player_per_turn = 20` y `pending_messages_per_player = 50`. Los recorridos pendientes conservan su orden. Si se supera el tope se cierra solo esa conexión. El pedido de apagado tiene prioridad sobre la cola.
- El perfil aporta `0D`, `12` y `14`. Para `12` se usa provisionalmente el registro de 44 bytes que lee el cliente y se dejan en cero los 17 bytes del equipo. La [evidencia](../evidencia/gameserver.md) también documenta una captura de 32 bytes. Falta comprobarlo con dos clientes en la tarea 23.
- **Al arrancar:** además de lo de la tarea 14, leer la generación, validarla contra el perfil de protocolo y borrar las sesiones propias, y recién entonces aceptar jugadores: el mundo le pasa al `Registry` que acepta (y cuántos tiene) por el `watch` de `Presence`.
- Si hay una ruta de ajustes en `[world] content_settings`, aplicar ese archivo a la generación con `load_for_server`. Si se omite el ajuste, usar `load`. Las dos rutas se resuelven desde la carpeta del archivo de configuración. Una ruta configurada que no se puede leer impide el arranque. Pasar el modo de visibilidad efectivo a `World::with_visibility`.
- **Capacidad del perfil:** `mu-world` rechaza al arrancar una generación cuyo `per_account` supere las plazas del perfil o cuyo `name_pattern` pueda admitir un nombre que exceda el campo en la codificación del servidor. Para `custom-1.02.09` son cinco plazas y un campo de nombre de diez bytes. El perfil aporta ambos límites. Se usa `regex-syntax` para comprobar que todas las alternativas estén ancladas al nombre completo y acotadas en bytes. Se rechazan caracteres que el servidor no puede codificar.
- **Al apagar** (`shutdown`, `quit`, Ctrl+C en la línea de órdenes o `SIGTERM`): deja de aceptar, avisa la cuenta regresiva con un `0D`, cierra las conexiones, borra sus sesiones y retira el mundo (lo último ya lo hace la tarea 14). El ejemplo da 60 s para el cierre después de la cuenta regresiva. Se corta la escucha al iniciarla. El aviso editable `shutdown.notice` incluye `{seconds}` una vez. Se envía al inicio y cada segundo del tramo final configurable con `notice_last_seconds` (10 en el ejemplo, 0 para avisar solo al inicio).
- **El texto que escribe el servidor** (los avisos) se convierte con `text_encoding` al arrancar. Si alguno no entra en esa codificación, el programa no arranca y dice cuál.
- `compose.yaml`: el servicio `mu-world`, con `stop_grace_period: 90s` y `restart: unless-stopped`.

- [x] **Paso 1: pruebas que fallan**

```rust
#[test] fn rejects_a_text_encoding_it_does_not_know()               // "latin1"
#[test] fn rejects_a_notice_its_text_encoding_cannot_write()        // "sesión" with ascii; the error names the notice
#[test] fn rejects_obfuscation_in_a_build_without_it()
#[test] fn applies_the_selected_servers_content_settings_on_startup()
#[test] fn refuses_a_generation_the_protocol_cannot_carry()       // custom-1.02.09: 6 slots or a pattern allowing an 11-byte name
#[test] fn a_player_gets_at_most_its_share_of_messages_per_turn()   // world_thread: the rest wait for the next turn
// with the real program and the database
fn clears_its_sessions_and_only_then_is_listed_open()
fn sigterm_leaves_no_session_and_the_world_listed_closed()
fn a_shutdown_with_a_countdown_refuses_new_connections_at_once()
fn the_final_countdown_reaches_the_connected_client_before_shutdown()
fn a_blocked_writer_leaves_time_for_the_registry_to_clean_up()
fn only_the_player_overflowing_the_movement_queue_is_disconnected()
```

- [x] **Paso 2:** falla. **Paso 3:** implementar; `main` solo arma las piezas. **Paso 4:** pasa, con y sin `obfuscation`. **Paso 5:** `README.md`; commit `mu-world: world thread and game connections`.

### Tarea 15: entrar con cuenta y contraseña

**Archivos:** `protocols/custom-1.02.09/game/{keepalive,notice}.toml`, `apps/mu-world/src/{session,login}.rs`, `apps/mu-world/tests/behavior/{support,login}.rs`, `config/mu-world.example.toml`, `docs/differences.md`

**Usa:** `profiles::custom_1_02_09::game`, `storage::Database::find_account_for_login`. **Deja listo:** la sesión como una tabla: mensaje, estado en que vale (`Greeted`, `LoggedIn`, `Playing`) y qué hace. Un mensaje conocido fuera de su estado cierra; uno desconocido se ignora y cuenta para el límite.

**El orden, y lo que recibe el cliente:**

| Paso | Si falla |
|---|---|
| El ingreso llegó cifrado | Se cierra |
| La versión y el serial son los de la configuración | 6, y se cierra |
| No es el cuarto intento de esta conexión | 8, y se cierra |
| La cuenta y la dirección no pasaron su tope de fallos | 8, y se cierra |
| La base contesta | Aviso `0D` y 7. Se anota como error |
| La cuenta existe y la contraseña coincide | 0, en los dos casos |
| La cuenta no está bloqueada | 5 |
| No está adentro (tarea 16) | 3 |
| Hay lugar | 4 |
| | 1: entró |

- La contraseña se comprueba fuera del hilo del mundo y de las tareas de red (`spawn_blocking`), con un tope de comprobaciones a la vez. Si la cuenta no existe se comprueba igual, contra un hash fijo, para tardar lo mismo.
- El apoyo de las pruebas (`support.rs`) es un cliente mínimo que cifra con `protocol::cipher::client`.

- [x] **Paso 1: pruebas que fallan,** con el programa real y la base

```rust
fn greets_with_the_version_of_the_configuration()        // C1 0C F1 00 01 <key:2> "10209"
fn the_right_password_enters()                           // C1 05 F1 01 01
fn a_wrong_password_and_an_unknown_account_get_the_same_answer()   // C1 05 F1 01 00
fn a_banned_account_is_told_so()                         // 05
fn another_client_version_is_refused_and_closed()        // 06
fn the_fourth_attempt_is_closed_even_with_the_right_password()     // 08
fn too_many_failures_for_an_account_refuse_it_from_any_connection()
fn a_login_in_clear_is_closed()
fn a_full_world_says_so()                                // 04
fn a_stopped_database_is_named_and_is_not_a_missing_account()      // a notice and 07; with the database back, 01
fn a_notice_with_an_accent_arrives_in_the_encoding_of_the_server() // windows-1252: "ó" travels as F3, one byte
fn a_password_the_encoding_cannot_read_is_a_wrong_password()       // utf-8 and a lone E9: C1 05 F1 01 00, and the connection stays
fn the_password_never_reaches_the_log()
fn a_walk_before_the_login_closes_the_connection()
fn a_connection_that_never_logs_in_is_closed_after_30_seconds()
fn the_keepalive_renews_the_idle_limit()                 // silent for 61 s: closed; with one every 20 s: not
fn a_flood_of_logins_checks_few_passwords_at_once()      // never more than the limit; the world keeps turning
```

- [x] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa. **Paso 5:** anotar en `docs/differences.md` las cuatro diferencias (misma respuesta, «ya conectada» después de la contraseña, fallos por cuenta y por dirección, base caída); commit `mu-world: log in`.

### Tarea 16: una sesión por cuenta

**Integración.** La tarea 16 prueba la exclusión de cuentas con el programa y la retención con el hilo de juego. La tarea 18 comprueba el regreso a la posición actual y la salida visible tras 10 y 60 segundos con dos clientes de prueba.

**Archivos:** `protocols/custom-1.02.09/game/{ping,ping-reply}.toml`, `apps/mu-world/src/{presence,login,world_thread}.rs`, `apps/mu-world/tests/behavior/presence.rs`, `docs/differences.md`

**Usa:** `storage::{open_session, take_over_session, close_session}`, `game::World::is_in_a_safe_zone`. **Qué hace,** según [`reconexion.md`](../reconexion.md):

- **Con la contraseña correcta y la cuenta adentro de este mundo,** se le pregunta a la conexión vieja con `71`, dos veces. Si contesta, gana: el nuevo recibe 3 y el viejo un aviso. Si no, entra el nuevo y la vieja se cierra.
- **Si la sesión es de otro mundo:** vivo, el nuevo recibe 3; sin renovar su fila hace 2 minutos, entra.
- **Si se corta la conexión de alguien que está jugando,** el personaje queda 60 s en el mundo, quieto; 10 s en zona segura. Si vuelve a entrar en ese tiempo, lo retoma donde está, sin leerlo de la base. Si no, sale del mundo y se cierra la sesión.
- El personaje sin conexión ocupa su lugar hasta que vuelva o venza el plazo. Si era el último, el mundo sigue lleno y `mu-login` no entrega la dirección. Volver directamente a `mu-world` reutiliza el lugar.
- Desde el anuncio de apagado, tampoco se admite reemplazar una conexión. Si la transferencia sigue esperando un bloqueo en la base, el nuevo ingreso recibe 4 y la sesión anterior sigue abierta.
- Cada corte se anota: quién cerró, cómo y cuál fue el último mensaje. `status` los cuenta por motivo: salió, se cortó y volvió, se cortó y no volvió, la reemplazó otro ingreso.

- [x] **Paso 1: pruebas que fallan,** con el programa real

```rust
fn the_one_inside_wins_while_it_answers()                // the second gets 03; the first stays and is told
fn the_new_one_enters_when_the_old_one_does_not_answer() // within 6 s; the old connection is closed
fn someone_who_comes_back_in_time_is_where_it_walked_to()   // and nobody saw it leave
fn someone_who_does_not_come_back_is_seen_to_leave_after_60_seconds()
fn in_a_safe_zone_it_leaves_after_10_seconds()
fn a_session_of_a_world_that_stopped_renewing_does_not_block()      // seen 121 s ago
fn a_session_of_a_living_world_does()                    // 03
fn every_cut_is_logged_with_who_closed_and_the_last_message()
```

- [x] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa. **Paso 5:** anotar en `docs/differences.md` (hoy gana siempre el de adentro, y una conexión muerta traba la cuenta 60 s); commit `mu-world: one session per account`.

### Tarea 17: personajes: lista, crear y borrar

**Compatibilidad.** La respuesta de creación usa los 44 bytes que entrega la DLL al cliente. La lista solo anuncia la clase máxima disponible. Al crear, el servidor verifica el desbloqueo de cada clase por separado. La prueba de `GM` habilita nombres de dos letras en la configuración.

**Archivos:** `protocols/custom-1.02.09/game/{create-character,create-character-result,delete-character,delete-character-result}.toml`, `apps/mu-world/src/{characters,profile}.rs`, `apps/mu-world/tests/behavior/characters.rs`, `apps/mu-login/src/{command,accounts}.rs`, `docs/differences.md`

**Usa:** `content::{ClassData, CharacterRules}`, `storage::{list_characters, create_character, delete_character, restore_character, purge_deleted_characters}`.

- **Lista:** un registro de `0x22` bytes por personaje. Sin ítems todavía, el equipo va vacío. El byte 4 dice hasta qué clase se puede crear.
- **Crear:** el nombre se lee con la codificación del servidor (tarea 13b) y cumple el patrón (`regex`); antes de guardar, se comprueba que el nombre codificado con esa misma codificación quepa en el campo del perfil (10 bytes en `custom-1.02.09`); la clase existe y la cuenta cumple lo que pide; va al primer lugar libre. Resultados: 1 creado, 0 rechazado, 2 sin lugar.
- **Borrar:** pide el código personal, comprobado como la contraseña. Es un borrado suave. Resultados: 1 borrado; código equivocado, el 2, que es lo que manda el GameServer (el cliente muestra lo mismo para cualquier otro número que no sea 0, 1 ni 3).
- En `mu-login`: la orden `character restore <nombre>`, y una limpieza por día de lo borrado hace más de 30.

- [x] **Paso 1: pruebas que fallan,** con el programa real

```rust
fn an_account_without_characters_gets_an_empty_list()
fn the_list_has_one_record_per_character_in_the_order_of_their_places()   // the bytes of the fixture
fn a_created_character_is_in_the_next_list()             // result 1, with its name, place, level and class
fn the_sixth_character_has_no_place()                    // 2
fn a_name_already_taken_or_outside_the_pattern_is_refused()   // 0: "tester" against "Tester"; two letters; a space
fn webzen_and_gm_are_common_names()                      // "Webzen", "webzen1" and "GM" are created
fn a_multibyte_character_name_must_fit_the_wire_field()   // measured in bytes in the server encoding
fn a_name_with_an_accent_is_refused_by_the_pattern()     // 0: "José" in windows-1252; the connection stays
fn a_magic_gladiator_needs_its_level_220_character()
fn a_dark_lord_is_born_with_25_of_command()
fn deleting_with_the_wrong_code_deletes_nothing()
fn a_deleted_character_leaves_the_list_and_its_name_stays_taken()
fn character_restore_puts_a_deleted_character_back_in_the_list()            // mu-login
fn nothing_is_created_or_deleted_while_the_database_does_not_answer()   // and the player is told
```

- [x] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa. **Paso 5:** anotar en `docs/differences.md` (nombres por patrón y sin lista de palabras, borrado suave); commit `mu-world: character list, creation and deletion`.

### Tarea 18: entrar al mundo y verse caminar

**Archivos:** `protocols/custom-1.02.09/game/{inventory,quest-state-request,quest-state,players-appear,objects-disappear}.toml`, `apps/mu-world/src/{session,profile,world_thread}.rs`, `apps/mu-world/tests/behavior/world.rs`, `docs/differences.md`

**Usa:** `storage::{load_character, play_character}`, `ToWorld`, `game::Fact`, `profiles::custom_1_02_09::game`.

- **Al elegir personaje:** se lee de la base, fuera del hilo, y solo si es de la cuenta. Entra al mundo y recibe, en este orden, la entrada (`F3 03`, cifrada) y el inventario (`F3 10`, cifrado y vacío). Al `A0` del cliente se le contesta sin misiones.
- **`Appeared`** sale como `12` y **`Disappeared`** como `14`. **`Walking`** sale como `D3`, también para el que camina. **`WalkRefused`**, como lo que manda el GameServer en ese caso: el mismo `D3`, con la celda donde estaba el jugador, sin ningún aviso aparte.
- Al recibir un pedido de movimiento, contar el intervalo mínimo configurado desde el último pedido que pasó este control (100 ms en la primera generación), según [la evidencia](../evidencia/gameserver.md#lo-que-no-es-paquete). Los pedidos que llegan antes del mínimo se ignoran sin responder. Al retomar un personaje retenido se conserva el instante del último pedido admitido.
- El número de cada jugador en los paquetes es el que se le dio en el saludo; se reusa. `PlayerId` no viaja.
- No se manda la comprobación del ejecutable (`03`): se anota en `docs/differences.md`.

- [x] **Paso 1: pruebas que fallan,** con el programa real y dos clientes

```rust
fn entering_gives_the_character_and_an_empty_inventory()     // C3 F3 03 of 0x34 bytes with its cell and map, then C4 F3 10 with 0 items
fn another_accounts_character_cannot_be_entered()
fn two_players_near_each_other_see_each_other()              // each gets a 12 with the other's key, cell, class and name
fn a_walk_is_echoed_and_seen()                               // both get C1 08 D3 <key:2> B3 74 70
fn a_player_far_away_sees_neither()
fn a_path_from_somewhere_else_moves_nobody()
fn a_path_through_a_wall_moves_nobody()
fn a_walk_request_inside_the_receive_interval_is_ignored()
fn a_thousand_walks_in_a_second_close_only_that_client()
fn with_obfuscation_a3_is_a_walk_and_every_byte_leaves_xored()
fn the_one_who_leaves_is_seen_to_disappear()                 // a 14 with its key
```

- [x] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa, con y sin `obfuscation`. **Paso 5:** commit `mu-world: enter the world and walk`.

### Tarea 19: salir, y las opciones del cliente

**Archivos:** `protocols/custom-1.02.09/game/{close-request,close-result,client-settings,save-client-settings}.toml`, `crates/storage/src/characters.rs`, `apps/mu-world/src/{session,presence}.rs`, `apps/mu-world/tests/behavior/leaving.rs`

**Deja listo:** `Database::save_client_settings(token, character, settings)` y `Database::client_settings(character)`.

- `F1 02` del cliente: 0 cierra el juego, 1 vuelve a la selección, 2 a la lista de mundos. Durante los 5 s de espera manda un aviso `0D` por segundo con los segundos restantes y un texto configurable en `presence.leave_notice`. Al terminar contesta cifrado y el personaje sale del mundo.
- `F3 30`: las teclas y opciones. Se guardan cuando el cliente las manda y se devuelven al entrar. El plazo de salida limita la espera por un guardado pendiente. Un pedido que ya no tiene tiempo para guardarse se descarta, sin interrumpir la salida. Es lo único que esta etapa guarda de un personaje ya creado.

- [x] **Paso 1: pruebas que fallan,** con el programa real

```rust
fn back_to_the_selection_answers_after_5_seconds_and_lists_again()   // C3 05 F1 02 01; the others see it leave
fn closing_the_game_ends_the_session()                       // the account can log in again at once
fn back_to_the_world_list_ends_the_session()
fn walking_cancels_nothing_but_leaving_twice_counts_once()
fn the_settings_come_back_after_entering_again()
fn settings_longer_than_the_field_are_refused()
fn the_settings_of_another_accounts_character_cannot_be_written()
```

- [x] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa. **Paso 5:** commit `mu-world: leave, and the client's settings`.

### Tarea 20: caídas: pánico, cuelgue y reinicio

**Archivos:** `crates/runtime/src/watchdog.rs`, `apps/mu-world/src/{supervision,program}.rs`, `apps/mu-world/tests/behavior/crashes.rs`, `Cargo.toml`

**Deja listo:**

```rust
pub struct Watchdog;        // runtime
impl Watchdog { pub fn watch(last_turn: impl Fn() -> Instant + Send + 'static, limit: Duration, stalled: impl FnOnce() + Send + 'static) -> std::io::Result<Watchdog>; }
pub enum Failure { WorldPanicked, WorldStalled { last_message: &'static str }, DatabaseTaskPanicked, Replaced }   // mu-world
pub fn watch_world(world: WorldHandle, limit: Duration) -> std::io::Result<impl Future<Output = Failure>>;
```

- Si el sistema no puede crear el hilo del mundo o el del vigilante, se informa el error antes de anunciar el mundo.
- Un pánico del hilo del mundo o de la tarea de la base termina el proceso con un código distinto de cero. El de una conexión cierra solo esa conexión y cuenta un cierre `ended`.
- Antes de salir se termina lo ya pedido a la base, con 15 s de límite. El cierre de conexiones deja tiempo para limpiar las sesiones dentro de ese plazo. No se guarda nada de la memoria del mundo.
- El cierre de una sesión espera a que termine la creación o el borrado de personaje pendiente, incluso si PostgreSQL todavía no pudo bloquear la cuenta.
- El vigilante corre en otro hilo. Sin una vuelta en 60 s, anota el último mensaje atendido y termina por el mismo camino.
- Al arrancar se advierte si el intervalo entre vueltas alcanza o supera el límite del vigilante.
- El proceso que pierde el número del mundo también sale con error. No se compila con `panic = "abort"`.

- [x] **Paso 1: pruebas que fallan**

```rust
#[test] fn the_watchdog_fires_when_no_turn_is_given_in_its_limit()
#[test] fn the_watchdog_stays_quiet_while_turns_are_given()
#[tokio::test] async fn a_world_that_panics_ends_as_world_panicked()             // a world thread that panics on its first message
#[tokio::test] async fn a_world_that_stops_turning_ends_as_stalled_with_its_last_message()
#[tokio::test] async fn what_was_asked_of_the_database_is_finished_before_ending()
#[test] fn every_ending_but_asked_is_a_failure_exit_code()
// with the real program, the database and players inside
fn sigterm_with_players_inside_leaves_no_session_and_the_world_closed()
fn after_a_kill_9_the_world_comes_back_and_everyone_can_enter()                  // nobody is stopped by the old session
fn a_panic_in_one_connection_closes_only_that_one()
fn a_panic_during_a_request_counts_one_close_and_leaves_other_connections_alive()
fn startup_warns_when_the_turn_interval_reaches_the_watchdog_limit()
fn a_blocked_writer_leaves_time_for_cleanup_with_a_shorter_crash_deadline()
fn shutdown_preserves_the_session_until_a_pending_deletion_can_lock_it()
```

- [x] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa. **Paso 5:** commit `mu-world: panics, stalls and restarts`.

### Tarea 21: la pantalla

La orden `panel` de `mu-world` pausa el editor y abre Ratatui a pantalla completa. Los últimos mensajes del registro aparecen abajo. SIGTERM apaga el mundo incluso con el panel abierto.

**Decisión del usuario (2026-12-17).** En el panel, Ctrl+C devuelve la consola igual que Esc o `q`. Otro Ctrl+C en la línea de órdenes apaga el mundo.

**Archivos:** `crates/runtime/{Cargo.toml,src/screen/}`, `apps/mu-world/src/program.rs`, `README.md`.

- [x] **Paso 1.** Probar con el backend de memoria, una pseudoterminal y entrada por cañería. Comprobar las conexiones, los cierres por motivo, los jugadores, el estado de la base, los registros y la salida del panel.
- [x] **Pasos 2 a 4.** Observar la falla, implementar y comprobar la recuperación de la consola, incluidos los colores y las órdenes existentes. El mundo entrega las filas. La característica `screen` de `runtime` aporta Ratatui y Crossterm solo a la compilación de `mu-world`. Al compilar `mu-login` por separado se conserva el editor sin esas dependencias opcionales del panel.
- [x] **Paso 5.** Documentar los controles y el funcionamiento sin terminal.

---

## D. Cierre

### Tarea 22: prueba de carga con cifrado

**Archivos:** `apps/mu-world/tests/load.rs` (marcada `#[ignore]`: se corre a mano), `docs/specs/evidencia/etapa-2.md`

- [x] **Paso 1:** un cliente de carga, con el apoyo de las pruebas: ingresa, entra y camina un paso cada 400 ms, como la [prueba de diciembre](../evidencia/prueba-de-carga/LEEME.md).
- [x] **Paso 2:** correr con 800 y con 3000 jugadores en Lorencia, con cifrado y con la capa; 20 que no leen; 20 que mandan basura. Y 500 ingresos a la vez.
- [x] **Paso 3:** anotar, con fecha y máquina: el 99 % del tiempo de respuesta, cuánto ocupa el hilo del mundo, la memoria, y cuánto tardan los ingresos. Compararlo con diciembre.
- [x] **Paso 4:** se conservaron los tres topes del ejemplo. Reducir los mensajes por vuelta no mejoró el resultado. Las [pruebas posteriores](../evidencia/etapa-2.md#pruebas-posteriores) aislaron desbordes en la cola TCP y cierres por caminatas pendientes. La variante de #86 agrega `listen_backlog` y la de #87 distingue esos cierres como `inbox full`.

Los [resultados y límites de la medición](../evidencia/etapa-2.md) incluyen también las desconexiones. No tiene meta: cuántos jugadores tiene que aguantar un mundo lo dice el usuario.

### Tarea 23: con el cliente original

El ensayo con dos originales agregó la [corrección del giro en reposo](../2026-12-19-giro-en-reposo.md).
El mensaje `18/7A` completa la orientación básica de esta etapa; las demás
acciones conservan el alcance posterior del plan.

**Guía preparada.** El operador hará la [prueba en Windows](../evidencia/etapa-2-windows.md) y registrará los resultados. Solo el operador cambia y restaura `ConnectIp` en sus copias del cliente. Las [mediciones automáticas](../evidencia/etapa-2.md) corresponden a la tarea 22.

- [ ] **Paso 1: sin ofuscación,** con MuRet compilado con `-DMU_XOR_REMAP=OFF`: ingresa, crea un personaje y camina.
- [ ] **Paso 2: dos clientes originales.** Cada uno ingresa con su cuenta, crea un personaje, entra en Lorencia, y cada uno ve caminar al otro.
- [ ] **Paso 3:** los avisos: contraseña equivocada, cuenta bloqueada, mundo lleno, la base frenada, el sexto personaje, un nombre tomado y borrar con el código equivocado. Anotar qué texto muestra el cliente en cada uno.
- [ ] **Paso 3b: el texto.** Con el teclado, pedir crear un personaje «José» y otro «Ñandú», e ingresar con una contraseña que lleve «ñ». Anotar los bytes del nombre que llegan y qué contesta el cliente; la contraseña no se anota. Con ese dato se decide qué letras aceptan contraseñas y nombres ([`codificacion-del-texto.md`](../codificacion-del-texto.md)).
- [ ] **Paso 4:** cortar la red de un cliente y volver a entrar antes de 60 s: aparece donde estaba, y el otro no lo vio irse. Ingresar con la misma cuenta desde el otro cliente: gana el de adentro.
- [ ] **Paso 5:** `shutdown 30`: los dos ven la cuenta regresiva y la lista muestra el mundo cerrado. `kill -9`: el mundo vuelve y los dos entran.
- [ ] **Paso 6:** devolver `ConnectIp` y comprobarlo. Commit `stage 2 verified`.

## Cuándo está terminada
Dos clientes originales entran con su cuenta, crean un personaje y se ven caminar en Lorencia. Las conversaciones grabadas del original dan los mismos bytes salvo lo anotado en `docs/differences.md`. Pasan las tres pruebas que [`caidas-y-respaldos.md`](../caidas-y-respaldos.md) pone en la etapa 2. El proyecto compila y pasa sus pruebas con y sin `obfuscation`, y el índice de `docs/protocols/` muestra cada paquete de la etapa como descrito.

El cierre de etapa se hace con GPT-6.2 Sol en `xhigh`. Comprueba el código, la alineación con el plan aprobado, el uso de las skills pertinentes, el cumplimiento de `AGENTS.md` y el uso de Context7.

## Lo que queda para la etapa 3
Ítems, inventario, tiendas, baúl y comercio. El guardado: la posición, el progreso cada minuto, la fila de guardados por personaje y qué pasa con la base caída a mitad del juego. El equipo con que nace cada clase, el historial de ítems y los ítems del piso.
