# Etapa 1: la lista de mundos. Plan de implementación

> **Para quien lo ejecute con agentes:** SUB-SKILL OBLIGATORIA: usar superpowers:subagent-driven-development o superpowers:executing-plans, tarea por tarea. Los pasos llevan casillas (`- [ ]`).

**Objetivo:** que `mu-login`, en Rust, haga lo que hacía el ConnectServer: el cliente 1.02i original recibe la lista de mundos, elige uno y se conecta a la dirección que `mu-login` le da.

**Cambió el 2026-12-16:** el GameServer viejo no se usa, así que se fueron los avisos por UDP y el «ocupado» que dependía del JoinServer. El estado de cada mundo sale de la configuración; en la etapa 2, de la base.

**Arquitectura:** una tarea asíncrona por conexión corta el flujo en paquetes y los pasa por la capa de ofuscación, si está prendida. El directorio de mundos es código común, sin red ni reloj, que se arma con la configuración y no cambia: recargar arma uno nuevo y lo publica entero. Las conexiones leen el último sin esperar a nadie.

**Tecnología:** Rust 1.97.1, edición 2024; tokio 1.54, tokio-util 0.7, bytes 1.12, serde 1, toml 1.2, tracing 0.1, tracing-subscriber 0.3, thiserror 2, anyhow 1, proptest 1.12 (solo pruebas).

**Diseño:** `docs/specs/2026-12-15-servidor-rust-design.md`
**Contrato con el original:** `docs/specs/evidencia/connectserver.md` (en adelante, «la evidencia») y `docs/specs/evidencia/connectserver-wire.json` (en adelante, «las conversaciones»). **Con esos dos alcanza:** lo demás está en otro repositorio y no hace falta.
**Por qué se hace distinto por dentro:** `docs/specs/conexiones.md`

## Reglas para todas las tareas

- Todo va en este repositorio, que es privado. Una rama por tarea; se sube cuando el usuario lo pide.
- **En español, solo specs y planes.** Código, comentarios, configuración, `README.md`, `AGENTS.md`, `docs/differences.md` y mensajes de commit, en inglés. Los nombres de los mundos salen de la configuración.
- `unsafe` prohibido. `unwrap` y `expect`, solo en pruebas. Cada tarea cierra con `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` y `cargo test` sin avisos.
- `protocol` y `obfuscation` no conocen red, archivos ni reloj.
- **El protocolo base es el de Webzen.** Lo que le agrega el cliente de hoy vive en la crate `obfuscation`. Sin ella, el resto compila y pasa sus pruebas.
- Todo límite y todo tiempo sale de la configuración y tiene un valor por defecto.
- No se escriben en el registro direcciones completas de jugadores ni contenido de paquetes.
- Código propio: OpenMU (MIT) se puede citar; de TrinityCore y AzerothCore (GPL), solo ideas.
- Diferencias a propósito con el original, en `docs/differences.md`, cada una con la prueba que la muestra.

## En qué fijarse al revisar

1. **Un paquete llega partido, o varios juntos.** Se atiende igual. (Tareas 2 y 7)
2. **Un cliente manda basura, un largo imposible, o miles de pedidos por segundo.** Se lo desconecta a él y a nadie más. (Tareas 2 y 7)
3. **El archivo de configuración queda mal a mitad de una edición y se pide `reload`.** Sigue la lista anterior y la consola dice qué línea. (Tarea 6)
4. **Un mundo está lleno o cerrado.** El cliente lo ve en la lista y no puede elegirlo; si igual manda su código, no recibe la dirección. (Tareas 5 y 7)
5. **No hay ningún mundo abierto.** El cliente ve la lista con los mundos cerrados. El original lo desconecta. (Tareas 5 y 7)

## Archivos

```
mu-server/
  Cargo.toml  rust-toolchain.toml  deny.toml  README.md
  config/mu-login.example.toml
  docs/differences.md
  crates/protocol/src/{lib,packet,split,layer,login}.rs
  crates/obfuscation/src/{lib,login}.rs
  crates/runtime/src/{lib,limits,serve,console}.rs
  apps/mu-login/src/{main,config,directory,session}.rs
  apps/mu-login/tests/{conversation,limits}.rs
  tests/architecture/               test crate: who may use whom
  tests/fixtures/connectserver/*.hex
```

---

### Tarea 1: proyecto y controles

**Archivos:** crear `Cargo.toml`, `rust-toolchain.toml`, `deny.toml`, `README.md`, `docs/differences.md`, `tests/architecture/`, y las crates vacías.

