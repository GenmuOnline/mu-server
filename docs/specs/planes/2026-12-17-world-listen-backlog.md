# Plan de la cola de conexiones de cada mundo

[Diseño aprobado](../2026-12-17-world-listen-backlog.md). El cambio se limita a `mu-world`, su configuración de ejemplo y su prueba de carga.

- [x] Probar el valor por omisión, la elección por servidor y los valores fuera de rango antes de añadir `limits.listen_backlog`.
- [x] Probar la escucha local por IPv4 e IPv6 y el rechazo de un puerto ocupado. Abrir el puerto con `TcpSocket` y aplicar el valor solicitado.
- [x] Probar los fallos antes y después del saludo. Medir por separado la conexión TCP y el saludo sin cambiar el plazo de la ráfaga.
- [x] Comprobar el formato, Clippy, las pruebas de `mu-world` con ofuscación y las pruebas de carga pequeñas en loopback.
- [x] Verificar por separado `cargo test --locked -p mu-world --no-default-features` para que la compilación con ofuscación no reemplace el ejecutable durante las pruebas de proceso.

## Verificación local

En Linux, `strace` sobre las pruebas de proceso mostró llamadas correctas a `listen` con 17 en IPv4 e IPv6 y con 1024 al omitir el ajuste. El sistema tenía `net.core.somaxconn = 4096`. La traza confirma el argumento solicitado. La cola efectiva y el comportamiento en Windows quedan sin medir.

Las dos pruebas pequeñas de carga completaron seis entradas cada una. Ambas informaron seis muestras por intervalo. Un cierre previo al saludo dejó solo la muestra TCP y un rechazo del ingreso conservó también la del saludo. El saludo con versión `10208` se contó como fallo de saludo y quedó fuera de las muestras de latencia de esa fase.

La ejecución de `mu-world` sin ofuscación completó 240 pruebas con su propia base de PostgreSQL. Ejecutar las variantes por separado evita compartir binarios o bases de las pruebas SQLx.
