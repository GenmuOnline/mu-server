# Volver a un mundo lleno desde la lista

Aplica la [regla de reconexión](../reconexion.md#primero-el-servidor). La opción rige para todo el directorio de un `mu-login` y requiere reiniciar el programa. El pedido de dirección solo trae el [código del mundo](../evidencia/connectserver.md). El servidor que conoce la cuenta y decide si hay lugar sigue siendo `mu-world`.

1. Probar con PostgreSQL y el programa real que la lista y la selección directa coincidan en ambos formatos. Si se omite la opción, el cliente recibe carga 100 y ninguna dirección. Al activarla, recibe 99 y la dirección del mundo.
2. Aplicar la misma regla a la lista y al pedido de dirección sin cambiar el estado que muestra la consola.
3. Verificar que las restricciones de visibilidad, cierre y antigüedad sigan vigentes, incluso si se conserva una lista anterior por un corte de la base.
