# Plan de la cola de conexiones de cada mundo

[Diseño aprobado](../2026-12-17-world-listen-backlog.md). El cambio se limita a `mu-world`, su configuración de ejemplo y su prueba de carga.

- [ ] Probar el valor por omisión, la elección por servidor y los valores fuera de rango antes de añadir `limits.listen_backlog`.
- [ ] Probar la escucha local por IPv4 e IPv6 y el rechazo de un puerto ocupado. Abrir el puerto con `TcpSocket` y aplicar el valor solicitado.
- [ ] Probar los fallos antes y después del saludo. Medir por separado la conexión TCP y el saludo sin cambiar el plazo de la ráfaga.
- [ ] Comprobar el formato, Clippy, las pruebas de `mu-world` con y sin ofuscación y las pruebas de carga pequeñas en loopback.
