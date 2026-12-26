# Registro

Pedido del usuario (2026-12-16): registrar todo, en la consola y en archivos, y que más adelante se pueda mandar a un sistema dedicado como AWS o Grafana. Con las librerías de registro más usadas de Rust.

## Con qué
`tracing` arma los eventos, `tracing-subscriber` decide dónde y cómo se escriben, y `tracing-appender` escribe los archivos desde otro hilo y los rota. Son las de tokio; los números de uso están en [librerias.md](librerias.md).

## Dónde

| Salida | Formato | Cuándo |
|---|---|---|
| Consola, por la salida de errores | Texto, con colores si es una terminal | Siempre |
| Archivos `<programa>.<fecha>.jsonl` | Una línea JSON por evento, un archivo por día (UTC) | Si `[log] directory` está puesto |

La salida estándar queda para las respuestas de las órdenes, entre ellas `worlds`, `status`, `help` y el `reload` de `mu-world`. Ver [La consola](#la-consola).

**JSON, porque es lo que leen sin traducir** los agentes de Grafana (Alloy, para Loki) y de AWS (CloudWatch). Mandar directo a esos sistemas, con OpenTelemetry, se suma cuando haya uno: no cambia los eventos, agrega una salida.

## Configuración

```toml
[log]
level = "info"          # "error", "warn", "info", "debug" o "trace"
directory = "logs"      # sin esto, solo la consola; relativo a donde arranca el programa
files_kept = 14         # un archivo por día; 0 los guarda todos
waiting_lines = 128000  # líneas que pueden esperar al archivo; no puede ser 0
```

`[log] level = "debug"` aumenta el detalle de todo el proceso. `[log.targets]` permite ajustarlo
por prefijo de módulo. Por ejemplo, `"mu_world::world_thread" = "debug"` habilita en consola y
archivo las muertes de monstruos, la aplicación de XP y la colocación de Zen en el piso. Los
módulos sin una coincidencia usan el nivel general. Los eventos de muerte y colocación incluyen
el mapa, la celda, el tiempo del mundo y las claves que ayudan a encontrarlos en una traza.

Cambiar `[log]` pide reinicio, y `reload` lo avisa. Un error que no deja arrancar (un archivo de configuración roto, un puerto ocupado) sale solo por la consola: el registro empieza después.

## Qué se registra

| Nivel | Evento |
|---|---|
| warn | el sistema deja abrir menos archivos que `connections`; en `mu-login` falla la lectura de configuración (`reload failed`); por separado, si falla o se demora la consulta de mundos, se conserva la última lista y aumenta su antigüedad; no se pudo aceptar una conexión; el servidor no pudo armar o mandar una respuesta (es un error suyo o de la configuración, no del cliente) |
| warn | `mu-world` rechaza la recarga de tasas y reglas de MUna (`reload refused`, con el motivo en `reason`) |
| info | en `mu-login`, dirección de escucha (`listening`) y resultado de `reload`: qué cambios piden reinicio o si no hay ninguno; se apaga y por qué (`quit` o una señal); terminó |
| info | `mu-world` aplicó las tasas (`reward rates applied`), las reglas (`MUna rules applied`) o ambas (`reward rates and MUna rules applied`), o mantuvo las vigentes (`the file is good; the reward rates did not change`) |
| debug | cada conexión que se cierra, con el motivo; antes, si hubo un error, qué falló (`bad packet`, `cannot read`, `cannot write`); una conexión rechazada por los límites; cada pedido de lista y cada selección de mundo, incluida la que no tiene dirección disponible |

En `mu-world`, cada resultado de la [recarga de tasas y reglas](planes/2026-12-22-etapa-4-combate.md#15b-publicar-las-tasas-y-las-reglas-en-caliente) tiene una respuesta por la salida estándar y un solo evento con los mismos datos. Un rechazo lleva un único `warn!`. Ni `usage: reload` ni una orden interrumpida sin respuesta dejan un evento de recarga. Si se publicó antes del cierre, se informa la aplicación aunque se cierre el canal de respuesta. La supervisión registra por separado las fallas del mundo.

Solo una aplicación lleva `world`, `turn` (vueltas terminadas más una), `now_ms` (tiempo monotónico del mundo en milisegundos) y los seis valores decimales `previous_xp`, `previous_common_chance`, `previous_zen`, `applied_xp`, `applied_common_chance` y `applied_zen`. Si solo cambian las reglas, los valores anteriores y nuevos coinciden. Si hay cambios que requieren reinicio, la consola agrega `restart to apply: <lista>` y el mismo evento de nivel `info` lleva `restart_to_apply`. En `mu-login`, `reload` comunica el resultado solo por el registro.

En `mu-login`, `world list requested` y la selección comparten un `connection_id` numérico local al proceso. Cada lista incluye `request` desde 1 por conexión y `loads` con los pares públicos de código y carga enviados al cliente, incluido el 99 si se habilitó el reintento. Durante el arranque conjunto, `world list pending` identifica el pedido antes de esperar, incluso si el jugador se desconecta y no hay respuesta. La antigüedad de la lectura en milisegundos (`age_ms`) se omite hasta la primera lectura.

Los eventos de una conexión llevan la red del cliente, para seguir a uno sin mirar a los demás.

Lo que no pudo mandar el servidor se cuenta aparte en `status` (`cannot send`), para no culpar al cliente con un `bad packet`.

## Qué no se registra
- **La dirección completa de un jugador:** solo su red, `192.0.2.0/24` en IPv4 y los primeros 48 bits en IPv6. La del servidor sí.
- **El contenido de los paquetes.** De un paquete malo se anota el error: el encabezado, el código o los largos, nunca el resto.

## Traza de juego por sesión

En `mu-world`, la sección opcional `[protocol_trace]` habilita el comando de consola `trace`.

```toml
[protocol_trace]
directory = "traces"
seconds = 300
max_bytes = 8388608
waiting_lines = 1024
```

La ruta es relativa al archivo de configuración. Cada traza usa el tiempo y los bytes indicados.
El directorio debe ser accesible para `mu-world` y para el operador que exporta la traza.

`trace start <character>` elige el personaje que ya entró al mundo. Solo puede haber una traza
activa. Cambiar la sección requiere reiniciar. `trace status` muestra el archivo, el estado y las líneas perdidas. `trace stop` cierra
la traza y deja que el escritor termine. Salir del mundo o desconectarse cierra esa sesión.

El archivo `.tsv` vive en el directorio configurado y se crea con un nombre único. El encabezado
identifica el perfil, la versión anunciada al cliente y el mundo. La revisión de la compilación figura
si se definió `MU_BUILD_REVISION` al compilar. En los demás casos figura la versión del programa. Cada fila incluye el tiempo
monotónico desde el comienzo de la traza, la dirección, el tipo de mensaje, su código, su largo y
los campos seleccionados. La salida indica el resultado de escritura del lote al socket. La recepción
y la animación en el cliente se verifican del lado del cliente.

La primera lista cubre movimiento, ataque, daño, muerte, experiencia, aparición de botín y recogida.
Se usan los lectores del perfil de protocolo. Los nombres de personajes sirven para seleccionar la
sesión en la consola. Las filas guardan identificadores del juego, coordenadas y valores de combate
y Zen. El ingreso, el chat, los PIN, los ajustes del cliente y los cuerpos de mensajes quedan fuera.

Las trazas se escriben en segundo plano y tienen un límite de tiempo, de bytes y de cola. La cola
descarta y cuenta líneas cuando se llena. El archivo queda disponible para exportarlo después de la
prueba. El registro operativo sigue en consola y JSONL, y la auditoría de operaciones de juego queda
en sus tablas de PostgreSQL.

## Lo que no frena al servidor
Los archivos y la salida de errores sin editor tienen cada uno su propio hilo y su propia cola de `[log] waiting_lines`. Si el disco se atrasa, hasta `waiting_lines` líneas esperan en memoria (128.000 por defecto, el valor de la librería) y las que siguen se pierden antes que demorar a un jugador. `status` dice cuántas se perdieron.

Ese tope es de memoria, no de disco. Lo que ocupa el disco lo limita `files_kept`.

## Cuánto ocupa
Medido antes de agregar una línea por pedido de lista, el 2026-12-16 con 5.000 clientes que piden la lista y eligen un mundo, en debug: 2 líneas por cliente, 252 bytes por línea, unos 500 bytes por cliente. Con gzip, el archivo quedó 52 veces más chico; todos venían de la misma red, así que con jugadores reales seguramente comprime menos (no medido). En info solo se anotan arranques, recargas y apagados.

## Cómo lo hacen otros

| Servidor | Cuándo empieza otro archivo | Cuántos guarda | Comprime |
|---|---|---|---|
| OpenMU | Serilog rota `logs/log.txt` por día o al llegar a 4 MiB | 48 | No en la configuración revisada |
| TrinityCore | Por tamaño (`MaxFileSize`, hasta 4 GB), con fecha en el nombre | No encontré opción | No |
| AzerothCore | Al arrancar: agrega o sobrescribe, con copia opcional del anterior. También puede escribir en la base | No encontré opción | No |
| Minecraft (log4j2, en Sponge) | Al arrancar o a los 200 MB | 5 | Sí, `.log.gz` |
| Docker, driver `local` | A los 20 MB | 5 (100 MB) | Sí |
| Docker, driver `json-file` (el de siempre) | Nunca, salvo que se configure | Sin límite | No |
| `mu-login` | Por día (UTC) | `files_kept`, 14 | No, por ahora |

Fuentes: [AzerothCore](https://www.azerothcore.org/wiki/logging-configuration), [TrinityCore](https://dduarte.github.io/tc_335_wiki/worldserver.conf_1704044.html), [OpenMU, configuración de registro](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/Startup/appsettings.json#L7-L38), [Serilog.Sinks.File](https://libraries.io/nuget/Serilog.Sinks.File), [Sponge](https://docs.spongepowered.org/7.4.0/de/server/spongineer/logs.html), Docker [`local`](https://docs.docker.com/engine/logging/drivers/local.md) y [`json-file`](https://docs.docker.com/engine/logging/drivers/json-file.md).

**Decidido por el usuario (2026-12-16): no se comprime por ahora.** Se vuelve a ver si debug queda prendido mucho tiempo o si no se usa Grafana.

`tracing-appender` 0.2.6 solo corta por tiempo y no comprime. La única crate que suma tamaño y gzip encima, `logroller`, es GPL-3.0 y casi no se usa.

## La consola

En `mu-login` y `mu-world`, `help` lista las órdenes y sus argumentos. Con una terminal, el editor de líneas de `reedline` muestra la [paleta de comandos](2026-12-17-paleta-de-consola.md). Con una entrada por tubería, un servicio sin terminal o `interactive = false`, cada programa lee órdenes completas desde la entrada estándar.

### Elegir una orden

1. Apretá Tab con la línea vacía para ver el catálogo. También podés escribir parte de una orden, acción o descripción. En `mu-login`, escribí `account` seguido de un espacio para ver sus cinco acciones. Buscá `ban` para llegar a `account ban`. En `mu-world`, probá `s` para elegir entre `status` y `shutdown`.
2. Recorré las opciones con ↑ y ↓. A la derecha se ven los argumentos, un resumen y un ejemplo. En una ventana angosta la ayuda pasa debajo de la lista. Si falta altura se priorizan la línea y la selección.
3. Tab completa la orden elegida. La flecha derecha completa el prefijo al final de la línea. Si hay espacio, la barra de teclas muestra qué completaría, por ejemplo `→  account ban`. Esc cierra la paleta y conserva el texto. Con la paleta cerrada, ↑ y ↓ recorren el historial y la flecha derecha acepta la sugerencia en gris.
4. Enter completa un prefijo, una acción, una corrección de una letra en la familia o una opción que elegiste con ↑ o ↓. En los demás casos envía la línea tal como la escribiste. Para aceptar una coincidencia por descripción o por letras en orden, usá Tab o elegila con las flechas. Por ejemplo, `lift` muestra primero `account unban`, y `stop` seguido de Enter devuelve un error de orden desconocida. Si falta un argumento obligatorio, el editor lo señala y deja la línea para corregirla. Los ejemplos nunca se insertan. Con `account ban Nora` el bloqueo dura hasta que se levante. Con `shutdown` sin segundos el mundo se apaga de inmediato.

Cada programa declara la ruta, los argumentos, el resumen y el ejemplo en `CommandSpec`. La paleta busca solo en ese catálogo y conserva los argumentos escritos. El intérprete de cada programa sigue validando las órdenes. Por ejemplo, por tubería hay que escribir `account ban Nora 7` completo.

### Ajustes y registro

- El editor se abre si la entrada y la salida de errores son una terminal, `TERM` es distinto de `dumb` y `interactive` está activado.
- El registro aparece encima de la línea. Si la cola supera `waiting_lines`, se descartan las líneas nuevas y `status` las cuenta. Mientras una orden contesta, el registro sigue saliendo por la salida de errores. La consola escribe las respuestas por la salida estándar. El pedido de confirmación al apagar con la base caída sale por la terminal de errores, incluso si se redirigen las respuestas a un archivo.
- En el panel de `mu-world`, Ctrl+C, Esc o `q` devuelve la consola. SIGTERM apaga el mundo incluso con el panel abierto. Al salir del panel se imprimen en la terminal hasta `waiting_lines` mensajes recientes recibidos mientras estaba abierto.
- En la línea de órdenes, Ctrl+C hace lo mismo que `quit`. Ctrl+D avisa y deja el servidor en marcha. Si el editor falla, se cierra la consola y el servidor sigue. Al salir por `quit`, Ctrl+C o SIGTERM, la terminal vuelve a su estado anterior.
- Los temas son `jade` (predeterminado), `violet`, `amber` y `mono`. Tanto `mono` como [`NO_COLOR`](https://no-color.org) desactivan los colores de la consola. El marcador `›` identifica la selección.
- `history_file` guarda hasta `history_lines` órdenes entre sesiones. Usá un archivo por programa. Todo lo que envíes en la línea de la orden queda en el historial. Ingresá las contraseñas y los códigos personales solo cuando se pidan por separado.
- Cambiar `[console]` requiere reiniciar el programa.

```toml
[console]
interactive = true
theme = "jade"
# history_file = "mu-login.history"
history_lines = 1000
waiting_lines = 1000
```

### Pedir un secreto
Una orden que necesita una contraseña no la recibe en su línea: pide la respuesta con `Lines::ask_secret`, y la consola la lee aparte.

- **Con terminal,** un segundo editor, solo para esa línea: muestra un `*` por cada carácter y no tiene historial ni archivo. El editor de las órdenes guarda `account create Test` y nada más.
- **Sin terminal,** el secreto es la línea siguiente de la entrada; la consola escribe el nombre de lo que pide y nunca el texto.
- **Ctrl+C o Ctrl+D** mientras se pide cancelan la orden; el servidor sigue. Una señal de cierre (SIGTERM) la corta y deja la terminal como estaba.
- El texto viaja en un `Secret`, que no se imprime ni con `{:?}`. Mientras se escribe, el registro espera en su cola.

Comprobado en una pseudo-terminal el 2026-12-16: con una contraseña de 10 caracteres la pantalla mostró solo asteriscos, el archivo de historial no la tiene y la terminal volvió con eco, también con SIGTERM a mitad del pedido.
