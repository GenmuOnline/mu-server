# Plan de visibilidad al caminar

[Reglas que deben conservarse](../2026-12-17-visibilidad-al-caminar.md)

- [x] Medir y separar anuncios y pasos con 3000 jugadores en una zona de
  100 por 100 celdas transitables, radio 15 y ambos modos de visibilidad.
- [x] Probar el orden y el contenido de los hechos al cruzar el límite de la
  vista. Incluir movimientos mutuos, diagonales, bordes, radio cero, caminos
  inmediatos y correcciones de origen.
- [x] Según la medición, consultar las celdas donde puede cambiar la vista.
  Conservar el orden sin reconstruir dos conjuntos de vecinos por movimiento.
- [x] Repetir la medición, registrar el método y los resultados y comprobar
  formato, pruebas y Clippy.

## Vista compartida desde la etapa 4

La [tarea 5 de combate](2026-12-22-etapa-4-combate.md#5-poner-los-monstruos-en-el-mundo-y-a-la-vista) limita la vista a 75 lugares por jugador. La prueba actual reconstruye la vista de cada cliente a partir de las altas y bajas, calcula a cuántos les corresponde cada aviso y verifica que los 75 lugares sigan ocupados y dentro del radio. Al avanzar todos juntos en modo simultáneo, las vistas se mantienen. Los conteos sin límite que siguen describen la medición histórica.

## Cómo repetir la medición histórica

Comparar el código de `game` de `adf515b` con la versión nueva, aplicando
en ambos el archivo `crates/game/tests/world.rs` de `1b08e4e`. El primer commit
con la prueba manual, `76f32d9`, también permite medir la versión anterior.
La carga es la misma. Después se precisaron las comprobaciones de los
conteos de salida.

```sh
cargo test --locked --release -p game --test world crowded_walks -- --ignored --nocapture
```

La prueba coloca 50 columnas de 60 jugadores. La separación horizontal es de
dos celdas. La distancia entre filas sigue el patrón 1, 2, 2. Cada
modo usa diez rondas en las que todos avanzan al este y otras diez en que
sólo avanzan filas alternas. Volver al origen queda fuera de la medición.
`walk` incluye preparar cada pedido y vaciar los hechos de cada anuncio.
`advance` aplica todos los pasos que vencen juntos. Los dos tiempos se dan
por ronda completa, sin la entrada de los jugadores.

El alcance cubre siete columnas y nueve filas hacia cada lado. Al contar
también al caminante, hay 694 pares ordenados de columnas y 1050 de filas
dentro del alcance. Son 728700 avisos con todos y 364350 con la mitad.

Los únicos cruces se dan entre las 42 parejas de columnas que distan 16
celdas. En modo simultáneo, si todos avanzan juntos, mantienen sus distancias.
Si avanza la mitad, en cada pareja hay 275 cruces con jugadores quietos y
30 listas para quienes se mueven. En modo secuencial los de la izquierda ven a los
de la derecha hasta que estos también avanzan. Con la mitad
en movimiento, de los 525 pares de filas que generan apariciones, 250
generan además desapariciones. A cada tipo de cambio se suma una lista
por cada fila que se mueve.

## Resultados del 17 de diciembre de 2026

Linux en una máquina compartida con AMD EPYC 9V74 y Rust 1.97.1. Se fijó
la afinidad a la CPU lógica 4 para los dos binarios. La tabla muestra
milisegundos por ronda como mediana (mínimo–máximo). Los cambios cuentan
hechos de aparición y desaparición, incluidos los que contienen una lista.

Como comprobación adicional se repitió el caso simultáneo con todos en una
sola fila. Para reproducirlo, mantener las 50 columnas y fijar `y = 127`
para los 60 jugadores de cada columna. En esa variante temporal se midieron
sólo las diez rondas con todos en movimiento y se comprobaron 694 × 60² =
2498400 anuncios y cero cambios por ronda.

| Modo | Caminantes | Cambios | Anuncios antes | Anuncios después | Pasos antes | Pasos después |
|---|---:|---:|---:|---:|---:|---:|
| Simultáneo | 3000 | 0 | 33,8 (31,9–46,0) | 21,2 (18,6–49,6) | 113,9 (110,5–143,8) | 8,9 (8,4–16,0) |
| Simultáneo | 1500 | 12810 | 18,9 (16,5–28,9) | 9,8 (9,2–10,6) | 69,3 (62,5–142,9) | 6,5 (5,9–38,2) |
| Secuencial | 3000 | 93240 | 41,1 (34,3–59,8) | 19,2 (18,9–21,1) | 87,6 (76,5–187,0) | 13,3 (10,8–100,9) |
| Secuencial | 1500 | 35070 | 18,8 (17,3–25,7) | 10,1 (9,3–11,4) | 48,4 (37,0–67,9) | 6,6 (5,1–7,3) |
| Una fila | 3000 | 0 | 72,7 (67,8–81,6) | 34,1 (32,2–40,8) | 279,9 (254,3–413,8) | 12,0 (11,6–84,9) |

Las cinco distribuciones conservaron los conteos de anuncios y cambios de vista.
Al mover a todos en simultáneo, la mediana del avance pasó de 113,9 a 8,9 ms.
También se redujo en la fila única, donde retirar o insertar un elemento puede
desplazar una parte grande de la fila. Los máximos muestran variación entre
rondas. El ensayo cubre estas distribuciones y no establece capacidad de red
ni una garantía de tiempo por turno.

En otra comprobación local se compararon 648 trazas de hechos y avistamientos
con la base. Coincidieron en ambos modos, con nueve radios entre 0 y 255,
pasos de 0 y 1 ms, correcciones de origen, salidas y reutilización de lugares.

## Comprobación automática de la vista

La prueba `visibility_facts_match_player_positions` genera recorridos con
pasos inmediatos o de 10 ms, correcciones de origen, salidas y reingresos.
Reconstruye la vista de cada jugador a partir de las apariciones y
desapariciones. Para comprobarla, consulta todas las posiciones con
`World::where_is` y cuenta como visible a cada vecino que esté a lo sumo a
`view_cells` en ambos ejes. También verifica el orden de los identificadores
en cada lista de cambios y en `World::sightings`.

Este comando repite 6000 casos con una semilla fija en ambos modos de
visibilidad, sin compilar la versión anterior.

```sh
PROPTEST_RNG_SEED=88 PROPTEST_CASES=6000 cargo test --locked -p game --test world visibility_facts_match_player_positions
```
