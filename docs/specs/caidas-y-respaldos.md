# Caídas, apagado y respaldos

2026-12-16. El usuario: hace falta un sistema que cuide los datos cuando el juego se corta por cualquier motivo, mirando cómo lo resuelven OpenMU, los emuladores de WoW y otros servidores populares.

**Estado: aprobado. El usuario lo mergeó el 2026-12-16.** Las seis [decisiones](#decisiones) son suyas. El 2026-12-21 pidió, para la base caída (decisión 3) y para los días del historial de ítems (decisión 5), la regla que usan OpenMU, los servidores populares de WoW y otros juegos afines. Esos proyectos no coinciden. Para el historial eligió ese día 30 días, configurables ([punto 8](#8-poder-reparar-a-mano)). Para la base caída eligió seguir abierto, como hasta entonces ([punto 6](#6-base-caída)). También fijó cuánto se conserva de los respaldos y que su destino se elige. El detalle de cada punto y los demás números del punto 9 los propuso Claude y se aprobaron con el resto, sin discutirlos punto por punto: se ajustan con las pruebas. Lo que dice «ya decidido» viene del [diseño](2026-12-15-servidor-rust-design.md).

Citas: `om/` y `ac/` como en el [índice](README.md). `tc/` es TrinityCore, acá en `d5316bc`. `ra/` es rAthena `1c33058` (Ragnarok) y `fs/`, Forgotten Server `2beaf08` (Tibia). Salvo OpenMU, todos son GPL: ideas, nunca código.

## Para qué
Que una caída no le cueste al jugador nada que le importe, y que al operador le cueste solo esperar a que el servidor vuelva.

| Si pasa esto | Tiene que cumplirse |
|---|---|
| Se cae `mu-world` | Ningún ítem ni zen de un personaje o de un baúl se pierde o se duplica. Lo que estaba en el piso se pierde (decisión 6). Para experiencia y posición, por defecto el primer vencimiento cae entre 30 y 90 s del ingreso y los siguientes cada 60 s. La pérdida posible incluye además la espera hasta la confirmación |
| Se cae PostgreSQL o la red | Nada confirmado se pierde, y el que sale mientras tanto conserva su progreso, con la excepción del punto 6 |
| Se rompe el disco, o un error arruina los datos | Se puede volver al minuto anterior al daño |
| Después de cualquiera de las tres | El servidor vuelve solo, limpio, y deja anotado qué pasó |

**Afuera:** dos máquinas que se reemplazan solas, repartir la base en varias, y retomar un evento que estaba en curso.

**Sería un fracaso aunque funcione:** escribir en la base un estado roto por querer salvar un minuto de experiencia.

## Qué puede fallar

| Qué falla | Qué se pierde con el diseño de hoy | Estado |
|---|---|---|
| Se le corta la conexión a un jugador | Nada. El personaje queda 60 segundos en el mundo y se guarda | Decidido: [`reconexion.md`](reconexion.md) |
| Se apaga a propósito | Nada, si se le da tiempo a terminar | Decidido. Falta el tiempo límite |
| PostgreSQL se reinicia o se corta la red | Nada confirmado. Mientras tanto no hay operaciones con ítems ni zen | Decidido. Falta qué pasa con el que sale |
| Se cae `mu-world`: pánico, falta de memoria, alguien lo mata | Ítems y zen ya guardados: nada. Experiencia, posición, vida y maná desde el último guardado. Los eventos en curso | Falta |
| `mu-world` se cuelga sin caerse | Lo mismo, y nadie juega hasta que alguien lo note | Falta |
| Se corta la luz o se cae la máquina | Lo mismo que caerse el mundo y la base juntos. [PostgreSQL vuelve solo a un estado coherente](https://www.postgresql.org/docs/18/continuous-archiving.html) | Cubierto, con `fsync` prendido |
| Se rompe el disco, o un bug o un comando arruina los datos | Todo lo posterior al último respaldo | Falta: la etapa 6 solo dice «respaldos» |

## Cómo lo hacen los demás
Leído en el código, sin ejecutar ninguno. La comparación de intervalos y de comercio ya estaba en [`servidores/dataserver.md`](servidores/dataserver.md), sección 5; acá se agrega qué hace cada uno cuando se cae.

| | Guarda cada | Además, en el momento | Si el proceso se cae | Si la base no responde |
|---|---|---|---|---|
| **1.02i** | 10 min | Subir de nivel, comercio, salir | Nada. Tirar, levantar, comprar y mezclar no se guardaban: se duplica | Cambia al DataServer de repuesto; lo que iba en camino se pierde |
| **OpenMU** | 1 min (`om/…/PeriodicSaveProgressPlugInConfiguration.cs:16`) | Tirar, levantar, comercio, salir | Anota el error y no guarda (`om/src/Startup/Program.cs:329`). Un error en un paquete se anota y el servidor sigue (`om/…/RemotePlayer.cs:208`) | Cancela el tirar (`om/…/DropItemAction.cs:100`). Al salir, el progreso se pierde |
| **AzerothCore** | 15 min (`ac/…/worldserver.conf.dist:1888`) | Comercio, correo, subasta, misión entregada, salir. Opcional: botín raro, avance de misiones y logros, a los 2 segundos (`ac/…/worldserver.conf.dist:1907`) | No guarda. Un script lo reinicia | Reintenta 5 veces y se apaga, «para no corromper datos» (`ac/…/MySQLConnection.cpp:675`) |
| **TrinityCore** | 90 s en su archivo de ejemplo (`tc/…/worldserver.conf.dist:393`); 15 min si falta esa línea (`tc/…/World.cpp:718`) | Comercio, correo, subasta, salir | No guarda | Igual (`tc/…/MySQLConnection.cpp:569`) |
| **rAthena** | 5 min, repartidos entre los jugadores (`ra/conf/map_athena.conf:91`) | Comercio, tienda, baúl, correo, misiones, banco (`ra/conf/map_athena.conf:114`) | **Intenta guardar a todos** antes de morir (`ra/src/map/map.cpp:5124`) | [Reconexión configurable, por defecto sin límite](evidencia/etapa-3.md#cómo-responden-otros-servidores) |
| **Forgotten Server** | No tiene: una vez al día (`fs/data/scripts/globalevents/server_save.lua`) | Salir, mercado | Nada: se vuelve al último ingreso | Tres intentos al salir (`fs/src/player.cpp:1419`) |

**Lo que se repite**
- **Guardar más seguido es la respuesta habitual a las caídas.** La configuración de AzerothCore dice que sus guardados extra reducen el progreso perdido en una caída. La de rAthena avisa del costo: menos duplicados, más lag (`ra/conf/map_athena.conf:110`).
- **Solo rAthena intenta guardar al caerse.** Los demás prefieren perder minutos antes que escribir un estado a medio cambiar.
- **OpenMU admite el hueco:** si falla el guardado al salir, un comentario pendiente pide anotar los valores para poder restaurarlos (`om/src/GameServer/GameServer.cs:661`).
- **Un vigilante mata al servidor colgado.** TrinityCore a los 60 segundos (`tc/…/worldserver.conf.dist:494`); AzerothCore lo trae apagado (`ac/…/worldserver.conf.dist:1155`); [Minecraft](https://docs.papermc.io/paper/reference/server-properties), también a los 60.
- **Al apagar a pedido, todos echan y guardan a todos.** AzerothCore además espera a que su fila de escrituras se vacíe (`ac/…/DatabaseWorkerPool.cpp:108`).
- **Al arrancar, los de WoW marcan a todos como desconectados** (`ac/…/worldserver/Main.cpp:515`, `tc/…/worldserver/Main.cpp:688`).
- **Reinicio automático:** OpenMU, con la política `restart` de Docker (`om/deploy/distributed/docker-compose.yml:134`); AzerothCore, con un script que deja de insistir si falla seis veces seguidas en menos de 10 segundos (`ac/apps/startup-scripts/src/simple-restarter:70`).
- **Para deshacer errores,** AzerothCore puede conservar los ítems borrados o vendidos (apagado por defecto, `ac/…/worldserver.conf.dist:2861`) y guarda 30 días los personajes borrados (`:1984` del mismo archivo).
- **Ninguno trae respaldos automáticos** en lo que se leyó. AzerothCore muestra un `mysqldump` a mano (`ac/apps/docker/README.md:69`).

## Enfoques que se compararon

| | Enfoque | Gana | Cuesta |
|---|---|---|---|
| **A** | **La base tiene siempre lo valioso.** Ítems y zen en el momento, progreso periódico, y al caerse no se guarda nada | Cubre también un `kill -9` o un corte de luz, donde no corre ningún código. Nunca escribe un estado roto | Más escrituras. Con los valores por defecto se arriesgan hasta 90 s de experiencia en el primer tramo y 60 s en los siguientes, más la demora del guardado |
| B | **Guardar al morir,** como rAthena | Pierde menos experiencia en un pánico | No cubre las caídas sin aviso. Puede guardar un estado a medio cambiar |
| C | **Un diario propio en disco:** cada cambio se anota antes de aplicarlo y se repite al arrancar | No pierde ni la experiencia | Es un segundo sistema de durabilidad para escribir y probar, cuando PostgreSQL ya trae el suyo. Ninguno de los proyectos leídos lo hace |

**Queda el A:** lo propuso Claude y es lo que sale de las decisiones 1 y 2 del usuario. El B se descarta porque lo importante no puede depender de que el proceso llegue a correr algo al morir. El C, por la regla de no crear nada antes de necesitarlo.

## Cómo queda

### 1. Qué se guarda y cuándo

| Qué | Cuándo | ¿El jugador espera a la base? |
|---|---|---|
| Ítems y zen: comercio, mezcla, compra, baúl, tirar, levantar | En el momento, en una transacción | Sí (ya decidido) |
| Lo que cobra o entrega ítems o zen aunque no lo parezca: un reset, aprender una habilidad con su ítem, el premio de una misión | En el momento, en la misma transacción que el cobro | Sí: es la regla de los ítems (ya decidido en [`resets.md`](resets.md) y [`base-de-datos.md`](base-de-datos.md)) |
| Hitos sin ítems ni zen: subir de nivel, repartir puntos, avanzar una misión sin premio | En el momento | No: se pide y el juego sigue |
| Experiencia, posición, vida y maná | Por defecto se sortea el primer vencimiento de cada personaje entre 30 y 90 s del ingreso. Después vence cada 60 s. Solo se escriben los cambios | No |
| Todo lo pendiente | Al salir, al cambiar de subservidor y al apagar | Sí |

- Los hitos siguen la regla que ya se tomó para la pareja, el mando y el castillo: se guardan cuando cambian ([`errores-del-1.02i.md`](errores-del-1.02i.md), 7 y 8).
- Todo pasa por la fila única de cada personaje, en orden (ya decidido).
- Después de una caída puede quedar un ítem recién levantado sin la experiencia posterior al último guardado confirmado. No duplica nada.
- **Queda por clasificar** lo que se gana o se gasta de a poco contra el juego, como pociones, flechas, durabilidad y montos chicos de zen al matar un monstruo, reparar, viajar o morir. Para las etapas 3 y 4 se propone guardar en el momento lo que pasa de un jugador a otro, crea un ítem o le cambia el nivel o las opciones. Lo demás podría seguir el calendario del progreso, con el mismo riesgo de perder o recuperar cambios desde la última confirmación. Antes de un comercio se guarda lo pendiente de los dos, como ya se decidió.
- Con 3000 personajes que cambian en cada intervalo de 60 s se estiman unas 50 escrituras por segundo en promedio. Se midieron [la operación aislada](evidencia/etapa-3.md#prueba-del-sorteo-con-3000-personajes) y [el mundo completo](evidencia/etapa-3.md#espera-del-guardado-periódico-en-el-mundo-completo).

### 2. Apagado pedido
Ya decidido: cuenta regresiva, no entra nadie, se guarda lo pendiente y se borran las sesiones ([`subservidores.md`](subservidores.md)). Se agrega:

- `SIGTERM` y Ctrl+C en la línea de órdenes hacen lo mismo que el comando de la consola. `mu-login` ya los escucha (`crates/runtime/src/shutdown.rs`).
- **Orden fijo:** cortar la entrada, frenar los eventos, cancelar comercios y mezclas abiertos, guardar a todos, vaciar la fila de la base, borrar las sesiones.
- **Tiempo límite.** Si vence, la consola nombra a los personajes que quedaron sin guardar.
- El `stop_grace_period` del contenedor tiene que ser mayor que ese límite: al vencer, [Docker manda `SIGKILL`](https://docs.docker.com/compose/support-and-feedback/faq/). Los 10 segundos que hoy tiene `mu-login` en `compose.yaml` no se copian a `mu-world`.

### 3. Caída del proceso
- **No se guarda la memoria de un mundo que entró en pánico.** Puede estar a medio cambiar, y lo valioso ya está en la base.
- **Sí se termina lo que ya estaba pedido.** La tarea de la base corre aparte del hilo del mundo: vacía su fila, con tiempo límite, y recién entonces el proceso sale con error. Para eso no se compila con `panic = "abort"`.
- **Un pánico en el hilo del mundo o en la tarea de la base termina el proceso.** No pasa solo: en `tokio`, [el pánico de una tarea queda en su `JoinHandle` y las demás siguen](https://docs.rs/tokio/latest/tokio/runtime/enum.UnhandledPanic.html). Hay que mirarlo. El de la tarea de una conexión cierra solo esa conexión.
- Una transacción cortada por la caída no deja nada a medias: PostgreSQL la deshace entera.
- Se anota qué falló y dónde, y el proceso sale con un código distinto de cero.
- **Vuelve solo,** con `restart: unless-stopped`, como hoy `mu-login`. Esa política [reinicia con cualquier código de salida](https://docs.docker.com/engine/containers/start-containers-automatically/): para que el mundo quede apagado hay que frenarlo con `docker compose stop`.
- **Lo que esto no cubre:** un `kill -9`, quedarse sin memoria o un corte de luz. Ahí no corre nada, y por eso existe el punto 1.

### 4. Cuelgue
Un vigilante, en otro hilo, mira si el mundo dio una vuelta. Si pasa el tiempo límite sin ninguna, anota cuál fue el último mensaje atendido y termina el proceso por el mismo camino de la caída.

### 5. Arranque después de una caída
- Borrar las sesiones propias (ya decidido).
- **Borrar los ítems que la corrida anterior dejó en el piso** (decisión 6). Hoy un ítem en el piso es una fila sin dueño y sin mundo (`sql/schema_draft.sql:129`): con varios subservidores no se sabe de cuál era. La fila tiene que decir de qué mundo y de qué arranque es; `worlds.run_id` ya existe.
- El mundo aparece en la lista recién cuando terminó de limpiar.
- No hay operaciones que reconciliar: la memoria se perdió y lo que vale es la base.
- **Mientras el mundo caído no vuelve,** sus sesiones siguen en la base. Otro subservidor deja de respetarlas cuando él mismo vio esa fila sin renovarse durante todo el plazo, con su propia conexión a la base sana ese rato. El guardado atrasado de la sesión vieja no entra (ya decidido).
- **Una caída de la base no cuenta como un mundo muerto.** Frena a todos a la vez: ningún mundo tiene la base sana como para dar por muerto a otro. Cuando vuelve, cada mundo renueva su fila y guarda lo que tenía retenido antes de que se cumpla el plazo de otro.

### 6. Base caída
Ya decidido: se sigue jugando, sin operaciones de ítems ni zen.

**Reevaluado el 2026-12-21 (decisión 3).** El usuario había elegido seguir jugando «por ahora». Al cerrar la etapa 3 pidió usar la regla de OpenMU, los servidores populares de WoW y otros juegos afines. [No coinciden](evidencia/etapa-3.md#segunda-lectura-para-reevaluar-la-base-caída):

| Qué hacen sin base | Quiénes |
|---|---|
| Siguen abiertos y reintentan | OpenMU, rAthena por defecto, CMaNGOS, VMaNGOS y Forgotten Server |
| Reintentan unos 20 s y terminan el proceso | TrinityCore y AzerothCore. En rAthena es la otra opción |

**Queda seguir abierto, como hasta ahora.** Lo eligió el usuario el 2026-12-21, entre seguir abierto y apagarse como los dos de WoW; la recomendación era de Claude. Es lo que hace OpenMU y la mayoría de los leídos. Los dos de WoW se apagan «para evitar datos corruptos», según su mensaje de error. Sus escrituras no esperan respuesta, y sin base el juego avanzaría sobre cambios que no se guardaron: ese porqué es una inferencia. Acá lo que mueve ítems o zen espera la confirmación y se rechaza sin base, así que ese riesgo no está. Y apagarse es justo lo que pierde el progreso retenido.

Los tres datos que pedía la reevaluación salen de [un minuto sin base con 3000 personajes](evidencia/etapa-3.md#un-minuto-sin-base-con-3000-personajes), en `df951b8`:

- **Cuánto se junta:** un guardado pendiente por personaje, 3000 a los 60 s. La cantidad no crece con el corte; crece el progreso que cada uno representa.
- **Cuánto tarda en guardarse al volver:** 9,79 s y 15,42 s, en dos corridas.
- **Si alguien perdió algo:** ninguna de las 3000 posiciones finales.

**Lo que esta regla no cubre:** si el proceso muere durante el corte, se pierde el progreso desde que empezó el corte y no solo el último minuto. Hoy eso es la posición; desde la etapa 4 será experiencia. Por eso Claude propone mirarlo otra vez antes de abrir. La otra opción sigue siendo apagarse solo tras unos intentos.

Además de seguir abierto:

- **El que sale queda en memoria hasta que su guardado final esté confirmado,** y su sesión sigue ocupada. Así nadie carga una copia vieja.
- Lo pendiente de un personaje no se apila: queda un solo guardado, el más nuevo.
- Se reintenta el guardado con espera creciente y aviso en la consola. El mundo deja de admitir cuentas cuando pasan `registry.close_after_seconds` sin una renovación confirmada, incluso si la consulta sigue en curso. Quien intenta autenticarse recibe el aviso de base y el resultado 7. Si la consulta de autenticación falla antes, ya se informa el error.
- Para reabrir se exige una renovación del mismo arranque con la entrada cerrada. Se revisan las sesiones, incluso las que están en selección, y se guardan las posiciones pendientes que aún corresponden al mundo. Si otra sesión tomó el lugar o cambió la versión guardada, prevalece la base. El mundo desconecta al jugador, descarta la copia local y libera únicamente el token anterior. Aplica la misma regla en el guardado periódico. Al volver a entrar, el jugador recibe la posición de la base. Una salida pendiente o un cierre de sesión todavía en reintento impiden reabrir. Otro corte durante la verificación obliga a repetirla. El apagado impide reabrir.
- Mientras la entrada siga cerrada por recuperación, se rechazan los viajes que requieren iniciar un cobro de Zen. Un cobro que ya se inició se confirma o se reconcilia aunque la entrada se cierre.
- **El mundo no se apaga solo.** Apagarlo con la base caída pierde ese progreso: la consola lo advierte y pide confirmar. Al iniciar el apagado desde la terminal con `quit`, Ctrl+C en el prompt o `shutdown [segundos]`, se comprueba el acceso a la base. Si falla o hay un error de renovación vigente, se espera `confirm` antes de cerrar ingresos o iniciar la cuenta. Cualquier otra entrada cancela el pedido. Una cuenta regresiva aceptada sigue hasta el final si se pierde la base después. Las señales externas y la entrada por tubería conservan el apagado con tiempo límite.
- **La excepción:** un mundo que perdió la base mientras los demás la siguen viendo. Para ellos está muerto: pasado el plazo del punto 5, el jugador puede entrar a otro subservidor, y pierde lo que su mundo tenía retenido. Nunca ítems ni zen confirmados. Se propone aceptar esa pérdida a cambio de no dejar a nadie afuera.

### 7. Respaldos
Hay dos fallas distintas: perder el disco, y arruinar los datos con la base sana (un bug que duplica, un comando mal dado). La segunda solo se arregla volviendo a un minuto exacto.

| | Opción | Se pierde como mucho | Vuelve a un minuto exacto | Cuesta |
|---|---|---|---|---|
| A | `pg_dump` cada noche, copiado al destino elegido | 24 horas | No | Un comando programado |
| B | Copia base más [archivo continuo del registro de cambios](https://www.postgresql.org/docs/18/continuous-archiving.html) | Alrededor de un minuto, con [`archive_timeout`](https://www.postgresql.org/docs/18/runtime-config-wal.html) | Sí | Configurar una herramienta, espacio para el archivo y practicar la restauración |
| C | La B más una réplica en otra máquina | Segundos | Sí | Una segunda máquina prendida |

- **Decidido (4):** la A desde la primera vez que entre gente de verdad, aunque sea de prueba y en la etapa que sea; la B antes de abrir. La C queda afuera.
- **Dónde se copian se elige por configuración** (el usuario, 2026-12-16): interno, o en un proveedor. Sin una copia fuera del disco de la base, ninguna opción cubre el disco roto.
- `fsync` y `synchronous_commit` quedan prendidos, como vienen. Apagar `fsync` para ganar velocidad [puede corromper la base](https://www.postgresql.org/docs/18/wal-async-commit.html) si se cae la máquina.
- **Un respaldo que nunca se restauró no cuenta.** El primero de cada noche se restaura una vez en una base vacía. La etapa 6 se cierra restaurando uno en una máquina limpia, a un minuto elegido.
- La herramienta se elige en la etapa 6. Dato de hoy: el autor de [pgBackRest](https://pgbackrest.org/news.html) anunció en abril de 2026 que lo dejaba y en mayo que sigue, con patrocinadores.

#### Cuánto se conserva, con qué tope y si se comprime
El usuario pidió verlo en los otros proyectos antes de fijarlo.

**Lo que se encontró**
- **Ningún servidor de juego leído rota ni comprime respaldos de la base.** AzerothCore muestra un `mysqldump` a mano, sin comprimir (`ac/apps/docker/README.md:69`). OpenMU no trae nada en `deploy/`. El modelo sale de las herramientas de PostgreSQL.
- **Sí le ponen tope a lo que anotan en la base,** por antigüedad. AzerothCore y TrinityCore borran cada 10 minutos, de su tabla de registros, lo que pasó los 14 días (`ac/…/worldserver.conf.dist:629`, `tc/…/worldserver.conf.dist:486`).
- **O dejan elegir qué se anota.** rAthena anota todos los movimientos de ítems y permite filtrar por tipo, precio, cantidad, refinado o rareza (`ra/conf/log_athena.conf:74`); no se encontró que borre por antigüedad. AzerothCore, si se le prende el guardado de ítems borrados, guarda solo los de calidad y nivel altos, y no los borra nunca salvo que se le pongan días (`ac/…/worldserver.conf.dist:2898` y `:2913`).
- **`pg_dump` ya comprime.** Su formato propio (`-Fc`) [viene comprimido con gzip y acepta lz4 y zstd](https://www.postgresql.org/docs/18/app-pgdump.html). No hace falta zipear aparte.
- **Las herramientas de vuelta a un minuto traen la retención y la compresión.** pgBackRest, por ejemplo, [conserva por cantidad o por días, borra lo viejo recién después de una copia buena y comprime copias y registro de cambios](https://pgbackrest.org/configuration.html). Pide espacio para una copia más de las que se conservan.
- **Y dejan elegir el destino.** pgBackRest [copia a un disco propio, a otra máquina por SFTP, o a S3, Azure o Google Cloud](https://pgbackrest.org/configuration.html). Admite varios destinos a la vez y cifra antes de mandar.
- **El tope no puede ser «dejar de copiar».** Si el archivo del registro de cambios falla o se llena, los archivos se juntan en el disco de la base. Cuando ese se llena, [PostgreSQL se apaga](https://www.postgresql.org/docs/18/continuous-archiving.html) hasta que alguien libere espacio: no pierde nada confirmado, pero nadie juega.
- **Perder como mucho un minuto ocupa lugar.** Con `archive_timeout` en 60 segundos sale un archivo de 16 MB por minuto aunque casi no haya cambios: hasta unos 23 GB por día antes de comprimir. Lo que sobra de cada archivo [va en ceros](https://www.postgresql.org/docs/release/11.0/), para que comprima bien; cuánto queda no se midió.

**El usuario (2026-12-16): «usemos tu propuesta».** La propuesta es de Claude, y sus números no tienen otra base que su criterio.

| | Respaldo de cada noche (A) | Vuelta a un minuto (B) |
|---|---|---|
| Compresión | La de `pg_dump -Fc`, como viene | La de la herramienta, para las copias y para el registro de cambios |
| Se conserva | Los últimos 7 de cada noche y 4 de los domingos | Lo necesario para volver a cualquier minuto de los últimos 7 días |
| Se borra lo viejo | Recién cuando el nuevo terminó bien y se pudo leer | Lo hace la herramienta, después de una copia buena |
| Tope | Aviso cuando lo guardado pasa el 80 % del espacio del destino; en un proveedor, del tamaño que se le fije. Nunca se borra el último respaldo bueno para hacer lugar | Lo mismo, más un aviso si el archivado falla o se atrasa ([`pg_stat_archiver`](https://www.postgresql.org/docs/18/monitoring-stats.html)) |

- Nada de esto vive en `mu-world` ni en `mu-login`: es un comando programado al lado de la base.
- El respaldo de cada noche sigue cuando entre la B: es una segunda copia, en otro formato.

**Dónde se copian.** El usuario (2026-12-16): que se pueda elegir entre interno y algún proveedor. El detalle lo propone Claude:

- Se elige en la configuración del respaldo, y vale para la A y para la B. Cambiar de destino no toca el código.
- **Interno** es un disco o una máquina nuestra. Para cubrir el disco roto no puede ser el disco de la base.
- **Proveedor** es un servicio de almacenamiento de afuera. Cuál, no está elegido: se ve con la herramienta.
- Se puede empezar con uno y sumar el otro.
- `pg_dump` solo escribe archivos: para la A hace falta además algo que los suba al proveedor. Se elige cuando se arme.
- Un respaldo tiene los datos de los jugadores. Nunca va al repositorio, y a un proveedor va cifrado.
- Las claves del proveedor van en `.env`, como la contraseña de la base en `compose.yaml`.
- Lo que se conserva y el aviso de espacio valen igual en los dos. En un proveedor se paga por lo guardado: el tope también cuida el gasto.
- Los archivos de registro de los programas no son respaldos. Su rotación se decide con el registro, no acá.

### 8. Poder reparar a mano
Decidido (5): van los dos.

- **Historial de ítems:** una fila por movimiento (creado, comerciado, tirado, levantado, destruido), escrita en la misma transacción. Sirve para contestar un reclamo y para encontrar duplicados.
- **El historial necesita un tope,** porque crece con cada movimiento. Los dos caminos vistos están en el punto 7: borrar por antigüedad o anotar solo lo que vale. Claude propone borrar por antigüedad y anotar todo, porque un duplicado de algo barato también importa.
- **Cuántos días (2026-12-21).** El usuario pidió la regla de OpenMU, los servidores populares de WoW y otros juegos afines. [No hay una regla común](evidencia/etapa-3.md#cuánto-conservan-otros-servidores-el-historial-de-ítems). Los que anotan en la base los movimientos de ítems o de oro (rAthena, AzerothCore, VMaNGOS) no los borran: su código no trae ese borrado. OpenMU los escribe en su registro de texto y conserva los últimos 48 archivos. Donde sí se borra por antigüedad hay dos números: 14 días para el registro general (AzerothCore y TrinityCore) y 30 días para lo que se guarda por si hay que deshacer, que son los personajes borrados (los cuatro emuladores de WoW) y los ítems borrados (AzerothCore, como valor de ejemplo). En todos, 0 significa no borrar.
- **Quedan 30 días, configurables, con la opción de no borrar nunca.** Lo eligió el usuario el 2026-12-21, entre 30 días, 14 días y no borrar nunca; la recomendación era de Claude. Es el plazo de «por si hay que deshacer» de esos proyectos, y el que acá ya tienen los personajes borrados y su nombre reservado.
- **Lo que sigue lo propone Claude y no se eligió punto por punto.** Lo borraría `mu-login`, que ya purga los personajes al arrancar y cada 24 horas.
- **La procedencia queda fuera del borrado.** [`items.md`](items.md#procedencia-del-ejemplar) pide poder consultarla mientras el ejemplar exista. Si se conserva la entrada que lo creó o se guarda aparte, lo define el plan de la limpieza.
- **Los recibos siguen al historial.** `applied_operations` crece a la par: es [casi la mitad del espacio medido](evidencia/etapa-3.md#espacio-de-historial-y-recibos-en-una-tienda). Un recibo se borra cuando pasó el mismo plazo y ya no le queda ninguna entrada. Inferido del esquema, sin probar.
- **Cuánto ocupa:** medido el 2026-12-22 ([evidencia](evidencia/etapa-3.md#crecimiento-del-historial-con-piso-baúl-y-comercio)), una operación deja entre 737 bytes (tienda) y 1092 (comercio), con su recibo y los índices. A una operación por segundo sostenida, 30 días son entre 1,8 y 2,6 GiB. Es una cuenta con ese ritmo hipotético.
- **La limpieza la hace `mu-login`** al arrancar y cada 24 horas, en lotes con pausa, sin cambio de esquema: [plan](planes/2026-12-22-limpieza-del-historial.md). Conserva de un ítem vivo la entrada que lo creó y la última. Si leer esas entradas viejas llega a pesar, un índice por fecha es un cambio de esquema y se pregunta antes.
- **Borrado suave de personajes:** quedan un tiempo antes de borrarse del todo, como en los emuladores de WoW. Si el nombre queda reservado mientras tanto se decide con el borrado, en la etapa 2.

### 9. Números iniciales
Todos salen de la configuración. Los que dicen «propuesta» no tienen otra base que el criterio de Claude, y se ajustan con las pruebas de carga.

| Qué | Valor inicial | De dónde sale |
|---|---|---|
| Guardado periódico | 60 s. Para el primero se sortea entre medio intervalo y uno y medio (30–90 s) | [Elección del usuario del 2026-12-17, con el sorteo de WoW](evidencia/etapa-3.md#cuándo-guardar-la-posición) |
| Vigilante | 60 s sin una vuelta | TrinityCore |
| Límite del apagado | 60 s | Propuesta |
| `stop_grace_period` de `mu-world` | 90 s | Mayor que el límite del apagado |
| Vaciar la fila después de una caída | 15 s | Propuesta |
| Cerrar la entrada con la base caída | 30 s desde la última renovación confirmada, configurable por mundo | [Elección del usuario del 2026-12-17](evidencia/etapa-3.md#cómo-responden-otros-servidores) |
| Sesiones de un mundo que no renueva su fila | 120 s de observación con la conexión local sana | `presence.world_stale_seconds`, independiente del cierre de ingresos |
| Personaje borrado | 30 días | AzerothCore y TrinityCore |
| Historial de ítems y sus recibos | 30 días, o no borrar nunca | Elección del usuario (2026-12-21), entre 30 días, 14 días y no borrar. [No hay una regla común](evidencia/etapa-3.md#cuánto-conservan-otros-servidores-el-historial-de-ítems) |
| `archive_timeout` | 60 s | La documentación de PostgreSQL sugiere «un minuto, más o menos» |
| Respaldos de cada noche que se conservan | 7 diarios y 4 de los domingos | Propuesta de Claude, tomada por el usuario (2026-12-16) |
| Hasta cuándo se puede volver a un minuto exacto | 7 días | Lo mismo |
| Aviso de espacio en el destino de los respaldos | Al 80 % | Lo mismo |

### 10. Pruebas que tiene que pasar

| Etapa | Qué se hace | Qué tiene que pasar |
|---|---|---|
| 2 | `SIGTERM` con jugadores adentro | No queda ninguna sesión y el mundo figura cerrado en la lista |
| 2 | `kill -9` con jugadores adentro | El mundo vuelve solo, y cada uno puede entrar sin que lo frene su sesión vieja |
| 2 | El hilo del mundo deja de dar vueltas | Pasado el límite, el proceso termina con error y lo deja anotado |
| 3 | `SIGTERM` con jugadores caminando | Todos quedan guardados donde estaban |
| 3 | `kill -9` con jugadores caminando | Verificar la última copia confirmada antes y después del primer guardado. En el ejemplo, el primer vencimiento cae entre 30 y 90 s y los siguientes cada 60 s. Medir la demora de confirmación aparte |
| 3 | Se frena PostgreSQL y un jugador sale | No carga una copia vieja; cuando la base vuelve, aparece donde salió |
| 3 | `kill -9` en cada paso de un comercio, una mezcla, una compra, el baúl, tirar y levantar | Cada ítem está en un solo lugar, y la suma de ítems de personajes y baúles es la de antes, menos los confirmados en el piso. Al comparar el total de Zen, descontar el Zen confirmado en el piso y los cobros confirmados de cada operación. En un retiro del baúl se confirman juntos el movimiento y su comisión, o ninguno |
| 3 | Se reinicia PostgreSQL en medio de un comercio | Quedan los dos lados del comercio, o ninguno |
| 3 | Caída con ítems en el piso | Al arrancar no queda ninguno de esa corrida, y los de otro subservidor siguen |
| 6 | Restaurar el respaldo en una máquina limpia, a un minuto elegido | Los datos son los de ese minuto |

## En qué etapa entra cada cosa
Nada se programa antes de su etapa.

| Etapa | Qué entra |
|---|---|
| 2. Entrar y caminar | Lo que depende de que el proceso exista: apagado pedido, pánico, vigilante, reinicio y limpieza de sesiones. El borrado suave, con el borrado de personajes |
| 3. Ítems | Lo que depende del guardado, que el diseño pone en esta etapa: guardado periódico y base caída. Limpieza de los ítems en el piso, historial de ítems y las pruebas con `kill -9` |
| 4. Combate | Hitos de nivel, puntos y habilidades |
| 5. Sistemas y eventos | Resets y misiones. Qué pasa con la entrada ya cobrada de un evento si el mundo se cae: no se revisó en los otros proyectos |
| 6. Abrir | Respaldos con vuelta a un minuto, y el ensayo de restauración |
| Cuando entre gente a probar | El respaldo de cada noche, con lo que se conserva y el aviso de espacio, sea la etapa que sea |

## Decisiones
**El usuario (2026-12-16)** eligió en las seis la opción que proponía Claude. El orden de las opciones no significa nada.

| | Decisión | Opciones, con lo que gana y cuesta cada una | Decidió el usuario |
|---|---|---|---|
| 1 | Cuánta experiencia se puede perder en una caída | **1 minuto** (OpenMU): más escrituras. **5 minutos** (rAthena): menos escrituras. **10 minutos** (el original): casi gratis, pero el jugador lo nota | Hitos en el momento. Desde el 2026-12-17, primer vencimiento entre 30 y 90 s y luego cada 60 s por defecto. Se suma la demora de confirmación |
| 2 | Qué hace el mundo ante un pánico | **Caerse y reiniciar** (WoW): simple y seguro, pero se desconectan todos. **Guardar todo antes de morir** (rAthena): pierde menos experiencia, pero puede guardar un estado roto. **Anotar el error y seguir** (OpenMU): nadie más lo nota, pero el mundo sigue con un estado dudoso | Caerse y reiniciar |
| 3 | Qué se hace si la base sigue caída | **Seguir sin ítems hasta que vuelva** (diseño de hoy): un corte corto no se nota, pero se junta progreso sin guardar. **Apagarse solo** tras unos intentos (WoW): no se junta nada, pero un corte corto tira el mundo | Seguir, cerrar la entrada pasado un tiempo, y que apague el operador. Confirmado el 2026-12-21: había pedido la regla de los otros servidores, que no coinciden, y eligió seguir abierto (punto 6) |
| 4 | Respaldos | Las opciones A, B y C del punto 7 | A desde que entre gente; B antes de abrir. Se conserva lo que propuso Claude, con 7 días hacia atrás, y el destino se elige entre interno y un proveedor (punto 7) |
| 5 | Historial de ítems y borrado suave | **Sí:** un reclamo se puede comprobar y un duplicado se encuentra; cuesta una tabla, una columna y espacio. **No:** menos para mantener, y un reclamo queda en la palabra del jugador | Sí a los dos. Historial: 30 días, configurables (2026-12-21). Había pedido la regla de los otros servidores, que no tienen una común (punto 8) |
| 6 | Los ítems que estaban en el piso cuando el mundo se cae | **Se borran:** simple, pero pierde el ítem quien lo tiró segundos antes para dárselo a otro. **Vuelven al que los tiró:** nadie pierde, pero hay que guardar quién lo tiró y resolver qué pasa si no le entra, y lo que cayó de un monstruo no tiene a quién volver | Se borran |

**Falta elegir:** qué proveedor, si se usa uno. Se ve con la herramienta.

## Qué cambia en otros documentos
- **Diseño:** hecho. «Guardado» y «Conexiones» enlazan acá, y la etapa 6 nombra el ensayo de restauración.
- **`sql/schema_draft.sql`:** el ítem en el piso con su mundo y su arranque, el historial de ítems y el borrado suave. Son cambios de esquema: se preguntan antes, cada uno en su etapa.
- **`compose.yaml`:** el `stop_grace_period` de `mu-world`, cuando exista.
- **[`differences.md`](../differences.md)** debe registrar el cambio del período de 10 minutos del 1.02i al calendario elegido y el guardado de hitos, cada uno con su prueba cuando se programe.

## Qué se verificó y qué no
- **Leído en el código:** OpenMU `7dd03ea`, AzerothCore `557c5d4`, TrinityCore `d5316bc`, rAthena `1c33058` y Forgotten Server `2beaf08`. No se ejecutó ninguno ni se provocó una caída.
- **Leído en parte:** de TrinityCore, `src` y `contrib`; de rAthena, `src`, `conf` y `doc`. «No trae respaldos» y «no trae reinicio» valen para esas carpetas.
- **Solo documentación:** PostgreSQL, pgBackRest, Docker, `tokio` y Paper (Minecraft), en sus sitios o vía Context7. De CMaNGOS, solo su archivo de configuración, sin fijar versión: guarda cada 15 minutos.
- **Respaldos:** no se hizo ninguno ni se midió ningún tamaño. Los 23 GB por día son una cuenta. Que rAthena no borra sus tablas de registro sale de no encontrarlo en `src`.
- **Tomado de nuestros documentos, sin releer el desensamblado:** lo del 1.02i, de [`servidores/dataserver.md`](servidores/dataserver.md).
- **Deducido, sin probar:** la cuenta de 50 escrituras por segundo, y que 10 segundos no alcancen para apagar un mundo lleno.
- **Sin medir:** ninguno de los números propuestos del punto 9.
- **Releído el 2026-12-21, para las decisiones 3 y 5:** OpenMU `45f0e43`, AzerothCore `79f6c35`, TrinityCore `0019b10`, CMaNGOS `3d7766e`, VMaNGOS `6ac8a74`, rAthena `1c33058`, Forgotten Server `2beaf08` y L2J Server `abfde04`. Solo las partes citadas en la [evidencia](evidencia/etapa-3.md#cuánto-conservan-otros-servidores-el-historial-de-ítems), sin ejecutar ninguno. «No lo borra» sale de no encontrar el borrado en su código. De L2J no se revisó qué hace sin base.
