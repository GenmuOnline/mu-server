# Visibilidad al caminar en una zona concurrida

El objetivo es reducir el trabajo por paso en `game` sin cambiar los hechos que
recibe cada jugador. Se mantienen las reglas de la [tarea 10 de la etapa 2](planes/2026-12-16-etapa-2-entrar-y-caminar.md)
y los valores de cada mapa.

## Qué ve el jugador

- La vista abarca hasta `view_cells` inclusive en cada eje del mapa. Con cero
  sólo se ven quienes comparten celda. El borde del mapa corta la vista.
- El anuncio del camino llega primero a quien camina y luego a todos sus
  observadores en orden de identificador. Si se acepta una corrección de la
  celda de origen, sus cambios de vista se anuncian antes de la caminata.
- Cada paso sólo anuncia las parejas que empiezan o dejan de verse. En modo
  secuencial cuentan los cambios intermedios. En simultáneo se comparan las
  posiciones anteriores y finales del mismo vencimiento. Si ambos se movieron,
  se anuncia la pareja una sola vez al procesar el menor identificador.
- Para cada caminante se conservan primero las desapariciones y luego las
  apariciones. En cada grupo se avisa a los demás por orden de identificador
  y al caminante se le entrega la lista en ese mismo orden. Las apariciones
  muestran la posición, el destino y la dirección vigentes en ese instante.

## Qué medir

Medir en `release` cuánto tarda `World::walk` en anunciar los caminos y cuánto
tarda `World::advance` en aplicar los pasos. Repetir la misma carga antes y
después, comprobar los hechos y anotar la dispersión. El reloj queda en una
prueba de integración manual. La medición excluye red, paquetes, base de datos
y esperas reales. Los tiempos dependen de la máquina y quedan fuera de los
criterios automáticos de aprobación.

[Plan de trabajo y resultados](planes/2026-12-17-visibilidad-al-caminar.md)
