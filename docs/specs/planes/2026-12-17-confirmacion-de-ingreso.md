# Confirmación del ingreso al mundo

La [reserva del lugar](../reconexion.md) rige desde que el mundo confirma al personaje. Antes de que pueda llegar el primer paquete de entrada, la sesión tiene que saber qué personaje conservar si se corta la conexión. Se mantiene el orden de entrada, inventario y opciones. El cliente no tiene que mandar otro mensaje.

1. Reproducir un corte entre el primer paquete y la recepción de la respuesta interna de la simulación. El personaje debe conservar su lugar aunque esa respuesta se pierda.
2. Confirmar la presencia al admitir los paquetes iniciales. Si se cancela antes o no cabe la entrada completa, retirar el intento sin anunciarlo a los vecinos.
3. Al volver, reanudar el mismo personaje. Un nuevo corte después de recibir la entrada inicia un plazo nuevo. Una reconexión fallida no amplía el plazo anterior.
4. Probar la cancelación durante la selección, el límite de salida, la visibilidad, el último lugar, su vencimiento y la reconexión con y sin ofuscación.

## Cómo se comprueba el reingreso

La prueba interrumpe la preparación de los paquetes y cancela el pedido. El siguiente paquete que recibe el cliente debe ser el ping de control. Se conserva el mismo personaje con el vencimiento original. Si, en cambio, el cliente ya recibió la entrada y se pierde la respuesta interna, el siguiente corte inicia un plazo nuevo. También se prueba que, si no caben las opciones guardadas, la entrada y el inventario se rechacen juntos.

Otro ingreso de la misma cuenta puede esperar mientras la simulación confirma el anterior. La espera depende de la cola de la simulación. Si el pedido se cancela antes de que empiece la tarea, se libera la cuenta sin esperar ese turno.
