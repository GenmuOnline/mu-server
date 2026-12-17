# Plan de implementación de la paleta de consola

**Estado** · Implementación y revisión terminadas el 2026-12-17.

**Objetivo** · Encontrar, entender y completar las órdenes de los dos programas desde la terminal.

**Arquitectura** · Cada app declara las órdenes y mantiene su intérprete. `runtime` comparte el menú, el historial y la ayuda. `config` lee el tema.
**Herramientas** · Rust 1.97, reedline 0.53, nu-ansi-term y las pruebas existentes.
**Diseño** · [Opción B aprobada](../2026-12-17-paleta-de-consola.md).

## Reglas globales

Mantener la sintaxis, los efectos, los lectores sin terminal, las señales y la entrada privada. Usar solo el catálogo local. Las dependencias de los ejecutables se mantienen. La revisión autorizó una dependencia directa para las pruebas de terminal, `portable-pty`. Interfaz en inglés.

## Casos para la revisión

1. Una ráfaga de teclas terminada en Enter debe usar la línea actual.
2. Al editar en mitad de una línea se conserva el argumento con su capitalización.
3. Sin colores y en ventanas pequeñas la selección se distingue y cabe.
4. Los avisos de registro no borran la edición, el historial no contiene secretos.
5. Una búsqueda de una acción no debe ejecutar una orden parcial ni insertar un ejemplo.

### 1. Catálogos, ayuda y configuración

Archivos · `crates/runtime/src/{console,lib}.rs`, `crates/runtime/src/console/commands.rs`, `crates/config/src/lib.rs`, `apps/{mu-login,mu-world}/src/command.rs`, `config/mu-{login,world}.example.toml`.

- [x] Probar que `help_text` incluye `account ban <account> [days]`, las cinco acciones y `shutdown [seconds]` solo donde corresponde. Probar configuraciones previas y temas inválidos.
- [x] Ver fallar con `cargo test -p runtime -p config -p mu-login -p mu-world --lib --locked`.
- [x] Ampliar `CommandSpec` con `name` (ruta), `arguments`, `summary` y `example`, todos `&'static str`. Añadir `usage(&self) -> String` y `ConsoleSettings.theme: ConsoleTheme`. Usar Jade por defecto, Violet, Amber y Mono.
- [x] Repetir las pruebas y comprobar que pasan.
- [x] Guardar el catálogo y los ajustes.

### 2. Búsqueda, navegación y presentación

Archivos · `crates/runtime/src/console/{editing,terminal,palette}.rs` y módulos internos de la paleta con sus pruebas.

- [x] Probar que `ban` prioriza `account ban`, `s` muestra las dos opciones del mundo, y que los ejemplos nunca se completan. Comprobar correcciones en medio de la línea, modo monocromo y ancho reducido.
- [x] Ver fallar con `cargo test -p runtime --locked`.
- [x] Conectar la búsqueda sobre `&'static [CommandSpec]` con el menú de reedline. Mostrar ayuda lateral o debajo según el espacio. Distinguir aceptar una opción y enviar una línea completa. Mantener las entradas incompletas para corregirlas.
- [x] Repetir las pruebas y comprobar que pasan.
- [x] Guardar la edición y la presentación del menú.

### 3. Comprobación en terminal

Archivos · `README.md`, `docs/specs/registro.md` y pruebas de comportamiento de ambos programas.

- [x] Ejecutar los binarios en pseudoterminal con colores y sin ellos. Probar Tab, Esc, flechas, ráfagas, historial, secretos y registro durante la edición.
- [x] Comprobar `help` y las entradas por tubería con las pruebas de los programas.
- [x] Documentar las teclas y los temas. Ejecutar formato, Clippy estricto, pruebas del espacio de trabajo y variantes de CI.
- [x] Revisar el conjunto y guardar los resultados.

## Resultado de la verificación

- En las pseudoterminales de ambos programas se probó el menú con teclado, con los cuatro temas y con `NO_COLOR`. La ayuda se ajustó a 23 columnas. Con dos filas se mantuvieron la orden y el aviso del argumento faltante.
- En `mu-world`, escribir `s`, bajar a `shutdown` y apretar Enter completó la línea sin cerrar el proceso. En `mu-login` se probaron ráfagas de teclas, el historial con Ctrl+R y la llegada de un mensaje de registro durante la edición.
- Al completar `bn   Nóra  7` se conservaron todos los argumentos y separadores. Al borrar la acción de `account ban Nora 7` y volver a completarla, la cuenta y los días siguieron en la línea. Se repitió con una cuenta llamada `B`. Las pruebas de edición no aplicaron bloqueos.
- Se canceló una contraseña de prueba con Ctrl+C. Solo se vieron asteriscos y el historial guardó la orden sin la contraseña.
- Después de integrar los cambios de `main` y corregir el PR pasaron las 469 pruebas del repositorio, incluidas 68 de `runtime`, dos de ayuda por tubería y dos en pseudoterminal. También pasaron 94 pruebas de protocolo con `client` y 67 de la biblioteca de `mu-login` sin las funciones predeterminadas.
- Pasaron el formato, Clippy estricto, la comprobación del generador de protocolo, la compilación de `mu-login` sin las funciones predeterminadas y `cargo deny check`. Persisten los avisos previos de versiones duplicadas de `hashbrown`, `syn` y `windows-sys`.

## Revisión del PR #70

- [x] Priorizar la primera coincidencia en cada descripción. Comprobar que `lift` ofrece desbloquear antes que bloquear y usar el mismo catálogo para los errores de uso y la ayuda.
- [x] Comprobar que Enter solo completa una orden iniciada o una opción elegida. Mantener cerrada la paleta al editar una línea vacía y simplificar la búsqueda.
- [x] Probar las teclas en ambos binarios desde Rust con una pseudoterminal y una sola dependencia directa de pruebas. Verificar el envío de órdenes completas y la respuesta a `stop`.

Las pruebas en pseudoterminal fallaron sobre la versión anterior del PR (`28c6e7b`). En `mu-login`, `lift` seleccionaba primero el bloqueo. En `mu-world`, Enter sobre `stop` dejaba `shutdown` en la línea. Después de las correcciones pasaron cinco veces seguidas. Se pueden repetir con PostgreSQL configurado y este comando.

```sh
cargo test --locked -p mu-login -p mu-world --test behavior console::
```
