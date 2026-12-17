# Cola de conexiones de cada mundo

**Propuesta de diseño.** Se aprueba al integrar la PR que incluye este documento y su [plan de implementación](planes/2026-12-17-world-listen-backlog.md).

En las [ráfagas de 500 clientes](evidencia/etapa-2.md#ráfaga-de-500) hubo clientes que completaron la conexión TCP y agotaron el plazo esperando el saludo. En Linux, la llamada anterior pedía una cola de 128 conexiones pendientes de aceptación.

En una comparación local posterior se registraron 73 vencimientos en el saludo al sumar tres ráfagas de 500 con una cola de 128. Con 1024 no se registró ninguno en otras tres ráfagas. La comparación orienta el valor inicial. La capacidad en producción y la causa de cada vencimiento siguen sin comprobarse.

Cada `mu-world` solicita al sistema el tamaño de cola indicado en `[limits]` mediante `listen_backlog`. El ejemplo y los archivos que omiten la opción usan 1024. Al arrancar se exige un entero entre 1 y 2.147.483.647 para que el valor quepa en el argumento de `listen`. El registro de arranque indica el valor solicitado en `requested_backlog`. El sistema puede reducir la cola efectiva. En Linux la limita `net.core.somaxconn`.

Se conserva la escucha IPv4 o IPv6 según `client.listen` y la reutilización de dirección de Unix. En Windows se deja desactivada esa opción para evitar ocupar un puerto que ya está en uso. Se mantienen los cupos de admisión, los límites por dirección, los plazos y los paquetes del juego.

El generador de carga informa la cantidad de muestras, la mediana, el p99 y el máximo de dos intervalos del cliente. El primero va desde el inicio de la conexión hasta que se establece TCP. El segundo va desde ese momento hasta validar el saludo `F1 00` con la versión esperada `10209`. Cada intervalo completado cuenta incluso si falla una fase posterior. Los fallos de conexión y saludo se distinguen y cada vencimiento indica la fase. Las medidas de ingreso cifrado y de entrada hasta el inventario conservan su población anterior.
