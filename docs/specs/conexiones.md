# Conexiones: del ConnectServer viejo a `mu-login`

Pedido del 2026-12-15: el ConnectServer es hijo de su época; ver cómo manejan las conexiones OpenMU, TrinityCore y AzerothCore, y modernizarlo.

**Del viejo se toma el contrato (los bytes y cuándo salen). De cómo está hecho, nada.**

Fuentes: la reconstrucción del ConnectServer en la rama `connectserver/reconstruction` (9 análisis por módulo, revisados por dos modelos, y pruebas en vivo del 2026-10-15), y el código de los tres proyectos, leído el 2026-12-15 (AzerothCore `557c5d4`, TrinityCore
`e9ad13b`, OpenMU `7dd03ea`).

## Qué tiene mal el viejo

| Práctica | Qué provoca | Prueba |
|---|---|---|
| Cada vez que el servidor cierra una conexión con una lectura pendiente, muere un hilo de trabajo | En la máquina virtual de hoy, **con dos cierres acepta clientes pero ya no les contesta** | en vivo, 1b |
| Los avisos por UDP se acumulan como si fueran un flujo | **Un solo aviso mal formado** deja la lista vacía hasta reiniciar | en vivo, 5c |
| Órdenes de administración sin clave, por el mismo puerto que los jugadores (`10` recarga la lista, `11` vuelca la tabla interna) | Cualquiera que se conecte puede usarlas | M5 §2 |
| A quien llega con otra versión le manda usuario y contraseña del FTP, apenas disfrazados | Quien se conecte los obtiene | M5 §6.3, en vivo |
| El UDP no mira quién avisa | Cualquiera puede prender o apagar mundos | M5 §2 |
| Lugar fijo para 10.000 clientes de 24 KB | 247 MB reservados, aunque no haya nadie | M1 §3 |
| Un candado único para todos los envíos | Todos esperan a todos | M1 §2.21 |
| Los lugares se reusan sin número de uso | Una respuesta atrasada puede cerrar a otro cliente | M1 §5.3 |
| La lista vacía se manda como un envío de 0 bytes | El cliente queda desconectado, por accidente | en vivo, 1 |

## Cómo lo resuelven los otros, y qué tomamos

| Tema | AzerothCore / TrinityCore | OpenMU | `mu-login` |
|---|---|---|---|
| **Aceptar** | Asíncrono; si falla uno, sigue aceptando. Reparte entre hilos de red por cantidad | Asíncrono | Una tarea por conexión; tokio las reparte solo. Un error espera 100 ms y sigue |
| **Antes de leer nada** | TrinityCore encadena pasos: primero mira si la dirección está bloqueada | Tope total y por dirección, antes de crear la conexión | Los dos topes, antes del saludo. Los bloqueos, con las cuentas |
| **Cortar paquetes** | Cada mensaje tiene un tamaño esperado | Mira el largo sin copiar; si es 0, corta | Largo mirado antes de esperar el resto, con tope de 64 bytes |
| **Qué se atiende** | Tabla: mensaje, estado en que vale, tamaño y función. Fuera de estado, cierra | Tabla por código; lo desconocido, según configuración | Tabla. Lo desconocido se ignora, porque el cliente 1.02 manda `A9` acá, pero cuenta para el límite |
| **Tiempo para presentarse** | 60 s en el login, 30 en el mundo | Un tiempo de inactividad | 30 s para el primer pedido; después, 3 minutos, como el viejo |
| **Abuso** | Tope de mensajes y bytes en espera; política por mensaje | Cuántas veces puede pedir la lista cada conexión | Pedidos por segundo |
| **La lista** | Se arma por pedido, desde la base | Ya serializada y guardada hasta que cambia | Se arma en cada pedido desde el directorio, que se publica entero al recargar y se lee sin esperar a nadie |
| **Cliente que no lee** | Tope de bytes sin enviar, y se cierra | — | Tiempo máximo por escritura, y se cierra |
| **Cerrar** | Termina de mandar y después cierra | Espera el cierre | Igual que AzerothCore, con el motivo contado |
| **Apagar** | Deja de aceptar, para los hilos y los espera | Para la escucha | Deja de aceptar, avisa a todas las tareas y las espera, con un tope de 5 s |

**Lo que no copiamos de ellos**
- AzerothCore revisa todas las conexiones cada milisegundo, haya o no algo que hacer. Las tareas de tokio se despiertan solas.
- OpenMU, cuando un paquete es demasiado grande, desconecta pero sigue procesándolo (`Client.cs`, `OnPacketReceivedAsync`). Acá, cerrar corta ahí mismo.
- OpenMU usa un temporizador por cliente que se queda esperando al desconectar. Acá el tiempo es parte de la propia tarea.
- AzerothCore acepta la dirección real detrás de un intermediario (protocolo PROXY). Sirve si algún día hay uno adelante; hoy no.

## Qué se conserva del viejo, porque lo ve el cliente
El saludo, la lista, la dirección y los 3 minutos de silencio.

El 2026-12-16, al dejar el GameServer viejo, se fueron «ocupado», los 10 segundos para apagar un mundo y el cierre cuando no hay mundos prendidos: ahora el cliente ve la lista con los mundos cerrados. Las diferencias, con su prueba, están en [`docs/differences.md`](../differences.md).