**Deja listo:** el espacio de trabajo con `[workspace.lints]` (`unsafe_code = "forbid"`, `clippy::unwrap_used` y `clippy::expect_used` en `deny`).

- [x] **Paso 1: prueba que falla**, en `tests/architecture/tests/dependencies.rs`. Lee `cargo metadata --no-deps --format-version 1` y compara las dependencias entre crates propias:

```rust
const ALLOWED: &[(&str, &[&str])] = &[
    ("architecture", &[]),
    ("protocol", &[]),
    ("obfuscation", &["protocol"]),
    ("runtime", &["protocol"]),
    ("mu-login", &["protocol", "runtime", "obfuscation"]),
];
#[test] fn crates_only_use_what_they_may() // every internal dependency is listed in ALLOWED; a crate missing from the table also fails
```

- [x] **Paso 2:** `cargo test -p architecture`. Falla: no existen las crates.
- [x] **Paso 3:** crear las crates vacías y `mu-login` con la característica `obfuscation`, prendida por defecto (`obfuscation = ["dep:obfuscation"]`).
- [x] **Paso 4:** pasan `cargo test`, `cargo build -p mu-login --no-default-features` y `cargo deny check licenses` (permite MIT, Apache-2.0, BSD, ISC, Unicode-3.0; rechaza GPL).
- [x] **Paso 5:** commit `project: crates, checks and dependency rule`.

Hecha el 2026-12-16, al crear el repositorio. La prueba también comprueba que exista cada crate de la tabla, y se vio que falla si `obfuscation` usa `runtime`.

Después de la etapa: clippy rechaza también los `as`, un `dbg!`, `todo!` o `unimplemented!` que quede en el código, y un `allow` sin motivo.

### Tarea 2: cortar el flujo en paquetes (`protocol`)

**Archivos:** `crates/protocol/src/{packet,split,layer}.rs`

**Deja listo:**

```rust
pub enum Kind { C1, C2, C3, C4 }
pub struct Packet(Bytes);                       // always a whole packet with the right length
impl Packet {
    pub fn kind(&self) -> Kind;
    pub fn code(&self) -> u8;                   // C1/C3: byte 2; C2/C4: byte 3
    pub fn body(&self) -> &[u8];                // what follows the code
    pub fn as_bytes(&self) -> &[u8];
    pub fn short(code: u8, body: &[u8]) -> Result<Packet, PacketError>;  // C1
    pub fn long(code: u8, body: &[u8]) -> Result<Packet, PacketError>;   // C2
}
pub enum PacketError { UnknownKind(u8), TooShort { length: usize }, TooLong { length: usize, max: usize } }
pub fn split(buffer: &mut BytesMut, max: usize) -> Result<Option<Packet>, PacketError>;

pub trait ClientLayer: Send + Sync {
    fn inbound(&self, packet: Packet) -> Result<Packet, LayerError>;
    fn outbound(&self, packet: Packet) -> Result<Packet, LayerError>;
}
pub struct Plain;                               // changes nothing
```

- [x] **Paso 1: pruebas que fallan**

```rust
#[test] fn reads_two_packets_glued_together()   // C104F402 C106F4030000 -> two packets, empty buffer
#[test] fn waits_for_the_rest()                 // C104 -> None and consumes nothing; then F402 -> the packet
#[test] fn rejects_an_unknown_header()          // 47 45 54 ("GET") -> UnknownKind(0x47)
#[test] fn rejects_a_length_shorter_than_its_header() // C1 00 F4, C1 02 F4 and C2 00 03 F4 -> TooShort
#[test] fn rejects_more_than_the_maximum()      // C2 FF FF F4 with max 64 -> TooLong, without waiting for the bytes
proptest! { fn any_cut_gives_the_same_packets(cuts in vec(1usize..10, 1..10)) } // the two requests of case 1, cut anywhere
proptest! { fn never_panics(bytes in vec(any::<u8>(), 0..512)) }
```

- [x] **Paso 2:** `cargo test -p protocol`. Falla.
- [x] **Paso 3:** implementar. `split` mira el largo declarado antes de esperar el resto.
- [x] **Paso 4:** pasa.
- [x] **Paso 5:** anotar en `docs/differences.md`: ante una cabecera o un largo inválido, el original sigue con la conexión; acá se cierra. Commit `protocol: split the stream into packets`.

Hecha el 2026-12-16. `split` acepta cualquier largo declarado mayor que la cabecera, también `C1 03`, que la tarea 3 usa como mensaje de administración.

