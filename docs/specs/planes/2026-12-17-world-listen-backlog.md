# Plan de la cola de conexiones de cada mundo

La [propuesta de diseño](../2026-12-17-world-listen-backlog.md) se aprueba al integrar esta PR. El cambio se limita a `mu-world`, su configuración de ejemplo y su prueba de carga.

- [x] Probar el valor por omisión, la elección por servidor y los valores fuera de rango antes de añadir `limits.listen_backlog`.
- [x] Probar la escucha local por IPv4 e IPv6 y el rechazo de un puerto ocupado. Abrir el puerto con `TcpSocket` y aplicar el valor solicitado.
- [x] Probar los fallos antes y después del saludo. Medir por separado la conexión TCP y el saludo sin cambiar el plazo de la ráfaga.
- [x] Comprobar `requested_backlog` en el registro de arranque. Si el sistema no admite IPv6, informar de la omisión de ese caso y mantener la prueba de IPv4.
- [x] Distinguir una conexión rechazada de un saludo que agota el plazo y comprobar qué muestras conserva cada caso. Recibir el ingreso completo antes de simular su rechazo.
- [x] Comprobar el formato, Clippy, las pruebas de `mu-world` con ofuscación y las pruebas de carga pequeñas en loopback.
- [x] Verificar por separado `cargo test --locked -p mu-world --no-default-features` para que la compilación con ofuscación no reemplace el ejecutable durante las pruebas de proceso.

## Verificación local

En Linux, `strace` sobre las pruebas de proceso mostró llamadas correctas a `listen` con 17 en IPv4 e IPv6 y con 1024 al omitir el ajuste. El sistema tenía `net.core.somaxconn = 4096`. La traza confirma el argumento solicitado. La cola efectiva y el comportamiento en Windows quedan sin medir.

El registro de arranque mostró `requested_backlog=17` en ambas familias. Al simular `EAFNOSUPPORT` con `strace` al crear el socket de prueba de `::1`, la prueba mantuvo el saludo por IPv4 e informó que omitía el de IPv6.

Las dos pruebas pequeñas de carga completaron seis entradas cada una. Ambas informaron seis muestras por intervalo. Un cierre previo al saludo dejó solo la muestra TCP y un rechazo del ingreso conservó también la del saludo. El saludo con versión `10208` se contó como fallo de saludo y quedó fuera de las muestras de latencia de esa fase.

Una conexión rechazada dejó ambos intervalos sin muestras. Si la conexión se estableció y el saludo agotó su plazo, el generador informó `Deadline(Greeting)` y conservó solo la muestra TCP.

La ejecución de `mu-world` sin ofuscación completó 240 pruebas con su propia base de PostgreSQL. Ejecutar las variantes por separado evita compartir binarios o bases de las pruebas SQLx.
