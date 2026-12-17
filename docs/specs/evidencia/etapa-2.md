# Etapa 2 · Ingreso y caminata

**17 de diciembre de 2026.** Prueba automática del binario real de `mu-world` con clientes sintéticos. El caso de 800 conservó a los 780 lectores. Con 3000 entraron todos y durante la caminata se desconectaron 2680 de los 2980 lectores. Estas corridas no establecen una capacidad por mundo. La [prueba manual con dos clientes originales en Windows](etapa-2-windows.md) sigue pendiente.

## Repetición

Ejecutá en Linux con `/proc`, al menos 4096 descriptores por proceso y PostgreSQL 18 local de pruebas. Definí `DATABASE_URL` según el [README](../../../README.md#try-it). SQLx crea una base independiente por prueba. Cada caso levanta su propio proceso en una dirección de loopback y elimina el directorio temporal al terminar. El binario de pruebas exige la característica predeterminada de ofuscación. Los casos se ejecutan de a uno.

```sh
ulimit -n
cargo test -p mu-world --locked --release --test load smoke -- --ignored --nocapture --test-threads=1
for caso in encrypted_500_simultaneous_entries encrypted_800_in_lorencia encrypted_3000_in_lorencia encrypted_3000_one_message_per_turn
do
    cargo test -p mu-world --locked --release --test load "$caso" -- --ignored --exact --nocapture --test-threads=1
done
```

Las pruebas pequeñas verifican los intercambios. Los casos grandes son mediciones sin una meta de capacidad. Hay que leer cuántos ingresaron, los pasos, los ecos ausentes y los cierres aunque el ejecutor informe `ok`.

## Método

- Linux 6.18.64 x86-64, AMD EPYC 9V74, cinco CPU visibles, cuota conjunta de cuatro CPU y 32 GiB de memoria, 16.384 descriptores. Compilación `release` con Rust 1.97.1. Servidor, generador y PostgreSQL comparten máquina. El servidor corre con la entrada por cañería y el panel cerrado. Los datos son de una corrida por escenario salvo las repeticiones indicadas.
- Cuentas de prueba con Argon2id. Se comprueban saludo, ingreso C3, selección, entrada C3 e inventario C4. La capa de ofuscación está activa. Se fijan `max_players`, `connections` y `connections_per_address` en 820 para la prueba de 800, en 3020 para la de 3000 y en 500 para la ráfaga. Las caminatas reservan así lugar para las 20 conexiones con encabezado inválido. Se conservan los cuatro verificadores de contraseña del ejemplo. El registro se pone en `debug` para contar los cierres.
- En cada caminata ingresan hasta 32 a la vez. Se distribuyen por parejas de celdas transitables en una zona de 100 × 100 de Lorencia. Entre ellos hay 20 en el centro que dejan de leer al empezar a caminar. Se pide al sistema un búfer de recepción de 4096 bytes para esos 20. Se abren otras 20 conexiones, cada una con un solo encabezado inválido.
- Se programan 80 pasos por cliente en 32 s, uno cada 400 ms y con desfases iniciales de hasta 399 ms. Los pedidos usan C1 con código remapeado A3. Cada lector busca su respuesta D3 por identificador, destino y rumbo durante un máximo de 3 s, incluido el drenaje final. El tiempo se mide desde el envío. Si el generador se atrasa puede enviar menos pasos de los previstos.
- Los percentiles se calculan por rango sobre las respuestas correlacionadas. Los pedidos sin eco no entran en el percentil. La CPU es el cambio de `schedstat` del hilo `mu-simulation` dividido por la duración del intervalo. El pico de RSS de `mu-world` se muestrea cada 250 ms y excluye PostgreSQL y los clientes. Los motivos de cierre se cuentan en el registro antes de que termine el drenaje de los clientes.

## Caminata en un mapa

| Jugadores | Lectores | Pasos previstos de lectores | Enviados | Ecos válidos | Sin eco válido | Lectores desconectados |
|---|---:|---:|---:|---:|---:|---:|
| 800 | 780 | 62.400 | 62.197 | 62.197 | 0 | 0 |
| 3000 | 2980 | 238.400 | 227.353 | 13.457 | 213.896 | 2680 |

| Jugadores | p50 de los ecos | p99 de los ecos | CPU de un núcleo | Pico de RSS | p99 del ingreso C3 | p99 hasta el inventario |
|---|---:|---:|---:|---:|---:|---:|
| 800 | 43,21 ms | 134,15 ms | 21,40 % | 183.208 KiB | 789,93 ms | 824,09 ms |
| 3000 | 1317,55 ms | 2945,93 ms | 73,85 % | 407.404 KiB | 604,82 ms | 970,03 ms |

En ambos casos se cerraron las 20 conexiones con encabezado inválido. Los 20 que dejaron de leer enviaron 1597 y 1555 pasos respectivamente. Detectaron 0 y 14 cortes al escribir. No hay evidencia de expulsión de todos los lectores lentos. Con 3000, el p99 solo describe el 5,92 % de los pedidos enviados que se pudieron correlacionar. El registro muestra 2694 cierres `ended`. Este motivo por sí solo no identifica qué cerró cada conexión.

## Ráfaga de 500

Se liberan 500 clientes desde una barrera. El plazo del generador es de 35 s por cliente desde que empieza a conectar. La columna de ingreso mide desde el envío del C3 hasta su resultado. El total por cliente incluye conexión, saludo, ingreso, selección e inventario. Ambas columnas se calculan sobre los que llegaron al inventario.

| Corrida | Completaron | Fuera de plazo | p99 ingreso | p99 total por cliente | Duración del grupo | CPU del hilo | Pico de RSS |
|---|---:|---:|---:|---:|---:|---:|---:|
| Inicial | 348 | 152 | 5956,23 ms | 6083,89 ms | 35,01 s | 3,55 % | 142.080 KiB |
| Diagnóstico con otras pruebas en ejecución | 454 | 46 | 11.041,57 ms | 11.223,77 ms | 35,07 s | 0,86 % | 150.396 KiB |
| Repetición con fases | 352 | 148 | 4988,06 ms | 5096,14 ms | 35,02 s | 3,63 % | 140.100 KiB |

La primera corrida no registraba la fase del vencimiento. Tras agregarla, los 46 vencimientos de la segunda fueron al esperar el saludo. En esa repetición hubo 454 consultas de cuenta y 454 altas de sesión. En la tercera, los 148 vencimientos también fueron al esperar el saludo. En ninguno de esos dos grupos de vencimientos se llegó a enviar el ingreso C3. No se determinó por qué faltó el saludo. La actividad de fondo varió entre corridas y no permite atribuir la diferencia en tiempos a un único factor.

## Comparación y límites

El [prototipo del 15 de diciembre](prueba-de-carga/LEEME.md) midió 4,7 ms de p99 con 780 lectores y 20 clientes lentos. En un solo mapa con grilla y agrupación al haber espera dio 2,7 ms y 20 % con 800, y 20,8 ms y 96 % con 3000. Con agrupación de 10 ms dio 19,5 ms y 73 % con 3000. Usaba ocho núcleos, otro terreno, sin cifrado ni PostgreSQL. Medía el tiempo ocupado en los manejadores. Esta medición usa el tiempo de CPU de un hilo, turnos de 50 ms y el cliente de carga en la misma máquina. Los números orientan la comparación y no aíslan el costo del cifrado.

| Límite configurable | Decisión sobre el ejemplo | Evidencia |
|---|---|---|
| `outbox_bytes` | Conservar 65.536 bytes | No se registró un cierre por cola de salida llena. La prueba de 32 s no demuestra que se agoten los búferes del sistema. |
| `messages_per_player_per_turn` | Conservar 20 | Reducirlo a 1 no recuperó la caminata de 3000. Hubo menos ecos y más cortes en esa corrida. |
| `requests_per_second` | Conservar 50 | Los clientes piden unos 2,5 pasos por segundo. No aparecen cierres por exceso de pedidos. La prueba no determina el mínimo seguro para otros comandos. |

Con un mensaje por jugador y vuelta ingresaron 3000. Los lectores enviaron 214.368 pasos, recibieron 11.662 ecos dentro de la ventana y se desconectaron los 2980. El p99 condicionado fue 2964,62 ms. El hilo consumió el 58,60 % de un núcleo y el pico de RSS fue 408.688 KiB. El registro mostró 2999 cierres `ended` y 20 por paquete inválido. La repetición coincidió parcialmente con las pruebas del proyecto. Un solo par de corridas con carga de fondo diferente no permite cuantificar el efecto de cambiar el límite.

No se modificaron los topes de los servidores. Antes de dimensionar un mundo de 3000 conviene separar el generador del servidor y distinguir en el registro la saturación de la cola de caminatas de los demás cierres `ended`. El máximo de caminatas pendientes por jugador es otro ajuste independiente.