### Tarea 3: mensajes de la entrada (`protocol::login`)

**Archivos:** `crates/protocol/src/login.rs`, `tests/fixtures/connectserver/*.hex`

**Usa:** `protocol::Packet`. **Deja listo:**

```rust
pub enum Request { LauncherVersion { major: u8, minor: u8, patch: u8 }, WorldList, SelectWorld { code: u16 } }
pub struct WorldEntry { pub code: u16, pub load: u8 }
pub enum Reply { Hello, LauncherAccepted, WorldList(Vec<WorldEntry>), WorldAddress { host: String, port: u16 } }
pub fn read_request(packet: &Packet) -> Result<Option<Request>, ReadError>; // None: a code we do not handle
pub fn write_reply(reply: &Reply) -> Result<Packet, WriteError>;
```

- [x] **Paso 1:** pasar a `tests/fixtures/connectserver/` los bytes de las conversaciones y de la evidencia, un archivo por mensaje, con una línea que diga de dónde salen. La dirección es siempre `192.0.2.10`. Ya se sacaron los paquetes de parche y el volcado, que llevaban una contraseña.
- **Lo que el original atiende y acá no:** `01`, `06` y `07` (otras formas de preguntar la versión), `F4 04` y `F5 00`. El cliente 1.02i no los manda. Dan `None` y se anotan en `docs/differences.md`.
- [x] **Paso 2: pruebas que fallan**

| Entrada | Resultado |
|---|---|
| `C1 04 F4 02` | `WorldList` |
| `C1 06 F4 03 00 00`; con `63 00` | `SelectWorld { code: 0 }`; `{ code: 99 }` |
| `C1 06 05 00 61 02` | `LauncherVersion { 0, 97, 2 }` |
| `C1 04 99 00`, `C1 04 F4 09`, `C1 06 A9 20 9C 2F`, `C1 03 10`, `C1 03 11` | `None`: la administración no va por acá |
| `C1 05 01 00 61`, `C1 06 06 00 00 00`, `C1 06 07 00 61 02`, `C1 04 F4 04`, `C1 04 F5 00` | `None`: el cliente 1.02i no los manda |
| `C1 05 F4 03 00` (le falta un byte) | `Err` |
| `Hello`; `LauncherAccepted` | `C1 04 00 01`; `C1 04 02 00` |
| `WorldList([{0, 0}])` | `C2 00 0B F4 06 00 01 00 00 00 00` |
| `WorldAddress { "192.0.2.10", 55901 }` | 22 bytes: `C1 16 F4 03`, la dirección con ceros hasta 16, `5D DA` |
| `WorldAddress` con 16 letras | `Err`: entran 15 y un cero |

- [x] **Paso 3:** `cargo test -p protocol`. Falla. **Paso 4:** implementar; leer y escribir por posición, sin structs. **Paso 5:** pasa; commit `protocol: login messages`.

Hecha el 2026-12-16. Una petición `C2` con un código conocido da `None`: los pedidos del cliente son siempre `C1`.

### Tarea 4: la capa de ofuscación (`obfuscation`)

**Archivos:** `crates/obfuscation/src/login.rs`

**Usa:** `protocol::{ClientLayer, Packet}`. **Deja listo:** `pub struct LoginLayer;` que implementa `ClientLayer`, y `pub const HIGHEST_WORLD_CODE: u16 = 20;`

- [x] **Paso 1: pruebas que fallan**

```rust
#[test] fn rewrites_the_list_as_the_lab_sends_it()   // C2000BF406 0001 00000000 -> C2000AF402 01 000000CC
#[test] fn keeps_code_and_load_of_every_world()      // two worlds (0, load 3) and (1, load 40)
#[test] fn leaves_everything_else_alone()            // hello, address and busy go out unchanged
#[test] fn changes_nothing_on_the_way_in()
#[test] fn rejects_a_list_whose_count_does_not_match_its_length()
```

- [x] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa, y `cargo build -p mu-login --no-default-features` también. **Paso 5:** commit `obfuscation: the list in the shape the DLL expects`.

Hecha el 2026-12-16. Además de lo pedido, la capa rechaza un mundo con código mayor que 20, que el cliente no podría elegir.
Corregida el mismo día, en el review de la etapa: la carga iba en el byte 7, donde va el byte alto del código, y FoxAnti la lee en el 8. Con ofuscación, un mundo lleno o cerrado llegaba al cliente como abierto y con código 0.

