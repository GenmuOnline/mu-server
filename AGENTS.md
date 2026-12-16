# mu-server

Servidor de MU Online en Rust. Es una **recreación** a partir de lo recuperado del 1.02i, no una copia: se toma lo que el jugador ve y juega, no cómo estaba hecho.

## Estado
**El diseño no está aprobado.** Solo existe el armado del proyecto. No escribas código del servidor hasta que el usuario apruebe el diseño.

Antes de empezar, leé [`docs/specs/README.md`](docs/specs/README.md). El diseño dice quién decidió cada cosa; lo marcado con ◇ está abierto.

## Cómo trabajar con el usuario
- En español, claro y corto. Primero el resultado.
- **Sin sesgos.** En lo que está abierto: hechos, opciones, qué se gana y qué cuesta cada una. No escribas tu preferencia como si estuviera decidida, ni cuentes una medición a medias.
- Si algo solo lo sabe el usuario, preguntalo. No lo supongas en silencio.
- Separá siempre lo comprobado de lo deducido.

## Comandos

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build -p mu-login --no-default-features   # sin FoxAnti también tiene que compilar
cargo deny check                                # licencias; hay que instalar cargo-deny
docs/specs/sql/revisar_esquema.sh               # esquema; necesita Docker y Node
```

Los cinco de `cargo` tienen que pasar sin avisos antes de cerrar una tarea.

## Estructura

| Carpeta | Qué es | Puede usar |
|---|---|---|
| `apps/mu-login` | la lista de mundos | `protocol`, `runtime`, `foxanti` |
| `crates/protocol` | el protocolo original de Webzen | nada propio |
| `crates/foxanti` | la capa de FoxAnti, opcional | `protocol` |
| `crates/runtime` | conexiones, consola, apagado | `protocol` |
| `tests/architecture` | controla esta tabla | |

**No crees nada antes de necesitarlo:** ni crates, ni carpetas de sistemas, ni dependencias. Una crate nueva se agrega a la tabla de `tests/architecture` a propósito.

## Reglas de código
- Nombres en inglés. Documentos, comentarios y commits en español.
- `unsafe` prohibido. `unwrap` y `expect`, solo en pruebas.
- La prueba primero, y vela fallar.
- `protocol` y `foxanti` no conocen red, archivos ni reloj. Cuando exista `game`, tampoco, ni la base.
- Los paquetes se leen y escriben por posición. Nunca se copia un struct a la red.
- Ningún código pregunta de qué season es; pregunta qué está prendido.
- Todo límite y todo tiempo sale de la configuración.
- En la base: nombres según [`docs/specs/nombres.md`](docs/specs/nombres.md), sin reglas de juego en procedimientos.
- Cada diferencia a propósito con el 1.02i va a [`docs/diferencias.md`](docs/diferencias.md), con su prueba.

## Cuidados
- No subas contraseñas, direcciones reales, capturas con datos de jugadores ni binarios del juego. En ejemplos, `192.0.2.10`.
- De TrinityCore, AzerothCore y MaNGOS (GPL) se toman ideas, nunca código. OpenMU es MIT: se puede citar.
- No escribas en la base ni en la configuración del servidor viejo sin permiso.
- Contra el ConnectServer original, solo pedidos válidos: cada conexión que él cierra le mata un hilo.

## Skills
Están en `.agents/skills/`; `.claude/skills/` son enlaces. Orígenes y licencias en [`ORIGENES.md`](.agents/skills/ORIGENES.md).

| Cuándo | Skill |
|---|---|
| Escribir o revisar Rust | `rust-best-practices` |
| Código asíncrono con tokio | `rust-async-patterns` |
| Pruebas | `rust-testing` |
| Tablas, consultas o migraciones | `postgresql-table-design`, `supabase-postgres-best-practices` |

Si un skill contradice este archivo o el diseño, mandan estos. Para diseñar y planificar se usa el plugin Superpowers, que no está copiado acá: los diseños van en `docs/specs/` y los planes en `docs/specs/planes/`.

Para la documentación de una biblioteca, consultá la versión actual con Context7 en lugar de confiar en la memoria.
