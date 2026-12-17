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

## Qué celdas revisar

La grilla mantiene una lista ordenada por columna e identificador para cada
fila ocupada. Para anunciar un camino busca el intervalo visible en cada fila
y ordena los destinatarios por identificador. Un jugador ocupa una sola
entrada. La inserción o el borrado puede desplazar al resto de su fila.
Mientras quede alguien en ella, la lista conserva la memoria reservada. Al
vaciarse la fila, la grilla la elimina.

Al aplicar pasos con el mismo vencimiento, llamamos `R` al radio y `D` al
mayor desplazamiento en cualquiera de los dos ejes. Para comparar dos
jugadores A y B se mide la distancia por el eje de mayor diferencia, desde el
origen de A hasta la posición **final** de B. Tanto la distancia inicial como
la final de la pareja difieren de esa medida a lo sumo en `D`. Por eso sólo
pueden cambiar las parejas cuya medida es mayor que `R − D` y menor o igual
que `R + D`.

La búsqueda descarta el cuadrado interior por fila y corta el exterior en el
borde del mapa. Si `D` supera a `R` se incluye el centro. Con radio 15 y un
paso de una celda, en el centro del mapa se consultan como máximo los
ocupantes de 33² − 29² = 248 celdas. Sólo para esos candidatos se compara la
vista exacta de antes y después. El orden de los vencimientos permite
conservar el primer origen de cada caminante si el paso dura cero.
