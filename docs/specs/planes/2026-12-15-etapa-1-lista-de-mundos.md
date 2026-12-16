# Etapa 1: la lista de mundos. Plan de implementación

> **Para quien lo ejecute con agentes:** SUB-SKILL OBLIGATORIA: usar superpowers:subagent-driven-development o superpowers:executing-plans, tarea por tarea. Los pasos llevan casillas (`- [ ]`).

**Objetivo:** que `mu-login`, en Rust, haga lo que hacía el ConnectServer: el cliente 1.02i original recibe la lista de mundos, elige uno y entra. Como `mu-world` todavía no existe, entra al GameServer viejo, que acá solo sirve para probar.

**Arquitectura:** una tarea asíncrona por conexión corta el flujo en paquetes y los pasa por la capa del cliente (FoxAnti o ninguna). El estado tiene un único dueño, el directorio de mundos: código común, sin red ni reloj, que recibe la hora como dato. Publica la lista ya armada, y las conexiones la
leen sin esperar a nadie. Otra tarea escucha por UDP los avisos del GameServer y del JoinServer viejos.

**Tecnología:** Rust 1.97.1, edición 2024; tokio 1.54, tokio-util 0.7, bytes 1.12, serde 1, toml 1.2, tracing 0.1, tracing-subscriber 0.3, thiserror 2, anyhow 1, proptest 1.12 (solo pruebas).

**Diseño:** `docs/specs/2026-12-15-servidor-rust-design.md`
**Contrato con el original:** `docs/specs/evidencia/connectserver.md` (en adelante, «la evidencia»), la reconstrucción de la rama `connectserver/reconstruction` (`docs/spec/M4`, `M5`) y sus conversaciones grabadas (`vm_evidence/wire_golden`)
**Por qué se hace distinto por dentro:** `docs/specs/conexiones.md`

## Reglas para todas las tareas

- Todo va en este repositorio, que es privado. Una rama por tarea; se sube cuando el usuario lo pide.
- **En español, solo specs y planes.** Código, comentarios, configuración, `README.md`, `AGENTS.md`, `docs/differences.md` y mensajes de commit, en inglés. Los nombres de los mundos salen de la configuración.
- `unsafe` prohibido. `unwrap` y `expect`, solo en pruebas. Cada tarea cierra con `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` y `cargo test` sin avisos.
- `protocol` y `foxanti` no conocen red, archivos ni reloj.
- **El protocolo base es el de Webzen.** Todo lo de FoxAnti vive en la crate `foxanti`. Sin ella, el resto compila y pasa sus pruebas.
- Todo límite y todo tiempo sale de la configuración y tiene un valor por defecto.
- No se escriben en el registro direcciones completas de jugadores ni contenido de paquetes.
- Código propio: OpenMU (MIT) se puede citar; de TrinityCore y AzerothCore (GPL), solo ideas.
- Diferencias a propósito con el original, en `docs/differences.md`, cada una con la prueba que la muestra.

## En qué fijarse al revisar

1. **Un paquete llega partido, o varios juntos.** Se atiende igual. (Tareas 2 y 7)
2. **Un cliente manda basura, un largo imposible, o miles de pedidos por segundo.** Se lo desconecta a él y a nadie más. (Tareas 2 y 7)
3. **El archivo de configuración queda mal a mitad de una edición y se pide `reload`.** Sigue la lista anterior y la consola dice qué línea. (Tarea 6)
4. **Llega por UDP un aviso falso o mal formado.** Se ignora, y el siguiente se atiende igual. En el original, uno solo deja la lista vacía hasta reiniciar. (Tarea 8)
5. **El JoinServer viejo deja de avisar.** La entrada no puede quedar en «ocupado» para siempre, como en el original. (Tarea 5)

## Archivos

```
mu-server/
  Cargo.toml  rust-toolchain.toml  deny.toml  README.md
  config/mu-login.example.toml
  docs/differences.md
  crates/protocol/src/{lib,packet,split,layer,login,status}.rs
  crates/foxanti/src/{lib,login}.rs
  crates/runtime/src/{lib,limits,serve,console}.rs
  apps/mu-login/src/{main,config,directory,directory_task,session,status_listener}.rs
  apps/mu-login/tests/{conversation,limits}.rs
  tests/architecture/               test crate: who may use whom
  tests/fixtures/connectserver/*.hex
```

