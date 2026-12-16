# Qué trajo cada versión de MU

Para comprobar la arquitectura con lo que pasó de verdad, en vez de suponerlo. Fechas de **MU Corea**; las otras regiones llegaron después.

Fuente: [MuHistory](https://github.com/AlighieriDemiurgs/MuHistory), una recopilación hecha por un aficionado, con enlaces a las notas originales. Leída el 2026-12-15. Los enlaces se citan de ahí; no se abrieron uno por uno.

## Cómo crecieron los eventos

| Evento | Aparece | Crece |
|---|---|---|
| Devil Square | 1 a 4, en la 0.89c (feb 2003) | 5 y 6, en la 1.0 (jun 2005); 7, en la Season 3 |
| **Blood Castle** | **1 a 6, en la 0.96 (8 sep 2003)** | **7, en la 0.98r (9 abr 2004); 8, en la Season 3 (6 dic 2007)** |
| Chaos Castle | 1 a 6, en la 0.99 (may 2004) | 7, en la Season 3 |
| Castle Siege | 1.0 (8 mar 2005) | habilidades de líder en la Season 1; ajustes en la Season 2 |
| Crywolf | el mapa en la Season 1; el evento, en enero de 2006 | ajustes en 2006 |
| Kanturu, Illusion Temple | Season 2 | Illusion Temple 6, en la Season 3 |
| Imperial Guardian, Doppelganger | Season 5 | Doppelganger se rehizo en la Season 6 |

## Qué tipo de cosa trajo cada etapa

| Etapa | Clases | Sistemas | Tipos de opción de ítem | Topes |
|---|---|---|---|---|
| 0.89 a 0.98 (2003–2004) | segunda clase | Devil Square, Blood Castle, alas 2, frutas, AG, duelo, combo, tienda personal | — | nivel 350→400; ítems +9→+11→+13 |
| 0.99 (2004) | Dark Lord | Chaos Castle, Kalima, alianzas | **antiguos** | alianza de 7 gremios |
| 1.0 (2005) | — | Castle Siege, joya del guardián | — | alianza 7→3 |
| Season 1 | — | Aida, Crywolf, Fenrir, **escudo (SD)** | ítems de nivel 380 | — |
| Season 2 | tercera clase | Kanturu, Illusion Temple, alas 3, bodas | **armonía y opciones 380** | — |
| Season 3 | Summoner | **nivel y árbol maestro** | — | nivel 400→600 |
| Season 4 | — | Raklion, duelo rehecho | **engarces** | — |
| Season 5 | — | Gens, tienda de monedas | alas chicas | ítems +13→+15 |
| Season 6 | Rage Fighter | Karutan, ayudante, árbol maestro rehecho | — | — |

## Dónde está lo nuestro
- **El GameServer es 1.00.18:** de marzo de 2005, justo cuando aparece el Castle Siege. La 1.00.19 es del 11 de marzo. En la cuenta coreana todavía es «Season 0».
- **El cliente es 1.02:** ya es Season 1, que empieza con la 1.01b en agosto de 2005.
- Por eso el repack completa con MyDll lo que al GameServer le falta: asedio, alianzas, ítems y mapas.

## Qué enseña para la arquitectura
1. **Los eventos crecen en niveles.** Blood Castle pasó de 6 a 7 y a 8. Tiene que ser una línea en un archivo.
2. **Cada tanto llega un tipo nuevo de opción:** antiguos, armonía, 380, engarces. Tiene que ser un sistema, no una columna.
3. **Los topes cambian:** nivel, mejora de ítems, gremios por alianza. Son datos de la generación, no constantes del código.
4. **También se saca y se achica.** La alianza bajó de 7 gremios a 3, y el arquero dorado desapareció. Una generación no es «la anterior más algo»: es una combinación.
5. **Hay cosas que se rehacen:** el duelo en la 4.5, Doppelganger y el árbol maestro en la 6. Con el mismo nombre, es otro sistema.
6. **La línea no es una sola.** Cada región tuvo su ritmo, y los repacks mezclan. Por eso la generación no lleva número de orden.
