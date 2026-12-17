# Etapa 2 · Distribución del movimiento

En la prueba de Lorencia la simulación prepara el mismo movimiento D3 para cada vecino y despierta al escritor de cada conexión muchas veces en un turno. Un pedido que encuentra agotados los cupos de caminata cierra la conexión y hoy queda registrado como `ended`.

## Propuesta de este PR

- El jugador recibe el D3 con el índice de su conexión actual. Los vecinos ven el índice del personaje en el mundo, incluso si cambió de conexión. Se pueden reutilizar los bytes lógicos de movimientos idénticos. Cada conexión conserva su propio cifrado y su orden de paquetes, incluidas las apariciones y desapariciones.
- El hilo del mundo agrupa la salida de cada conexión durante el turno. Publica los lotes antes de marcarlo como terminado. El presupuesto de salida por conexión sigue siendo `outbox_bytes` y abarca los bytes pendientes hasta que termina la escritura. El exceso cierra solo esa conexión. Los ingresos, salidas y reconexiones entre turnos siguen siendo inmediatos.
- Si un pedido encuentra agotados los cupos de caminata, el registro y los contadores distinguen el cierre por cola de entrada llena (`inbox full`) del cierre normal y del desborde de salida. Se conserva el drenaje del cierre normal y se respetan los errores de escritura.
- Al cerrar con drenaje, una respuesta ya lista sale después de los paquetes en cola. Si el pedido aún espera, se cancela para que publique cualquier lote que retenga y la conexión pueda terminar de escribirlo.
- Se mantienen las reglas de visibilidad, los intervalos y los límites configurados. No se modifica el protocolo 1.02i.

## Verificación

1. Verificar el motivo de cierre y que el resto de los jugadores siga conectado.
2. Probar orden, cierre, entrega de lotes y presupuesto de bytes con una escritura pendiente.
3. Probar movimiento después de una reconexión con dos observadores y distintos índices.
4. Ejecutar las pruebas del proyecto y medir en release la fracción de pasos confirmados en tres segundos, los cortes y la latencia en Lorencia.