### Tarea 5: el directorio de mundos

**Archivos:** `apps/mu-login/src/directory.rs`

**Deja listo:**

```rust
pub enum WorldState { Open { load: u8 }, Full, Closed }
pub struct World { pub code: u16, pub name: String, pub host: String, pub port: u16, pub state: WorldState, pub visible: bool }
pub enum Selection { Address { host: String, port: u16 }, Unavailable }

impl Directory {
    pub fn new(worlds: Vec<World>) -> Self;
    pub fn entries(&self) -> Vec<WorldEntry>;
    pub fn select(&self, code: u16) -> Selection;
}
```

- [x] **Paso 1: pruebas que fallan.**

```rust
#[test] fn worlds_are_listed_by_code()
#[test] fn an_open_world_never_looks_full()                 // load 100 is sent as 99, so the client can still choose it
#[test] fn a_full_world_is_listed_as_full()                 // load 100
#[test] fn a_closed_world_is_listed_as_closed()             // load 128
#[test] fn a_full_or_closed_world_gives_no_address()
#[test] fn an_unknown_code_gives_no_address()               // the original sends codes over 999 to world 0
#[test] fn a_hidden_world_is_not_listed_but_can_be_chosen()
```

- [x] **Paso 2:** `cargo test -p mu-login directory`. Falla. **Paso 3:** implementar. **Paso 4:** pasa.
- [x] **Paso 5:** anotar en `docs/differences.md`: con todos los mundos apagados el original desconecta al cliente, y acá ve la lista con los mundos cerrados; y el original puede quedar en «ocupado» para siempre, que acá no existe. Commit `mu-login: world directory`.

Hecha el 2026-12-16. `directory` se declara solo en pruebas (`#[cfg(test)]`) hasta que la tarea 6 lo use; si no, clippy rechaza el código sin uso.

### Tarea 6: configuración y recarga

**Archivos:** `apps/mu-login/src/config.rs`, `config/mu-login.example.toml`

```toml
[client]
listen = "0.0.0.0:44405"
obfuscation = true               # the current client needs it
launcher_version = "0.97.02"

[limits]
connections = 10000              # same number of places as the original
connections_per_address = 30
request_bytes = 64               # the client's longest request is 6 bytes
requests_per_second = 20
first_request_seconds = 30
idle_seconds = 180               # 3 minutes, like the original
write_seconds = 10

[[world]]
code = 0
name = "Principal"
host = "192.0.2.10"
port = 55901
state = "open"                   # "open", "full" or "closed"
visible = true
```

**Deja listo:** `pub fn load(path: &Path) -> Result<Config, ConfigError>`. `ConfigError` muestra archivo, línea y motivo. Los campos desconocidos son un error (`deny_unknown_fields`).

- [x] **Paso 1: pruebas que fallan:** lee el ejemplo; completa los valores por defecto de `[limits]`; rechaza código repetido, `host` de más de 15 bytes, código mayor que 999, código mayor que 20 con `obfuscation = true`, `obfuscation = true` en una compilación sin esa característica, versión que no son tres números, y un campo mal escrito (el mensaje dice la línea).
- [x] **Paso 2:** falla. **Paso 3:** implementar.
- [x] **Paso 4: recarga.** `pub fn reload(path: &Path, current: &Config, directory: &watch::Sender<Arc<Directory>>) -> Result<ReloadReport, ConfigError>`: publica un directorio nuevo. Los puertos y la capa piden reinicio, y el informe lo dice.
  Pruebas: un archivo roto deja la lista anterior; uno bueno la cambia para las conexiones abiertas.
- [x] **Paso 5:** pasa; commit `mu-login: validated configuration and reload`.

Hecha el 2026-12-16. `config` también se declara solo en pruebas (`#[cfg(test)]`) hasta la tarea 8. Con `--no-default-features` el ejemplo (que trae `obfuscation = true`) se rechaza a propósito, y las pruebas lo corrigen antes de usarlo.
Corregida el mismo día, en el review de la etapa: `reload` validaba los códigos con la ofuscación del archivo nuevo, y la capa en uso cerraba cada pedido de lista. Ahora los valida también con la que está corriendo.
Después, con desloppify: la recarga pasó a `reload.rs` y devuelve el directorio nuevo, que publica el programa; `ConfigError` lleva el archivo una sola vez y el problema aparte (`ConfigProblem`).

### Tarea 7: conexiones (`runtime`) y sesión

