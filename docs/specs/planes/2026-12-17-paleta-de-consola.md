# Plan de implementación de la paleta de consola

> Para agentes, usar Superpowers subagent-driven-development y marcar cada paso verificado.

**Objetivo** · Encontrar, entender y completar las órdenes de los dos programas desde la terminal.

**Arquitectura** · Cada app declara las órdenes y mantiene su intérprete. `runtime` comparte el menú, el historial y la ayuda. `config` lee el tema.
**Herramientas** · Rust 1.97, reedline 0.53, nu-ansi-term y las pruebas existentes.
**Diseño** · [Opción B aprobada](../2026-12-17-paleta-de-consola.md).

## Reglas globales

Mantener la sintaxis, los efectos, los lectores sin terminal, las señales y la entrada privada. Usar solo el catálogo local. Sin dependencias nuevas. Interfaz en inglés.

## Casos para la revisión

1. Una ráfaga de teclas terminada en Enter debe usar la línea actual.
2. Al editar en mitad de una línea se conserva el argumento con su capitalización.
3. Sin colores y en ventanas pequeñas la selección se distingue y cabe.
4. Los avisos de registro no borran la edición, el historial no contiene secretos.
5. Una búsqueda de una acción no debe ejecutar una orden parcial ni insertar un ejemplo.

### 1. Catálogos, ayuda y configuración

Archivos · `crates/runtime/src/{console,lib}.rs`, `crates/runtime/src/console/commands.rs`, `crates/config/src/lib.rs`, `apps/{mu-login,mu-world}/src/command.rs`, `config/mu-{login,world}.example.toml`.

- [ ] Probar que `help_text` incluye `account ban <account> [days]`, las cinco acciones y `shutdown [seconds]` solo donde corresponde. Probar configuraciones previas y temas inválidos.
- [ ] Ver fallar con `cargo test -p runtime -p config -p mu-login -p mu-world --lib --locked`.
- [ ] Ampliar `CommandSpec` con `name` (ruta), `arguments`, `summary` y `example`, todos `&'static str`. Añadir `usage(&self) -> String` y `ConsoleSettings.theme: ConsoleTheme`. Usar Jade por defecto, Violet, Amber y Mono.
- [ ] Repetir las pruebas y comprobar que pasan.
- [ ] Guardar el catálogo y los ajustes.

### 2. Búsqueda, navegación y presentación

Archivos · `crates/runtime/src/console/{editing,terminal,palette}.rs` y módulos internos de la paleta con sus pruebas.

- [ ] Probar que `ban` prioriza `account ban`, `s` muestra las dos opciones del mundo, y que los ejemplos nunca se completan. Comprobar correcciones en medio de la línea, modo monocromo y ancho reducido.
- [ ] Ver fallar con `cargo test -p runtime --locked`.
- [ ] Conectar la búsqueda sobre `&'static [CommandSpec]` con el menú de reedline. Mostrar ayuda lateral o debajo según el espacio. Distinguir aceptar una opción y enviar una línea completa. Mantener las entradas incompletas para corregirlas.
- [ ] Repetir las pruebas y comprobar que pasan.
- [ ] Guardar la edición y la presentación del menú.

### 3. Comprobación en terminal

Archivos · `README.md`, `docs/specs/registro.md` y pruebas de comportamiento de ambos programas.

- [ ] Ejecutar los binarios en pseudoterminal con colores y sin ellos. Probar Tab, Esc, flechas, ráfagas, historial, secretos y registro durante la edición.
- [ ] Comprobar `help` y las entradas por tubería con las pruebas de los programas.
- [ ] Documentar las teclas y los temas. Ejecutar formato, Clippy estricto, pruebas del espacio de trabajo y variantes de CI.
- [ ] Revisar el conjunto y guardar los resultados.