`directory.rs` es la lógica pura; `directory_task.rs`, la tarea que la posee. Se separan para poder probar los tiempos sin esperar.

---

### Tarea 1: proyecto y controles

**Archivos:** crear `Cargo.toml`, `rust-toolchain.toml`, `deny.toml`, `README.md`, `docs/differences.md`, `tests/architecture/`, y las crates vacías.

**Deja listo:** el espacio de trabajo con `[workspace.lints]` (`unsafe_code = "forbid"`, `clippy::unwrap_used` y `clippy::expect_used` en `deny`).

- [x] **Paso 1: prueba que falla**, en `tests/architecture/tests/dependencies.rs`. Lee `cargo metadata --no-deps --format-version 1` y compara las dependencias entre crates propias:

```rust
const ALLOWED: &[(&str, &[&str])] = &[
    ("architecture", &[]),
    ("protocol", &[]),
    ("foxanti", &["protocol"]),
    ("runtime", &["protocol"]),
    ("mu-login", &["protocol", "runtime", "foxanti"]),
];
#[test] fn crates_only_use_what_they_may() // every internal dependency is listed in ALLOWED; a crate missing from the table also fails
```

- [x] **Paso 2:** `cargo test -p architecture`. Falla: no existen las crates.
- [x] **Paso 3:** crear las crates vacías y `mu-login` con la característica `foxanti`, prendida por defecto (`foxanti = ["dep:foxanti"]`).
- [x] **Paso 4:** pasan `cargo test`, `cargo build -p mu-login --no-default-features` y `cargo deny check licenses` (permite MIT, Apache-2.0, BSD, ISC, Unicode-3.0; rechaza GPL).
- [x] **Paso 5:** commit `project: crates, checks and dependency rule`.