**Archivos:** `crates/runtime/src/{limits,serve}.rs`, `apps/mu-login/src/session.rs`, `apps/mu-login/tests/{conversation,limits}.rs`

**Deja listo:**

```rust
pub struct Limits { pub connections: usize, pub connections_per_address: usize, pub request_bytes: usize, pub requests_per_second: u32,
                    pub first_request: Duration, pub idle: Duration, pub write: Duration }
pub trait Session: Send + 'static {
    fn greeting(&mut self) -> Vec<Packet>;
    fn handle(&mut self, packet: Packet) -> impl Future<Output = Flow> + Send;
}
pub enum Flow { Reply(Vec<Packet>), ReplyWithoutRenewing(Vec<Packet>), Ignore, Close(CloseReason) }
pub enum CloseReason { PeerLeft, BadPacket, TooManyRequests, NeverAsked, Idle, WriteTimeout, TooManyConnections, LauncherVersion, Shutdown }
pub struct Stats;                                // how many connections there are and how many closed for each reason
pub async fn serve<S: Session>(listener: TcpListener, layer: Arc<dyn ClientLayer>, limits: Limits,
                               open: impl Fn(SocketAddr) -> S + Send + Sync + 'static, shutdown: CancellationToken);
```

- [x] **Paso 1: la conversación con el original, que falla.** `conversation.rs` levanta `mu-login` en un puerto libre de `127.0.0.1` y repite las filas 1 a 14 de la evidencia y las conversaciones con ofuscación. Compara los bytes exactos, menos la fila 10 (ver paso 4) y los pedidos que acá no se atienden (tarea 3). Los tiempos usan el reloj pausado de tokio: a los 179 s callado sigue, a los 181 no.
  Después repite las filas 1 a 8 sin ofuscación: la lista esperada es `C2 00 0B F4 06 00 01 00 00 00 00`.
- [x] **Paso 2: los límites, que fallan** (`limits.rs`):

```rust
#[tokio::test] async fn garbage_closes_only_that_connection()         // the other one keeps receiving the list
#[tokio::test] async fn one_address_cannot_take_every_place()         // with a limit of 2, the third is closed without a hello
#[tokio::test] async fn a_closed_connection_frees_its_place()
#[tokio::test] async fn a_flood_of_requests_is_cut()                  // 21 requests in one second with a limit of 20, even if unknown
#[tokio::test] async fn a_request_split_in_two_is_answered_once()
#[tokio::test] async fn two_requests_in_one_write_are_answered_in_order()
#[tokio::test] async fn an_unavailable_world_does_not_renew_the_idle_limit()
#[tokio::test] async fn the_server_keeps_accepting_after_closing_many() // 1000 closes in a row caused by garbage; the original dies with 2
#[tokio::test] async fn a_connection_that_never_asks_is_closed()      // after 30 s
#[tokio::test] async fn a_client_that_does_not_read_does_not_hold_the_rest()
#[tokio::test] async fn shutdown_closes_everyone_and_returns()        // in under 5 s
```

- [x] **Paso 3:** implementar `serve`. El orden al aceptar: topes, `TCP_NODELAY`, saludo, lectura. Una tarea por conexión en un `TaskTracker`; `CancellationToken` para cerrar; el lugar ocupado se libera con un guardián (`Drop`), pase lo que pase. Un error al aceptar se registra y se espera 100 ms, sin cortar el
  servicio. Al cerrar se termina de mandar lo pendiente. Si la sesión responde `Close`, no se procesa nada más de esa conexión.
- [x] **Paso 4:** implementar `LoginSession` como una tabla: pedido, respuesta y si renueva el plazo. Un mundo que no se puede elegir no lo renueva. Anotar en `docs/differences.md`: si la versión del lanzador no coincide se cierra, porque el original entrega el usuario y la contraseña del FTP; y las órdenes
  `10` y `11`, que el original atiende sin clave, acá se ignoran.
- [x] **Paso 5:** pasan las dos; commit `mu-login: serve clients`.

