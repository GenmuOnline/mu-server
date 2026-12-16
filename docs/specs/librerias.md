# Librerías: qué no hace falta escribir

2026-12-16. Datos de crates.io de ese día.

Pedido del usuario: buscar librerías populares que ayuden a armar el proyecto sin reinventar la rueda, en los paquetes y en el resto del plan. No tienen que ser de MU.

**Es una propuesta: ninguna está aprobada.** Sumar una dependencia se pregunta antes (`AGENTS.md`). Tampoco se probó ninguna dentro del proyecto.

## En corto

| Etapa | Las que más ayudan | Qué evitan escribir |
|---|---|---|
| 1 | `rlimit`, `tempfile` | Leer el límite de archivos abiertos sin `unsafe`, y los archivos temporales de las pruebas |
| 2 | `sqlx`, `argon2`, `uuid` | La conexión con PostgreSQL, las migraciones, las contraseñas y los identificadores |
| 2 | `num_enum`, `bitflags`, `regex`, `slotmap` | Las tablas de número a enum, las banderas, el patrón de nombres y los identificadores con número de uso |
| 2 a 4 | `rand`, `mlua` | El azar con semilla y el motor de Lua |

- **El plan de la etapa 1 ya usa las más descargadas de Rust.** No hay que cambiar ninguna.
- **Para una consola con pantalla, como la de Codex: `ratatui`.** Decidido por el usuario: entra en la etapa 2, con `mu-world`. No reemplaza a la consola de líneas de la tarea 8. Ver [La consola](#la-consola).
- **Lo propio de MU se escribe acá:** el cifrado y la forma de cada mensaje. No hay ninguna librería popular para eso.
- `sqlx`, `governor` y `slotmap` traen una licencia que `deny.toml` no lista. Ver [Licencias](#licencias).

## Cómo leer los números

| Columna | Qué es |
|---|---|
| Descargas | Las de los últimos 90 días en crates.io. `M` son millones |
| La usan | Cuántas crates publicadas dependen de ella |
| Versión | La última estable, y cuándo salió |

Todas publicaron versión en 2026, salvo las que dicen otra cosa.

## Lo que el plan ya usa

| Librería | Descargas | La usan | Versión |
|---|---|---|---|
| `tokio` | 378 M | 90.463 | 1.54.2, diciembre |
| `tokio-util` | 297 M | 9.489 | 0.7.20, octubre |
| `bytes` | 409 M | 20.407 | 1.12.2, noviembre |
| `serde` | 530 M | 153.940 | 1.0.230, diciembre |
| `toml` | 387 M | 24.295 | 1.2.3, noviembre |
| `tracing` | 345 M | 52.255 | 0.1.45, diciembre |
| `tracing-subscriber` | 238 M | 22.398 | 0.3.24, diciembre |
| `thiserror` | 659 M | 87.275 | 2.0.21, septiembre |
| `anyhow` | 359 M | 57.081 | 1.0.105, noviembre |
| `proptest` | 101 M | 15.378 | 1.12.0, octubre |

## Paquetes

### Cortar el flujo
Ya está hecho a mano: `protocol::split`, de la tarea 2.

`tokio-util` trae un módulo `codec`. Su `Decoder::decode` recibe un `BytesMut` y devuelve `Result<Option<...>>`, igual que `split`. Con un adaptador de pocas líneas, `FramedRead` se encarga del buffer y del bucle de lectura de la tarea 7.

| Se gana | Cuesta |
|---|---|
| No escribir el bucle de lectura. Estimado, sin medir: unas 15 líneas | El adaptador va en `runtime`: `tokio-util` depende de `tokio`, y `protocol` no puede |
| | `FramedRead` se recorre con `StreamExt`, que está en otra crate: `tokio-stream` (192 M) o `futures-util` (383 M) |

**`LengthDelimitedCodec`, el que viene hecho, no sirve:** usa un solo ancho de largo por conexión, y acá C1 lo lleva en 1 byte y C2 en 2.

**Opinión de Claude:** opcional. El ahorro es chico.

### Leer y escribir los campos

| Para qué | Librería | Descargas | La usan | Versión | Comentario |
|---|---|---|---|---|---|
| Leer y escribir por posición | `bytes` (`Buf`, `BufMut`) | 409 M | 20.407 | ya está | Sin dependencia nueva |
| Pasar de número a enum y volver: códigos, clases, mapas | `num_enum` | 84 M | 1.182 | 0.7.6, marzo | `TryFromPrimitive` da error si el número no existe |
| Banderas de bits | `bitflags` | 717 M | 5.791 | 2.13.2, septiembre | Opciones de ítems y estados |
| Describir un paquete con atributos | `binrw` | 7,1 M | 251 | 0.15.2, julio | Ver abajo |
| Lo mismo, con bits | `deku` | 1,2 M | 73 | 0.21.0, diciembre | Ver abajo |

**`binrw` y `deku`: descartadas por el usuario el 2026-12-16.** Eligió que el código de cada paquete se genere desde archivos propios, uno por mensaje y por perfil: [`protocolos-por-version.md`](protocolos-por-version.md). Lo que sigue queda como registro de la comparación.

Con ellas se anota cada campo y la librería escribe la lectura y la escritura, campo por campo. No copian el struct a la red.

| | `binrw` | `deku` |
|---|---|---|
| Descargas | 7,1 M | 1,2 M |
| La usan | 251 | 73 |
| Estrellas en GitHub | 864 | 1.400 |
| Licencia | MIT | MIT o Apache-2.0 |
| Orden de bytes por campo | Sí | Sí |
| Relleno | `pad_before`, `pad_after` | `pad_bytes_before`, `pad_bytes_after` |
| Bits sueltos | Con otra crate (`modular-bitfield` o `bilge`) | Propio: `bits = 4` |
| Enum por código | `repr`, `magic` | `id_type`, `id` |

- **Se gana:** un paquete nuevo es un struct anotado, sin código de lectura ni de escritura.
- **Cuesta:** el código lo escribe una macro y no se ve. Los errores son los de la librería, y `AGENTS.md` pide que digan qué falló y con qué.

**Opinión de Claude, antes de esa decisión:** hoy, a mano, como dice el plan. Al llegar la etapa 2, escribir tres paquetes reales con cada una, comparar contra los bytes del original y elegir.

**Descartadas**

| Librería | Descargas | Por qué no |
|---|---|---|
| `zerocopy` | 405 M | Copia el struct a la red, que es lo que `paquetes.md` prohíbe |
| `nom`, `winnow` | 293 M y 462 M | Solo leen, y son para formatos variables. Acá las posiciones son fijas |

### Cifrado y protocolo de MU
**No hay nada usable.** SimpleModulus y XOR32 van a mano. OpenMU es MIT y se puede citar; las claves ya se compararon en `paquetes.md`.

- En crates.io, «muonline» y «simplemodulus» no devuelven ninguna crate.
- En GitHub hay tres intentos en Rust. Ninguno es popular.

| Proyecto | Estrellas | Comentario |
|---|---|---|
| [`darfink/muonline-packet`](https://www.github.com/darfink/muonline-packet) | 20 | 6 commits. Su página no muestra licencia |
| [`darfink/MuRust`](https://github.com/darfink/MuRust) | 14 | Season 2. Su página no muestra licencia |
| [`douglasmakey/mu-rust`](https://dev.to/douglasmakey/from-nostalgia-to-code-building-a-mu-online-server-in-rust-391h) | no se miró | Una serie de artículos. Llega a la lista de mundos, con `tokio-util` codec, `bytes` y lectura a mano |

## Conexiones y programa (etapa 1)

| Para qué | Librería | Descargas | La usan | Versión | Opinión de Claude |
|---|---|---|---|---|---|
| Tope total, tiempos, señales, apagado | `tokio` y `tokio-util` | | | ya están | Alcanza con lo que traen |
| Avisar si el sistema permite menos archivos abiertos que `connections` (tarea 8) | `rlimit` | 8,5 M | 150 | 0.12.0, noviembre | **Sí.** La biblioteca estándar no lo ofrece, y llamar al sistema pide `unsafe`. Trae `getrlimit` en Unix y `getmaxstdio` en Windows |
| Decir la línea de un valor inválido, como un código repetido (tarea 6) | `toml::Spanned` | 387 M | | ya está | **Sí.** Es parte de `toml` |
| Pedidos por segundo | `governor` | 26 M | 539 | 0.10.4, diciembre de 2025 | Todavía no. Un contador por conexión son pocas líneas. Mirarla en la etapa 2: trae un limitador por clave para los fallos por cuenta y por dirección |
| `--config` | `clap` | 335 M | 54.177 | 4.6.10, noviembre | Todavía no. Son 21 crates para un argumento |
| Una consola más linda | `ratatui`, `rustyline` o `reedline` | | | | Ver [La consola](#la-consola) |
| Registro a archivos que rotan | `tracing-appender` | 58 M | 1.469 | 0.2.6, diciembre | En la etapa 1, pedido del 2026-12-16: ver [registro.md](registro.md) |

## La consola

Pedido del usuario (2026-12-16): una terminal linda, como la de Codex y Claude Code, y saber si la de ellos es propietaria o sale de una crate conocida.

**No es propietaria.**

| Programa | Con qué está hecha | Fuente |
|---|---|---|
| Codex, de OpenAI | Rust, con `ratatui` 0.30.2 sobre `crossterm` 0.29.0. Usa una copia propia de `crossterm`, fijada a un commit, y funciones de `ratatui` marcadas como inestables | Los `Cargo.toml` de `openai/codex`, leídos el 2026-12-16 |
| Claude Code | No es Rust: TypeScript, con React e Ink | [The Pragmatic Engineer](https://newsletter.pragmaticengineer.com/p/how-claude-code-is-built), septiembre de 2025 |

### Las opciones

| | Qué da | Descargas | La usan | Versión | Crates que suma | Licencias |
|---|---|---|---|---|---|---|
| Líneas, sin librería | Lo que pide hoy la tarea 8. `tracing-subscriber` ya trae colores para el registro | | | | 0 | |
| `rustyline` | Historial y edición de la línea | 17 M | 1.316 | 19.0.0, octubre | 20 | BSL-1.0, en Windows |
| `reedline` | Lo mismo. Es la de Nushell | 1,5 M | 171 | 0.53.0, noviembre | 61 | Pasan |
| `ratatui` con `crossterm` | Una pantalla: paneles, tablas y colores | 32 M y 68 M | 7.532 y 9.092 | 0.30.2, junio, y 0.29.0, abril de 2025 | 79 | Zlib |

`ratatui` tiene 23.300 estrellas y es MIT, igual que `crossterm`. **Descartada:** `cursive` (351.000), sin versión desde agosto de 2024.

### Qué trae `ratatui` que acá sirve
- **Una pantalla que no tapa el registro.** Con `Viewport::Inline` ocupa solo las últimas líneas, y `insert_before` escribe arriba. El registro queda en la terminal y se puede subir a leerlo.
- **Deja la terminal como estaba.** `ratatui::init` la prepara y la devuelve si el programa entra en pánico; `restore` hace lo mismo al salir.
- **Se prueba sin terminal:** `TestBackend` dibuja en memoria.
- **Va con tokio:** `crossterm`, con `event-stream`, entrega las teclas como un flujo asíncrono.

### Qué cuesta
- **No reemplaza a la consola de líneas.** La tarea 8 pide que el programa siga andando sin entrada estándar, como servicio, y su prueba le manda las órdenes por ahí. En un contenedor pasa lo mismo. La pantalla sería un segundo modo, solo cuando hay una terminal.
- **El registro tiene que pasar por la pantalla.** Mientras está dibujada, no puede escribir directo en la salida.
- **Ctrl+C llega como una tecla, no como señal.** Hay que tratarla como `quit`.
- **No trae un campo para escribir.** Se hace a mano, o con `tui-input` (812.000) o `tui-textarea` (658.000, sin versión desde octubre de 2024).
- **Suma 79 crates y la licencia Zlib,** por `foldhash`, igual que `sqlx`.
- **`crossterm` no saca versión desde abril de 2025,** y Codex usa una copia propia.
- **El diseño dice «Consola» y deja afuera la interfaz gráfica.** Una pantalla en la terminal no es una ventana, pero cambia qué es la consola. Lo decide el usuario.

### Cuándo

| Opción | Se gana | Cuesta |
|---|---|---|
| **A.** Una tarea aparte en la etapa 1, después de la 8 | La pantalla desde el principio | Hay poco para mostrar: mundos, conexiones y cierres. La decisión sobre Zlib se adelanta |
| **B.** En la etapa 2, con `mu-world` | Hay jugadores, mundos y carga para mostrar. Zlib se decide una vez, junto con `sqlx` | La etapa 1 queda con líneas |

**Decidido por el usuario (2026-12-16): una consola de líneas con `reedline`, ahora, en `mu-login`; `ratatui` queda para el panel de `mu-world`, a pantalla completa.** `reedline` da historial, Tab, sugerencias y colores; no suma Zlib. Ver [registro.md](registro.md#la-consola).

**Antes, decidido por el usuario (2026-12-16): la B.** La pantalla entra en la etapa 2, con `mu-world`. La tarea 8 queda como está, con líneas, y la licencia Zlib se decide entonces, junto con `sqlx`.

**Opinión de Claude:** hacerla con `Viewport::Inline`, para no tapar el registro.

## Base de datos y cuentas (etapa 2)

### La base

| | `sqlx` | `tokio-postgres` con `deadpool-postgres` | `diesel` con `diesel-async` | `sea-orm` |
|---|---|---|---|---|
| Descargas | 72 M | 35 M y 10 M | 15 M y 8 M | 7 M |
| La usan | 4.696 | 1.028 y 267 | 724 y 136 | 615 |
| Versión | 0.9.1, noviembre | 0.7.19 y 0.15.0, diciembre | 2.4.1 y 0.10.1, diciembre | 2.0.4, septiembre |
| Cómo se escribe una consulta | SQL común | SQL común | Un lenguaje propio en Rust | Un ORM, sobre `sqlx` |
| Se comprueba al compilar | Sí, con `query!` | No | Sí | No se miró |
| Migraciones | Propias: `migrate!` | Con otra crate (`refinery`, 4 M) | Propias | Propias |
| Avisos de PostgreSQL | `PgListener` | Sí, más a mano | No se miró | No se miró |
| Crates que suma | 133 | 85 | No se contó | No se contó |

`sqlx` tiene 17.600 estrellas. Sus puntos a favor para este proyecto:
- El SQL queda en SQL, en un solo lugar y con nombre, como pide `AGENTS.md`.
- `PgListener` es lo que [`subservidores.md`](subservidores.md) ya propone para los avisos entre mundos. Reconecta solo, y los avisos que llegan durante el corte se pierden.
- `#[sqlx::test]` crea una base nueva para cada prueba y le aplica las migraciones.

Lo que cuesta:
- **Comprobar al compilar pide una base encendida,** o guardar en el repositorio lo que genera `cargo sqlx prepare` y controlarlo en el CI.
- Suma 133 crates y una licencia nueva.

**Opinión de Claude:** `sqlx`.

### Lo demás

| Para qué | Librería | Descargas | La usan | Versión | Comentario |
|---|---|---|---|---|---|
| Contraseñas con Argon2id | `argon2` | 41 M | 1.862 | 0.6.0, agosto | Se comprueba fuera del hilo del mundo |
| Identificadores de ítems y de operaciones | `uuid` | 320 M | 25.470 | 1.29.3, noviembre | El esquema ya pide UUID v7 |
| El patrón de nombres | `regex` | 401 M | 26.858 | 1.13.2, noviembre | El patrón configurable, como OpenMU |
| Texto del cliente a UTF-8 | `encoding_rs` | 196 M | 1.787 | 0.8.44, octubre | Para nombres y chat. Qué página usa el cliente y cómo se elegiría: [`codificacion-del-texto.md`](codificacion-del-texto.md), sin decidir |
| Fechas: vencimiento del VIP, horarios | `time` o `chrono` | 301 M y 293 M | 7.900 y 39.795 | 0.3.55 y 0.4.46 | `sqlx` trae soporte para las dos. Para `jiff` (175 M), no |

## El juego (etapas 2 a 4)

| Para qué | Librería | Descargas | La usan | Versión | Comentario |
|---|---|---|---|---|---|
| Identificadores con número de uso | `slotmap` | 54 M | 677 | 1.1.1, diciembre de 2025 | 1.400 estrellas. Las otras dos que hay no sacan versión desde 2023 |
| Mensajes entre la red y el hilo del mundo | `tokio` (`mpsc`) | | | ya está | Trae `blocking_recv` para un hilo sin `async`. No hace falta `crossbeam-channel` |
| Azar | `rand` | 787 M | 35.087 | 0.10.5, diciembre | Con `rand_pcg` o `rand_chacha`, un generador con semilla para repetir pruebas. `game` lo sigue recibiendo como dato |
| Caminos de los monstruos | `pathfinding` | 734.000 | 74 | 4.17.0, noviembre | La menos usada de la lista. **No se comprobó cómo busca caminos el original** |
| Lua | `mlua` | 3,7 M | 577 | 0.12.3, noviembre | En [`motor-de-lua.md`](motor-de-lua.md) |

**Descartadas:** `bevy_ecs` (3,4 M), `hecs` y los marcos de actores. Cambian la arquitectura aprobada.

## Pruebas

| Para qué | Librería | Descargas | La usan | Opinión de Claude |
|---|---|---|---|---|
| Archivos temporales, para la configuración y el `reload` | `tempfile` | 314 M | 46.636 | **Sí,** desde la tarea 6 |
| Un caso con nombre por cada fila de una tabla | `rstest` | 47 M | 3.920 | Opcional |
| Lecturas partidas sin abrir un puerto | `tokio-test` | 24 M | 4.269 | Opcional. El plan ya prueba con puertos de verdad |
| Medir el costo de una fórmula | `criterion` | 95 M | 21.053 | En la etapa 4 |
| Arrancar el programa en una prueba | `assert_cmd` | 23 M | 5.822 | No hace falta: Cargo ya da la ruta en `CARGO_BIN_EXE_mu-login` |
| PostgreSQL en un contenedor por prueba | `testcontainers` | 21 M | 952 | No. Son 240 crates, y con `#[sqlx::test]` alcanza |
| Guardar la salida y compararla después | `insta` | 49 M | 5.832 | **No.** El valor esperado saldría de correr el código, y `AGENTS.md` no lo permite |

## Licencias
`deny.toml` permite MIT, Apache-2.0, BSD, ISC y Unicode-3.0. Con esa lista:

| Librería | Qué no pasa | Por dónde entra |
|---|---|---|
| `sqlx` | `foldhash`, Zlib | `hashlink`, que pide el hasher por defecto de `hashbrown` |
| `governor` | `foldhash`, Zlib | `hashbrown` |
| `slotmap` | Ella misma, Zlib | |
| `ratatui` | `foldhash`, Zlib | `hashbrown`, desde `ratatui-core` y `kasuari` |
| `rustyline` | `clipboard-win` y `error-code`, BSL-1.0 | Solo en Windows |
| `testcontainers` | CDLA-Permissive-2.0 y una excepción de LLVM | `webpki-root-certs` y `winx` |
| `bevy_ecs` | `foldhash` y `slotmap`, Zlib | |

**Zlib y BSL-1.0 son licencias permisivas, no son GPL.** Aceptarlas es una línea en `deny.toml`, y lo decide el usuario. Las demás de este documento pasan con la lista de hoy.

Comprobado con `cargo-deny` 0.22.3 y el `deny.toml` de hoy, sobre un proyecto descartable por librería. Las crates que suma cada una se contaron con `cargo tree --target all`.

**Corregido el 2026-12-16:** la primera versión contaba con `cargo metadata`, que incluye dependencias opcionales apagadas. Daba crates de más (152, 82 y 284, en lugar de 133, 85 y 240) y le atribuía Zlib a `testcontainers`. Las conclusiones no cambian.

## Qué se comprobó y qué no

| | |
|---|---|
| **Comprobado** | Descargas, quién las usa, versiones y licencias: API de crates.io, el 2026-12-16 |
| **Comprobado** | Qué hace cada una: su documentación, por Context7 (`tokio-util`, `binrw`, `deku`, `sqlx`, `ratatui`), y su código para lo demás (`toml`, `rlimit`, `governor`, `num_enum`, `tokio`, `argon2`, `crossterm`) |
| **Comprobado** | Con qué está hecha la terminal de Codex: sus `Cargo.toml` |
| **De segunda mano** | Con qué está hecha la de Claude Code: un artículo de septiembre de 2025 |
| **Sin medir** | Las 15 líneas que ahorraría el codec |
| **Sin comprobar** | Cómo busca caminos el original. La página de códigos del cliente se analizó después, en [`codificacion-del-texto.md`](codificacion-del-texto.md) |
| **A medias** | Las estrellas salen de la página de GitHub; algunas copias eran de octubre y noviembre. De los tres proyectos de MU solo se leyó la portada |
| **No se hizo** | Compilar el servidor con alguna de ellas |

## Qué se decide en cada etapa

| Etapa | Qué se decide |
|---|---|
| 1 | `rlimit` y `tempfile`. Si la tarea 7 usa el codec |
| 2 | `sqlx` y si se acepta Zlib. La pantalla con `ratatui`, que ya está decidida para esta etapa. `argon2`, `uuid`, `regex`, `num_enum`, `bitflags`. `slotmap`. La página de códigos, para `encoding_rs` |
| 3 y 4 | `rand`, `criterion`, y `pathfinding` contra lo que hace el original |
| 6 | `clap`. `rustyline` o `reedline`, si la consola de líneas sigue en uso |