Hecha el 2026-12-16, al crear el repositorio. La prueba también comprueba que exista cada crate de la tabla, y se vio que falla si `foxanti` usa `runtime`.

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
pub struct Webzen;                              // changes nothing
```

- [ ] **Paso 1: pruebas que fallan**

```rust
#[test] fn reads_two_packets_glued_together()   // C104F402 C106F4030000 -> two packets, empty buffer
#[test] fn waits_for_the_rest()                 // C104 -> None and consumes nothing; then F402 -> the packet
#[test] fn rejects_an_unknown_header()          // 47 45 54 ("GET") -> UnknownKind(0x47)
#[test] fn rejects_a_length_shorter_than_its_header() // C1 00 F4, C1 02 F4 and C2 00 03 F4 -> TooShort
#[test] fn rejects_more_than_the_maximum()      // C2 FF FF F4 with max 64 -> TooLong, without waiting for the bytes
proptest! { fn any_cut_gives_the_same_packets(cuts in vec(1usize..10, 1..10)) } // the two requests of case 1, cut anywhere
proptest! { fn never_panics(bytes in vec(any::<u8>(), 0..512)) }
```

- [ ] **Paso 2:** `cargo test -p protocol`. Falla.
- [ ] **Paso 3:** implementar. `split` mira el largo declarado antes de esperar el resto.
- [ ] **Paso 4:** pasa.
- [ ] **Paso 5:** anotar en `docs/differences.md`: ante una cabecera o un largo inválido, el original sigue con la conexión; acá se cierra. Commit `protocol: split the stream into packets`.

### Tarea 3: mensajes de la entrada (`protocol::login`)

**Archivos:** `crates/protocol/src/login.rs`, `tests/fixtures/connectserver/*.hex`

**Usa:** `protocol::Packet`. **Deja listo:**

```rust
pub enum Request { LauncherVersion { major: u8, minor: u8, patch: u8 }, WorldList, SelectWorld { code: u16 } }
pub struct WorldEntry { pub code: u16, pub load: u8 }
pub enum Reply { Hello, LauncherAccepted, WorldList(Vec<WorldEntry>), WorldAddress { host: String, port: u16 }, WorldBusy }
pub fn read_request(packet: &Packet) -> Result<Option<Request>, ReadError>; // None: a code we do not handle
pub fn write_reply(reply: &Reply) -> Result<Packet, WriteError>;
```

- [ ] **Paso 1:** copiar a `tests/fixtures/connectserver/` los bytes de `wire_golden` y de la evidencia, un archivo por mensaje, con un comentario que diga de dónde salen. La dirección real se reemplaza por `192.0.2.10`. **No se copian** los paquetes de parche (`C1 A8`) ni el volcado (`11`):
  llevan el usuario y la contraseña del FTP.
- [ ] **Paso 2: pruebas que fallan**

| Entrada | Resultado |
|---|---|
| `C1 04 F4 02` | `WorldList` |
| `C1 06 F4 03 00 00`; con `63 00` | `SelectWorld { code: 0 }`; `{ code: 99 }` |
| `C1 06 05 00 61 02` | `LauncherVersion { 0, 97, 2 }` |
| `C1 04 99 00`, `C1 04 F4 09`, `C1 06 A9 20 9C 2F`, `C1 03 10`, `C1 03 11` | `None`: la administración no va por acá |
| `C1 05 F4 03 00` (le falta un byte) | `Err` |
| `Hello`; `LauncherAccepted` | `C1 04 00 01`; `C1 04 02 00` |
| `WorldList([{0, 0}])` | `C2 00 0B F4 06 00 01 00 00 00 00` |
| `WorldAddress { "192.0.2.10", 55901 }` | 22 bytes: `C1 16 F4 03`, la dirección con ceros hasta 16, `5D DA` |
| `WorldAddress` con 16 letras | `Err`: entran 15 y un cero |
| `WorldBusy` | `C1 06 F4 05 CC CC` |

- [ ] **Paso 3:** `cargo test -p protocol`. Falla. **Paso 4:** implementar; leer y escribir por posición, sin structs. **Paso 5:** pasa; commit `protocol: login messages`.

### Tarea 4: la capa de FoxAnti (`foxanti`)

**Archivos:** `crates/foxanti/src/login.rs`

**Usa:** `protocol::{ClientLayer, Packet}`. **Deja listo:** `pub struct LoginLayer;` que implementa `ClientLayer`, y `pub const HIGHEST_WORLD_CODE: u16 = 20;`

- [ ] **Paso 1: pruebas que fallan**

```rust
#[test] fn rewrites_the_list_as_the_lab_sends_it()   // C2000BF406 0001 00000000 -> C2000AF402 01 000000CC
#[test] fn keeps_code_and_load_of_every_world()      // two worlds (0, load 3) and (1, load 40)
#[test] fn leaves_everything_else_alone()            // hello, address and busy go out unchanged
#[test] fn changes_nothing_on_the_way_in()
#[test] fn rejects_a_list_whose_count_does_not_match_its_length()
```

- [ ] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa, y `cargo build -p mu-login --no-default-features` también. **Paso 5:** commit `foxanti: the list in the shape the DLL expects`.

### Tarea 5: el directorio de mundos

**Archivos:** `apps/mu-login/src/{directory,directory_task}.rs`

**Deja listo:**

```rust
pub struct World { pub code: u16, pub name: String, pub host: String, pub port: u16, pub visible: bool }
pub enum Selection { Address { host: String, port: u16 }, Busy, Unavailable }
pub struct Rules { pub world_timeout: Duration, pub join_queue_limit: u32, pub selections_limit: u32, pub join_silence: Duration }
// defaults: 10 s, 150, 200 and 5 s

impl Directory {
    pub fn new(worlds: Vec<World>, rules: Rules) -> Self;
    pub fn replace(&mut self, worlds: Vec<World>, rules: Rules);               // keeps the status of the remaining ones
    pub fn world_status(&mut self, now: Instant, code: u16, load: u8, players: u16) -> bool; // false: unknown code
    pub fn join_queue(&mut self, now: Instant, pending: u32);
    pub fn list(&self, now: Instant) -> Listing;
    pub fn select(&mut self, now: Instant, code: u16) -> Selection;
    pub fn overview(&self, now: Instant) -> Vec<WorldOverview>;                // for the console
}
pub enum Listing { NotConfigured, AllDown, Worlds(Vec<WorldEntry>) }
#[derive(Clone)] pub struct DirectoryHandle;
impl DirectoryHandle {
    pub fn listing(&self) -> Arc<Published>;                                   // the latest published; waits for nobody
    pub async fn select(&self, code: u16) -> Selection;                        // request to the owning task; channel bounded to 1024
}
pub enum Published { NotConfigured, AllDown, List(Packet) }                    // the list, already serialized
```

- [ ] **Paso 1: pruebas que fallan.** La hora se pasa a mano (`let t = Instant::now(); … t + Duration::from_secs(10)`).

```rust
#[test] fn a_world_appears_with_its_first_status()
#[test] fn a_world_leaves_the_list_after_ten_seconds()      // at 10.000 s it is there; at 10.001 s it is not
#[test] fn choosing_a_silent_or_unknown_world_is_unavailable()
#[test] fn a_hidden_world_is_not_listed_but_can_be_chosen()
#[test] fn a_code_over_999_is_unavailable()                 // the original sends it to world 0
#[test] fn the_listing_tells_why_it_is_empty()              // no worlds: NotConfigured; one down or hidden: AllDown
#[test] fn worlds_are_listed_by_code()
#[test] fn busy_when_the_join_queue_passes_the_limit()      // 150 no; 151 yes
#[test] fn busy_after_too_many_selections_in_one_window()   // the 201st gets in and the 202nd gets Busy
#[test] fn the_window_restarts_without_the_join_server()    // without any join_queue, 1 s later it gives Address again
#[test] fn a_silent_join_server_stops_counting_as_busy()    // join_queue(t, 999); at 5.001 s, Address
#[test] fn replacing_worlds_keeps_the_status_of_the_remaining_ones()
```

- [ ] **Paso 2:** `cargo test -p mu-login directory`. Falla.
- [ ] **Paso 3:** implementar. La cuenta de elecciones vuelve a 0 con cada aviso del JoinServer, o cada segundo si está callado.
- [ ] **Paso 4:** pasa. Anotar en `docs/differences.md` el defecto corregido: el original queda en «ocupado» para siempre si el JoinServer calla.
- [ ] **Paso 5:** `directory_task.rs`: una tarea dueña del `Directory`. Publica la lista serializada en un `tokio::sync::watch` con cada aviso, con cada recarga y una vez por segundo, para que un mundo callado salga a tiempo. Solo publica si cambió.
  Pruebas `#[tokio::test(start_paused = true)]`: 100 elecciones a la vez reciben respuesta; un mundo que deja de avisar sale de lo publicado sin que nadie lo pida. Commit `mu-login: world directory`.

### Tarea 6: configuración y recarga

**Archivos:** `apps/mu-login/src/config.rs`, `config/mu-login.example.toml`

```toml
[client]
listen = "0.0.0.0:44405"
layer = "foxanti"                # "foxanti" or "webzen"
launcher_version = "0.97.02"

[status]
listen = "0.0.0.0:55557"
allow = ["192.0.2.10"]           # who may report the status of a world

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
visible = true
```

**Deja listo:** `pub fn load(path: &Path) -> Result<Config, ConfigError>`. `ConfigError` muestra archivo, línea y motivo. Los campos desconocidos son un error (`deny_unknown_fields`).

- [ ] **Paso 1: pruebas que fallan:** lee el ejemplo; completa los valores por defecto de `[limits]`; rechaza código repetido, `host` de más de 15 bytes, código mayor que 999, código mayor que 20 con `layer = "foxanti"`, `layer = "foxanti"` en una compilación sin esa característica, versión que no son tres números, y un campo mal escrito (el mensaje dice la línea).
- [ ] **Paso 2:** falla. **Paso 3:** implementar.
- [ ] **Paso 4: recarga.** `pub async fn reload(path, current: &Config, directory: &DirectoryHandle) -> Result<ReloadReport, ConfigError>`: cambia mundos y reglas. Los puertos y la capa piden reinicio, y el informe lo dice.
  Pruebas: un archivo roto deja la lista anterior; uno bueno la cambia sin perder la carga de los que siguen.
- [ ] **Paso 5:** pasa; commit `mu-login: validated configuration and reload`.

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
pub enum CloseReason { PeerLeft, BadPacket, TooManyRequests, NeverAsked, Idle, WriteTimeout, TooManyConnections, NoWorlds, LauncherVersion, Shutdown }
pub struct Stats;                                // how many connections there are and how many closed for each reason
pub async fn serve<S: Session>(listener: TcpListener, layer: Arc<dyn ClientLayer>, limits: Limits,
                               open: impl Fn(SocketAddr) -> S + Send + Sync + 'static, shutdown: CancellationToken);
```

- [ ] **Paso 1: la conversación con el original, que falla.** `conversation.rs` levanta `mu-login` en un puerto libre de `127.0.0.1` y repite las filas 1 a 14 de la evidencia y las conversaciones de `wire_golden` con la capa `foxanti`. Compara los bytes exactos, menos los paquetes de parche y el volcado (ver paso 4). Los tiempos usan el reloj pausado de tokio: a los 179 s callado sigue, a los 181 no.
  Con un mundo configurado y apagado, pedir la lista cierra la conexión con motivo `NoWorlds`, como el original.
  Después repite las filas 1 a 8 con la capa `webzen`: la lista esperada es `C2 00 0B F4 06 00 01 00 00 00 00`.
- [ ] **Paso 2: los límites, que fallan** (`limits.rs`):

```rust
#[tokio::test] async fn garbage_closes_only_that_connection()         // the other one keeps receiving the list
#[tokio::test] async fn one_address_cannot_take_every_place()         // with a limit of 2, the third is closed without a hello
#[tokio::test] async fn a_closed_connection_frees_its_place()
#[tokio::test] async fn a_flood_of_requests_is_cut()                  // 21 requests in one second with a limit of 20, even if unknown
#[tokio::test] async fn a_request_split_in_two_is_answered_once()
#[tokio::test] async fn two_requests_in_one_write_are_answered_in_order()
#[tokio::test] async fn busy_does_not_renew_the_idle_limit()
#[tokio::test] async fn the_server_keeps_accepting_after_closing_many() // 1000 closes in a row caused by garbage; the original dies with 2
#[tokio::test] async fn a_connection_that_never_asks_is_closed()      // after 30 s
#[tokio::test] async fn a_client_that_does_not_read_does_not_hold_the_rest()
#[tokio::test] async fn shutdown_closes_everyone_and_returns()        // in under 5 s
```

- [ ] **Paso 3:** implementar `serve`. El orden al aceptar: topes, `TCP_NODELAY`, saludo, lectura. Una tarea por conexión en un `TaskTracker`; `CancellationToken` para cerrar; el lugar ocupado se libera con un guardián (`Drop`), pase lo que pase. Un error al aceptar se registra y se espera 100 ms, sin cortar el
  servicio. Al cerrar se termina de mandar lo pendiente. Si la sesión responde `Close`, no se procesa nada más de esa conexión.
- [ ] **Paso 4:** implementar `LoginSession` como una tabla: pedido, respuesta y si renueva el plazo. «Ocupado» y un mundo apagado no lo renuevan. Anotar en `docs/differences.md`: si la versión del lanzador no coincide se cierra, porque el original entrega el usuario y la contraseña del FTP; y las órdenes
  `10` y `11`, que el original atiende sin clave, acá se ignoran.
- [ ] **Paso 5:** pasan las dos; commit `mu-login: serve clients`.

### Tarea 8: avisos por UDP

**Archivos:** `crates/protocol/src/status.rs`, `apps/mu-login/src/status_listener.rs`

**Deja listo:** `pub enum Status { World { code: u16, load: u8, players: u16 }, JoinQueue { pending: u32 } }` y `pub fn read_status(packet: &Packet) -> Result<Option<Status>, ReadError>`.

- [ ] **Paso 1: pruebas que fallan**
  - `C1 10 01 00 | 00 00 | 0C 00 | 60 00 | 60 00 | 00 00 | 20 03` (16 bytes) → `World { code: 0, load: 12, players: 96 }`.
  - `C1 08 02 00 | 97 00 00 00` → `JoinQueue { pending: 151 }`.
  - Con relleno distinto de cero (`CC`) da lo mismo. Con un byte menos, error.
  - Por red: un aviso desde una dirección permitida hace aparecer el mundo; desde otra, no, y se registra una vez por minuto como mucho; un código desconocido se registra.
  - **Cada datagrama se lee entero y solo.** Después de `C2 09 00 01`, de uno de 2304 bytes y de uno vacío, el siguiente aviso válido se atiende. El original queda trabado con el primero.
- [ ] **Paso 2:** falla. **Paso 3:** implementar. **Paso 4:** pasa; commit `mu-login: world status over UDP`.

### Tarea 9: el programa

**Archivos:** `apps/mu-login/src/main.rs`, `crates/runtime/src/console.rs`, `README.md`

**Deja listo:** `mu-login [--config RUTA]`. Órdenes: `worlds` (mundos, carga, jugadores y hace cuánto avisaron), `status` (conexiones, y cierres contados por motivo), `reload`, `help`, `quit`.

- [ ] **Paso 1: pruebas que fallan:** `parse_command` con cada orden, con espacios de más y con una desconocida. Una prueba que arranca el programa de verdad, pide la lista por TCP, cambia el archivo, manda `reload`, la pide otra vez y termina con `quit` y código 0.
- [ ] **Paso 2:** falla. **Paso 3:** implementar. `main` solo arma las piezas. `quit`, Ctrl+C y la señal de terminar hacen el mismo apagado. Sin entrada estándar (como servicio) sigue andando. Al arrancar avisa si el sistema permite menos archivos abiertos que `connections`.
- [ ] **Paso 4:** pasa. `README.md`: cómo compilar, configurar, arrancar y probar.
- [ ] **Paso 5:** commit `mu-login: program, console and shutdown`.

### Tarea 10: comparar con el original y con el cliente

**Archivos:** `tests/compare_with_original/` (ejemplo que se corre a mano), `docs/verificacion-etapa-1.md`

- [ ] **Paso 1:** programa que manda las filas 1 a 13 a dos direcciones (el original y `mu-login`) y muestra las diferencias. Espera cero, salvo las de `docs/differences.md`. **Nunca provoca un cierre del original:** cada uno le mata un hilo, y con dos deja de contestar. Antes de empezar comprueba que haya un mundo prendido; si no, no le pide la lista.
- [ ] **Paso 2:** carga, solo contra `mu-login`: 10.000 conexiones a la vez piden la lista y eligen; 50 no leen; 50 mandan basura. Anotar tiempos y memoria, con fecha y máquina.
- [ ] **Paso 3: modo `webzen`** con MuRet compilado con `-DMU_XOR_REMAP=OFF`: muestra el mundo. No entra al juego, porque el GameServer de hoy exige la capa.
- [ ] **Paso 4: con el cliente original.** Requiere permiso del usuario, porque toca su configuración. Guardar copia de los tres antes:
  - `commonloc.cfg`, en la máquina virtual: a quién avisa el GameServer.
  - `/ca` y `/cp`, los argumentos con que arranca el JoinServer: a quién avisa cuánta gente está entrando. Sin esto la lista anda, pero «ocupado» no se prueba.
  - `ConnectIp`, en la máquina del cliente.

  **ExDB tiene que estar prendido antes que el GameServer:** hasta que ExDB le manda la lista de gremios, el GameServer no avisa, y la lista vacía parecería un error de `mu-login`. Comprobar con `worlds` que el aviso llegó antes de abrir el cliente. El usuario ve la lista, elige y entra al juego.
- [ ] **Paso 5:** con el cliente mirando: apagar el GameServer y ver que el mundo desaparece a los 10 s; prenderlo y ver que vuelve; `reload` con otro nombre.
- [ ] **Paso 6:** devolver las tres configuraciones y comprobarlo. Commit `stage 1 verified`.

## Cuándo está terminada
El cliente original recibe la lista de `mu-login` y entra al juego de hoy, el comparador no muestra diferencias sin anotar, y el proyecto compila y pasa sus pruebas con y sin `foxanti`.

## Lo que queda para la etapa 2
Cuentas, PostgreSQL, cifrado y la cola de salida por jugador. El mundo nuevo se anotará en la base en vez de avisar por UDP.