Hecha el 2026-12-16, con estas diferencias respecto de lo escrito arriba:
- `serve` recibe `Service { layer, limits, stats }` en vez de tres argumentos sueltos, porque la consola de la tarea 8 necesita `Stats` y clippy limita a 5 parámetros.
- `Flow` no tiene `ReplyWithoutRenewing`: sin el «ocupado» del original, un mundo que no se puede elegir no contesta nada, y `Ignore` no renueva el plazo.
- `mu-login` tiene ahora `src/lib.rs` (`config`, `directory`, `session`) para que las pruebas de `tests/` lo usen sin arrancar el programa; con eso ya no hace falta `#[cfg(test)]` en `main.rs`.
- Las pruebas de TCP son un solo programa, `tests/behavior/{conversation,limits,support}.rs`, para compartir el apoyo sin código sin uso.
- La conversación grabada de la lista se compara entera. El byte 8, en el que difieren las dos grabaciones, es la carga del mundo; la prueba arranca con carga 1, como el mundo grabado.
- El plazo para apagar (5 s) es una constante de `runtime`, no sale de la configuración.
- Después de la etapa, con desloppify: el error que cierra una conexión queda en debug, y lo que el servidor no puede mandar se cuenta como `CannotSend` en vez de `BadPacket` ([registro.md](../registro.md)).
- Después de la etapa: cada motivo de cierre tiene su contador con nombre, en vez de un arreglo que se leía con `reason as usize`.

### Tarea 8: el programa

**Archivos:** `apps/mu-login/src/main.rs`, `crates/runtime/src/console.rs`, `README.md`

**Deja listo:** `mu-login [--config RUTA]`. Órdenes: `worlds` (mundos y su estado), `status` (conexiones, y cierres contados por motivo), `reload`, `help`, `quit`.

- [x] **Paso 1: pruebas que fallan:** `parse_command` con cada orden, con espacios de más y con una desconocida. Una prueba que arranca el programa de verdad, pide la lista por TCP, cambia el archivo, manda `reload`, la pide otra vez y termina con `quit` y código 0.
- [x] **Paso 2:** falla. **Paso 3:** implementar. `main` solo arma las piezas. `quit`, Ctrl+C y la señal de terminar hacen el mismo apagado. Sin entrada estándar (como servicio) sigue andando. Al arrancar avisa si el sistema permite menos archivos abiertos que `connections`.
- [x] **Paso 4:** pasa. `README.md`: cómo compilar, configurar, arrancar y probar.
- [x] **Paso 5:** commit `mu-login: program, console and shutdown`.

Hecha el 2026-12-16, con estas diferencias:
- La lógica está en `mu_login::program::run`, y `main` solo lee los argumentos y arma el runtime. Se apaga con `shutdown_background` porque una lectura de la consola puede quedar esperando una tecla.
- `runtime` suma `shutdown.rs` (Ctrl+C y SIGTERM) y `files.rs` (el límite de archivos abiertos, leído de `/proc/self/limits`, solo en Linux).
- `reload` también avisa que pide reinicio un cambio de `launcher_version` o de `[limits]`.
- Sin `tracing`: la consola y los avisos salen por la salida estándar y de errores. Se sumó después, el 2026-12-16, a pedido del usuario: [registro.md](../registro.md).
- La prueba del programa real es `tests/behavior/program.rs`.
- Después de la etapa, con desloppify: las órdenes, `parse_command` y la ayuda pasaron a `mu_login::command`, y `runtime` solo lee líneas (`read_console`). El cierre por otra versión del launcher se cuenta como `Refused`.

### Tarea 9: con el cliente original

**Archivos:** `docs/specs/evidencia/etapa-1.md`

- [ ] **Paso 1:** carga: 10.000 conexiones a la vez piden la lista y eligen; 50 no leen; 50 mandan basura. Anotar tiempos y memoria, con fecha y máquina.
- [ ] **Paso 2: sin ofuscación,** con MuRet compilado con `-DMU_XOR_REMAP=OFF`: muestra los mundos.
- [ ] **Paso 3: con el cliente original.** Requiere permiso del usuario: se cambia `ConnectIp` en la máquina del cliente, con una copia guardada antes. En la dirección del mundo escucha un programa mínimo que solo anota que llegó una conexión. El usuario ve la lista, con un mundo abierto, uno lleno y uno cerrado, y elige: el abierto conecta, los otros no.
- [ ] **Paso 4:** con el cliente mirando, `reload` con otro nombre y otro estado.
- [ ] **Paso 5:** devolver `ConnectIp` y comprobarlo. Commit `stage 1 verified`.

## Cuándo está terminada
El cliente original muestra la lista de `mu-login` y se conecta al mundo elegido, las conversaciones grabadas del original dan los mismos bytes salvo lo anotado en `docs/differences.md`, y el proyecto compila y pasa sus pruebas con y sin `obfuscation`.

## Lo que queda para la etapa 2
Cuentas, PostgreSQL, cifrado y la cola de salida por jugador. El mundo se anotará en la base, y de ahí saldrán su estado y su carga.
