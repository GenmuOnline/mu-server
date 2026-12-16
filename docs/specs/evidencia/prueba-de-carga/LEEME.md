# Prueba de carga (descartable)

2026-12-15. Un servidor mínimo con la arquitectura del diseño y miles de clientes que dan un paso cada 400 ms. No es código del servidor: sirve para elegir.

**Límites:** solo caminar; sin monstruos, combate, cifrado ni base. Servidor y clientes en la misma máquina (8 núcleos). Una corrida por caso. Los números comparan opciones; no prometen una capacidad.

| Caso | Técnica | Respuesta, 99% | Hilo del mundo | Resultado |
|---|---|---|---|---|
| 800 en 10 mapas | simple | 0,9 ms | 4% | bien |
| 800 en 1 mapa | simple | 4,4 ms | 27% | bien |
| 800 en 1 mapa | grilla | 3,5 ms | 20% | bien |
| 800 en 1 mapa | grilla + juntar si hay espera | 2,7 ms | 20% | bien |
| 800 en 1 mapa | juntar siempre 10 ms | 13,3 ms | 17% | bien, más lento |
| 3000 en 20 mapas | simple | 3,9 ms | 30% | bien |
| 3000 en 20 mapas | 4 hilos, uno por grupo de mapas | 4,5 ms | 11% cada uno | bien. Responde parecido y queda más margen por hilo |
| 3000 en 1 mapa | simple | — | — | **echó a todos** |
| 3000 en 1 mapa | solo grilla | — | — | **echó a todos** |
| 3000 en 1 mapa | solo juntar | — | — | **echó a 2985** |
| 3000 en 1 mapa | grilla + juntar 10 ms | 19,5 ms | 73% | bien |
| 3000 en 1 mapa | grilla + juntar si hay espera | 20,8 ms | 96% | bien, al límite |
| 5000 en 30 mapas | grilla + juntar 10 ms | 17,2 ms | 49% | bien |

20 clientes que no leen, entre 800: el servidor los echó, y los otros 780 siguieron en 4,7 ms.

Para repetirla: `cargo build --release`, después `spike s <hilos> <simple|grilla> <segundos>` y `spike c <clientes> <mapas> <lado> <trabados> <segundos>`. `VUELTA=10` junta cada 10 ms; `AUTO=1`, solo si hay espera.
