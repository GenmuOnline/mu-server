# Prueba de carga (descartable)

2026-12-15. Un servidor mínimo con la arquitectura del diseño y miles de clientes que dan un paso cada 400 ms. No es código del servidor: sirve para elegir.

**Límites:** solo caminar; sin monstruos, combate, cifrado ni base. Servidor y clientes en la misma máquina (8 núcleos). Una corrida por caso. Los números comparan opciones; no prometen una capacidad.

| Caso | Técnica | Respuesta, 99% | Hilo del mundo | Resultado |
|---|---|---|---|---|
| 800 en 10 mapas | simple | 0,9 ms | 4% | bien |
| 800 en 1 mapa | simple | 4,4 ms | 27% | bien |
| 800 en 1 mapa | grilla | 3,5 ms | 20% | bien |
| 800 en 1 mapa | grilla + juntar si hay espera | 2,7 ms | 20% | bien |
| 800 en 1 mapa | juntar siempre 10 ms | 13,3 ms | 17% | bien, más lento |
| 3000 en 20 mapas | simple | 3,9 ms | 30% | bien |
| 3000 en 20 mapas | 4 hilos, uno por grupo de mapas | 4,5 ms | 11% cada uno | bien. Responde parecido y queda más margen por hilo |
| 3000 en 1 mapa | simple | — | — | **echó a todos** |
| 3000 en 1 mapa | solo grilla | — | — | **echó a todos** |
| 3000 en 1 mapa | solo juntar | — | — | **echó a 2985** |
| 3000 en 1 mapa | grilla + juntar 10 ms | 19,5 ms | 73% | bien |
| 3000 en 1 mapa | grilla + juntar si hay espera | 20,8 ms | 96% | bien, al límite |
| 5000 en 30 mapas | grilla + juntar 10 ms | 17,2 ms | 49% | bien |

20 clientes que no leen, entre 800: el servidor los echó, y los otros 780 siguieron en 4,7 ms.

Para repetirla: `cargo build --release`, después `spike s <threads> <simple|grid> <seconds>` y `spike c <clients> <maps> <side> <stuck> <seconds>`. `TICK=10` junta cada 10 ms; `AUTO=1`, solo si hay espera.

## Carga de combate con el servidor real

El ejecutable de pruebas `load` de `mu-world` usa Linux, las funciones por
defecto de Cargo y PostgreSQL descartable local. Los clientes se conectan al
proceso real en una dirección de loopback. El banco siembra cuentas,
personajes y una población sintética. El caso de dos lectores comprueba daños,
bajas y propuestas de XP con el mismo transporte y la misma instrumentación
que usa la carga grande.

| Selector exacto | Escenario |
| --- | --- |
| `combat::two_readers_fight_synthetic_monsters_and_report_world_turns` | Dos lectores contra monstruos |
| `combat::pve_800_in_lorencia` | 800 lectores contra monstruos en Lorencia |
| `combat::pve_3000_across_lorencia_and_noria` | 1.500 en Lorencia y 1.500 en Noria, en el mismo proceso |
| `combat::pve_3000_in_lorencia` | 3.000 contra monstruos en Lorencia |
| `combat::pvp_800_in_lorencia` | 400 parejas en Lorencia, fuera de zona segura |
| `combat::dense_monsters_with_and_without_an_observer` | 4.000 monstruos móviles, con cero y con un observador inmóvil en dos arranques |

Los lectores envían el keepalive del banco de movimiento durante el ingreso.
Los combatientes atacan una vez por segundo, en fases escalonadas y sin
acumular despachos atrasados. Atacan al blanco de su puesto y lo recuperan a
partir de su reaparición. En PvE los monstruos del puesto responden al
combatiente sin abandonar su celda. PvP usa personajes de nivel 6 y un fixture pensado
para mantenerlos peleando durante la ventana. El par de observadores publica
la misma población y mide cuántos monstruos distintos vio circular el lector.
Los casos grandes tienen una ventana de 32 segundos después del ingreso.

### Ejecución desde el repositorio

En Linux, exportar `DATABASE_URL` con la conexión al PostgreSQL local
descartable. El banco de combate comprueba el destino antes de que SQLx cree
la base de cada caso. Desde la raíz del repositorio, el caso pequeño se
ejecuta en la suite ordinaria y también se puede seleccionar así.

```sh
cargo test --locked -p mu-world --test load \
  combat::two_readers_fight_synthetic_monsters_and_report_world_turns -- --exact
```

Para medir, compilar fuera de la ventana y usar como `LOAD_BIN` la ruta del
ejecutable `load` que imprimió Cargo. Reservar el laboratorio durante cada
corrida y ejecutar un selector por llamada.

```sh
cargo test --release --locked -p mu-world --test load --no-run
"$LOAD_BIN" combat::pve_800_in_lorencia --ignored --exact --nocapture
```

### Cola compartida del host de laboratorio

El host de la etapa 4 provee `/tmp/opencode/mu-stage-4/env.sh` y define
`compilar`, `compilar_largo` y `exclusivo`. Aplicar esas órdenes en ese host
para coordinar con los demás trabajos. `exclusivo` reserva todos los cupos
de la cola mientras ejecuta el binario ya compilado.

```sh
. /tmp/opencode/mu-stage-4/env.sh
compilar_largo cargo test --release --locked -p mu-world --test load --no-run
compilar "$LOAD_BIN" combat::two_readers_fight_synthetic_monsters_and_report_world_turns --exact
exclusivo "$LOAD_BIN" combat::pve_800_in_lorencia --ignored --exact --nocapture
```

### Registro de cada corrida

La ventana comienza después de la siembra y del ingreso de los lectores.
Registrar SHA, versión de PostgreSQL, CPU, afinidad y cuota efectiva, RAM,
límite de descriptores y actividad de CPU y disco con sus tiempos de
muestreo. Comprobar también la actividad ajena a la cola de compilación.

La suma de categorías de ataque coincide con lo programado. El informe
distingue los turnos sin lector al inicio, los perdidos por despacho, los
intentos sin blanco, los fallos de envío, los vencimientos de envío, los
turnos posteriores a detectar una desconexión y los envíos confirmados por
la escritura del cliente. Los resueltos son avisos observados dentro de la
ventana de ataques. Para contar los motivos de cierre del servidor se
espera el apagado y se lee el registro vaciado. La marca temporal de cada
cierre lo ubica antes, dentro o después de esa misma ventana, con el inicio
incluido y el fin excluido.

El muestreo por vuelta mide p50, p95, p99 y máximo de duración y de separación
entre finales de vuelta, uso de un núcleo por `mu-simulation`, pico
muestreado de memoria residente y estadísticas de XP. Los máximos de cola y
pendientes se observan al terminar una vuelta. Las propuestas cuentan respuestas de la
fórmula recibidas a tiempo. Repetir la matriz de combate con la tarea 35
integrada y registrar el perfil efectivo. El objetivo de aceptación queda
abierto en el plan de la etapa.
