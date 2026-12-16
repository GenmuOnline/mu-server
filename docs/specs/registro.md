# Registro

Pedido del usuario (2026-12-16): registrar todo, en la consola y en archivos, y que más adelante se pueda mandar a un sistema dedicado como AWS o Grafana. Con las librerías de registro más usadas de Rust.

## Con qué
`tracing` arma los eventos, `tracing-subscriber` decide dónde y cómo se escriben, y `tracing-appender` escribe los archivos desde otro hilo y los rota. Son las de tokio; los números de uso están en [librerias.md](librerias.md).

## Dónde

| Salida | Formato | Cuándo |
|---|---|---|
| Consola, por la salida de errores | Texto, con colores si es una terminal | Siempre |
| Archivos `<programa>.<fecha>.jsonl` | Una línea JSON por evento, un archivo por día (UTC) | Si `[log] directory` está puesto |

La salida estándar queda para lo que contestan las órdenes: `worlds`, `status` y `help`. Ver [La consola](#la-consola).

**JSON, porque es lo que leen sin traducir** los agentes de Grafana (Alloy, para Loki) y de AWS (CloudWatch). Mandar directo a esos sistemas, con OpenTelemetry, se suma cuando haya uno: no cambia los eventos, agrega una salida.

## Configuración

```toml
[log]
level = "info"          # "error", "warn", "info", "debug" o "trace"
directory = "logs"      # sin esto, solo la consola; relativo a donde arranca el programa
files_kept = 14         # un archivo por día; 0 los guarda todos
waiting_lines = 128000  # líneas que pueden esperar al archivo; no puede ser 0
```

Cambiar `[log]` pide reinicio, y `reload` lo avisa. Un error que no deja arrancar (un archivo de configuración roto, un puerto ocupado) sale solo por la consola: el registro empieza después.

## Qué se registra

| Nivel | Evento |
|---|---|
| warn | el sistema deja abrir menos archivos que `connections`; `reload` falló y sigue la lista anterior; no se pudo aceptar una conexión; el servidor no pudo armar o mandar una respuesta (es un error suyo o de la configuración, no del cliente) |
| info | escucha, en qué dirección y con cuántos mundos; `reload`, con cuántos mundos y qué pide reinicio; se apaga y por qué (`quit` o una señal); terminó |
| debug | cada conexión que se cierra, con el motivo; antes, si hubo un error, qué falló (`bad packet`, `cannot read`, `cannot write`); una conexión rechazada por los límites; el mundo que eligió el cliente y si recibió la dirección |

Los eventos de una conexión llevan la red del cliente, para seguir a uno sin mirar a los demás.

Lo que no pudo mandar el servidor se cuenta aparte en `status` (`cannot send`), para no culpar al cliente con un `bad packet`.

## Qué no se registra
- **La dirección completa de un jugador:** solo su red, `192.0.2.0/24` en IPv4 y los primeros 48 bits en IPv6. La del servidor sí.
- **El contenido de los paquetes.** De un paquete malo se anota el error: el encabezado, el código o los largos, nunca el resto.

## Lo que no frena al servidor
Los archivos los escribe otro hilo. Si el disco se atrasa, hasta `waiting_lines` líneas esperan en memoria (128.000 por defecto, el valor de la librería) y las que siguen se pierden antes que demorar a un jugador. `status` dice cuántas se perdieron.

Ese tope es de memoria, no de disco. Lo que ocupa el disco lo limita `files_kept`.

## Cuánto ocupa
Medido el 2026-12-16 con 5.000 clientes que piden la lista y eligen un mundo, en debug: 2 líneas por cliente, 252 bytes por línea, unos 500 bytes por cliente. Con gzip, el archivo quedó 52 veces más chico; todos venían de la misma red, así que con jugadores reales seguramente comprime menos (no medido). En info solo se anotan arranques, recargas y apagados.

## Cómo lo hacen otros

| Servidor | Cuándo empieza otro archivo | Cuántos guarda | Comprime |
|---|---|---|---|
| OpenMU | Serilog, configurable desde su panel; no confirmé con qué archivos. El de archivos de Serilog, por defecto, deja de escribir a 1 GB | 31, el de Serilog | No; hay un agregado aparte con gzip |
| TrinityCore | Por tamaño (`MaxFileSize`, hasta 4 GB), con fecha en el nombre | No encontré opción | No |
| AzerothCore | Al arrancar: agrega o sobrescribe, con copia opcional del anterior. También puede escribir en la base | No encontré opción | No |
| Minecraft (log4j2, en Sponge) | Al arrancar o a los 200 MB | 5 | Sí, `.log.gz` |
| Docker, driver `local` | A los 20 MB | 5 (100 MB) | Sí |
| Docker, driver `json-file` (el de siempre) | Nunca, salvo que se configure | Sin límite | No |
| `mu-login` | Por día (UTC) | `files_kept`, 14 | No, por ahora |

Fuentes: [AzerothCore](https://www.azerothcore.org/wiki/logging-configuration), [TrinityCore](https://dduarte.github.io/tc_335_wiki/worldserver.conf_1704044.html), [OpenMU #1235](https://github.com/MUnique/OpenMU/pull/1235), [Serilog.Sinks.File](https://libraries.io/nuget/Serilog.Sinks.File), [Sponge](https://docs.spongepowered.org/7.4.0/de/server/spongineer/logs.html), Docker [`local`](https://docs.docker.com/engine/logging/drivers/local.md) y [`json-file`](https://docs.docker.com/engine/logging/drivers/json-file.md).

**Decidido por el usuario (2026-12-16): no se comprime por ahora.** Se vuelve a ver si debug queda prendido mucho tiempo o si no se usa Grafana.

`tracing-appender` 0.2.6 solo corta por tiempo y no comprime. La única crate que suma tamaño y gzip encima, `logroller`, es GPL-3.0 y casi no se usa.

## La consola

Con una terminal, `mu-login` abre un editor de líneas (`reedline`): historial con flechas, Tab que completa y lista las órdenes, la orden en gris mientras se escribe (la flecha derecha la acepta) y colores: verde si la primera palabra es una orden, rojo si no. Sin terminal (servicio, contenedor sin `tty`, pruebas) lee líneas de la entrada estándar, como antes.

- **El editor solo se abre** si la entrada y la salida de errores son una terminal, `TERM` no es `dumb` y `[console] interactive` no es `false`.
- **El registro pasa por arriba del renglón.** Espera en una cola que nunca bloquea: si pasan más de `[console] waiting_lines`, las nuevas se pierden y `status` las cuenta. Mientras una orden contesta, el registro sigue saliendo por la salida de errores.
- **Las respuestas las escribe solo la consola,** por la salida estándar, en los dos modos.
- **Ctrl+C** hace lo mismo que `quit`. **Ctrl+D** avisa y no cierra. Si el editor falla, se cierra la consola y el servidor sigue.
- **Se cierra en toda salida** (`quit`, Ctrl+C, SIGTERM): la terminal queda como estaba y se ven `stopping` y `stopped`.
- **Colores:** solo en una terminal, y nunca con `NO_COLOR` puesto ([no-color.org](https://no-color.org)).
- **Historial:** con `[console] history_file` se guarda en un archivo (uno por programa, hasta `history_lines`; `*.history` está en `.gitignore`). **Todo lo que se escribe queda ahí:** las órdenes que pidan contraseñas (tarea 8 de la etapa 2) no pueden recibirlas en la misma línea.
- Cambiar `[console]` pide reinicio.

```toml
[console]
interactive = true
# history_file = "mu-login.history"
history_lines = 1000
waiting_lines = 1000
```

Las órdenes se declaran en una tabla (`CommandSpec`: nombre y resumen) y de ahí salen `help`, Tab, la sugerencia y el color. Los subcomandos y sus argumentos (`account create <cuenta>`) los lee cada programa; completar nombres de mapas o jugadores se suma cuando una orden lo necesite, no antes.

### Pedir un secreto
Una orden que necesita una contraseña no la recibe en su línea: pide la respuesta con `Lines::ask_secret`, y la consola la lee aparte.

- **Con terminal,** un segundo editor, solo para esa línea: muestra un `*` por cada carácter y no tiene historial ni archivo. El editor de las órdenes guarda `account create Test` y nada más.
- **Sin terminal,** el secreto es la línea siguiente de la entrada; la consola escribe el nombre de lo que pide y nunca el texto.
- **Ctrl+C o Ctrl+D** mientras se pide cancelan la orden; el servidor sigue. Una señal de cierre (SIGTERM) la corta y deja la terminal como estaba.
- El texto viaja en un `Secret`, que no se imprime ni con `{:?}`. Mientras se escribe, el registro espera en su cola.

Comprobado en una pseudo-terminal el 2026-12-16: con una contraseña de 10 caracteres la pantalla mostró solo asteriscos, el archivo de historial no la tiene y la terminal volvió con eco, también con SIGTERM a mitad del pedido.
