# Relevo de la etapa 4 · Combate

**Corte del 23 de diciembre de 2026.** [`mu-server` en `832b4f2`](https://github.com/GenmuOnline/mu-server/commit/832b4f2cdbad93345ae41136cbc823b6c7d5d769) incluye las tareas 1 a 13 del [plan de combate](2026-12-22-etapa-4-combate.md#orden-y-alcance). [MUna en `121305c`](https://github.com/GenmuOnline/MUna/commit/121305ca168bb0795b242103dfe579a0f86e763b) incluye la regla de Zen por baúl. Son revisiones de código. La versión instalada en cada mundo se comprueba por separado.

## Por dónde seguir

**Actualización del 26 de diciembre de 2026.** [#213](https://github.com/GenmuOnline/mu-server/commit/dd523743713570c938e17e0baadc5617117d90af) permite formar grupos. La [tarea 27](2026-12-22-etapa-4-combate.md#27-compartir-la-vida-y-la-xp-del-grupo) incorpora la vida periódica y la XP compartida. También cambia el orden que dejaba #213. Cuando sale alguien del medio, los que siguen suben en la lista y se renumeran, incluso si esperan reconectarse. Los nuevos entran al final ([decisión 36](../errores-del-1.02i.md#d-se-notan-al-jugar)). La [tarea 28](2026-12-22-etapa-4-combate.md#28-compartir-el-botín-del-grupo) aplica la prioridad de recogida a los miembros actuales del grupo. Siguen la pelea entre jugadores y la reputación (29 a 34), los controles de velocidad, la carga y la paridad con el original (35 a 37). La tabla indica qué llegó a `main`. Las casillas del plan registran por separado qué se comprobó.

| Tareas | Qué se integró | PR |
|---|---|---|
| 14 a 16 | Fórmula de XP en MUna, subida de nivel, reglas por mundo, recarga y reparto de puntos | [#197](https://github.com/GenmuOnline/mu-server/pull/197), [#198](https://github.com/GenmuOnline/mu-server/pull/198), [#202](https://github.com/GenmuOnline/mu-server/pull/202), [#203](https://github.com/GenmuOnline/mu-server/pull/203), [#204](https://github.com/GenmuOnline/mu-server/pull/204), [#201](https://github.com/GenmuOnline/mu-server/pull/201) |
| 17 a 19 | Plan del catálogo, sorteo, prioridad, recogida y entrega de Zen. E10 queda a cargo de llenar las listas y habilitar la caída de ítems | [#188](https://github.com/GenmuOnline/mu-server/pull/188), [#199](https://github.com/GenmuOnline/mu-server/pull/199), [#200](https://github.com/GenmuOnline/mu-server/pull/200), [#208](https://github.com/GenmuOnline/mu-server/pull/208) |
| 20 a 22 | Lista de habilidades, aprendizaje y primeras habilidades contra un monstruo | [#190](https://github.com/GenmuOnline/mu-server/pull/190), [#191](https://github.com/GenmuOnline/mu-server/pull/191), [#192](https://github.com/GenmuOnline/mu-server/pull/192) |
| 23 a 25 | Área y munición, curación y mejoras, Teleport e invocaciones. También se conservaron pruebas de integración con las recompensas | [#193](https://github.com/GenmuOnline/mu-server/pull/193), [#194](https://github.com/GenmuOnline/mu-server/pull/194), [#195](https://github.com/GenmuOnline/mu-server/pull/195), [#196](https://github.com/GenmuOnline/mu-server/pull/196), [#207](https://github.com/GenmuOnline/mu-server/pull/207), [#209](https://github.com/GenmuOnline/mu-server/pull/209), [#210](https://github.com/GenmuOnline/mu-server/pull/210), [#211](https://github.com/GenmuOnline/mu-server/pull/211) |
| 26 | Invitación, aceptación, lista, salida, expulsión y conservación del lugar al reconectar | [#213](https://github.com/GenmuOnline/mu-server/pull/213) |
| 27 | Avisos periódicos de vida del grupo y reparto de la XP de monstruos | [#214](https://github.com/GenmuOnline/mu-server/pull/214) |
| Combate | Vista de la muerte del monstruo hasta que el cliente termina su animación | [#215](https://github.com/GenmuOnline/mu-server/pull/215) |
| Combate | Orientación del monstruo hacia el blanco antes del golpe | [#217](https://github.com/GenmuOnline/mu-server/pull/217) |
| Zen | Demora configurable de aparición del Zen y plazos a partir de su aparición | [#218](https://github.com/GenmuOnline/mu-server/pull/218) |
| Operación | Registros globales del juego y trazas de protocolo por sesión | [#219](https://github.com/GenmuOnline/mu-server/pull/219) |
| 28 | Prioridad de recogida según los miembros del grupo al reservar el botín | [#220](https://github.com/GenmuOnline/mu-server/pull/220) |

Antes de cerrar, revisar los [defectos conocidos de la entrega de XP](#defectos-conocidos-de-la-entrega-de-xp), el [alcance del catálogo](#ítems-y-habilidades-qué-queda-abierto) y las pruebas de paridad.

- **Para verificar el mundo actual**, comprobar la publicación de especies y zonas en PostgreSQL, la orientación al nacer y el intervalo entre golpes del Bull Fighter. Las [pruebas del mundo](../../../apps/mu-world/tests/behavior/monsters.rs) cubren el catálogo, la vista inicial y la reconexión. Faltan las [mediciones con el cliente original](../evidencia/etapa-4.md#preguntas-para-la-guía-de-windows).
- **Para actualizar una instalación personalizada**, conservar las modificaciones antes de la migración 0010 e [importarlas en el editor](../../../tools/spot-editor/README.md). El mundo carga la publicación al arrancar. Los TXT del repack se usan para la conversión. Las tareas 6 a 13 no agregaron migraciones.
- **Para revisar el plan**, contrastar cada bloque con las [correcciones de la evidencia](../evidencia/etapa-4.md#correcciones-al-plan). Las líneas de ese índice corresponden a una versión anterior. Buscar por tarea y por regla.
- **Para ítems y habilidades**, seguir el [catálogo de datos](2026-12-24-catalogo-de-datos.md#qué-puede-empezar-ya). Dice qué puede empezar ya y qué espera. Lo que queda abierto está [más abajo](#ítems-y-habilidades-qué-queda-abierto).

Antes de trabajar, leer [AGENTS.md](../../../AGENTS.md) y el [índice](../README.md), y comprobar el estado actual de la rama y los PR. Mantener una tarea por PR y hacer una revisión adversarial antes de presentar cada uno. Solo fusionar por pedido expreso de Emanuel.

## Dos decisiones de Emanuel para la tarea 4

**Catálogos del mundo jugable, 22 de diciembre de 2026.** Usar por ahora `Monster.txt` y `MonsterSetBase.txt` del repack extraído, identificado como **D** en la [procedencia de los datos](../evidencia/etapa-4.md#procedencia-de-los-datos). Esta elección abarca los monstruos y las apariciones de Lorencia y Noria. Los ítems y las habilidades se resolvieron el 24 de diciembre con otra fuente: [manda la tabla del cliente](2026-12-24-catalogo-de-datos.md#decisiones-del-dueño).

La referencia histórica sigue siendo el proceso que atendió la captura C. La [reconstrucción de la carga inicial](../evidencia/etapa-4.md#contraste-de-instalaciones) de D coincide en 27 de 27 pares de clave y tipo. La de la VM coincide en 0 de 27. Esos pares admiten más de un orden de filas y no identifican los archivos efectivos de C.

**Orientación de nacimiento, 22 de diciembre de 2026.** Conservar `FE` al importar el valor −2. En cada anuncio de aparición `C2 13` (P01) enviar `E0` mientras el monstruo conserve esa orientación. Cuando cambie de dirección, enviar la nueva. Mantener separada la orientación de nacimiento de las [ocho direcciones de movimiento](../../../crates/game/src/cell.rs#L75-L92). Convertirla a 6 al cargar produciría `60` desde el primer anuncio.

### Cómo comprobar la orientación

- **Entrada.** Las [filas 295 a 303 del repack][filas] tienen 15 altas cada una. La 295 usa −1 (`FF`) y consume 15 sorteos de dirección. Las otras ocho usan −2 (`FE`) y producen 120 orientaciones fijas sin tirar ese dado.
- **GameServer.** El [lector][lector] acepta el signo. El [cargador][carga] guarda un byte y solo sortea con `FF`. Al [replicar][replica] copia los demás valores. La [instalación][instala] guarda la dirección y el [anuncio][anuncia] la desplaza cuatro bits a la izquierda en un byte. De `FE` queda `E0` en la posición +10 del registro.
- **MyDll y cliente.** La [conversión][convierte] copia ese byte a +12. El [lector de `main.exe`][cliente] toma los cuatro bits altos y guarda el ángulo. Para el modelo ordinario, `(14 − 1) × 45° = 585°`. Enviar `60` daría `(6 − 1) × 45° = 225°`. Los valores difieren en una vuelta. Según la [selección del modelo][modelos] y su [tabla][tabla], ninguno de los tipos 0, 4, 5, 9, 14, 28, 31 y 32 pasa por el [caso especial de modelo `0x1B5`][especial]. Esta verificación fue estática. No se comprobó el resultado en pantalla.
- **Comprobación visual pendiente.** La [prueba del anuncio inicial](../../../apps/mu-world/tests/behavior/monsters.rs#L48) verifica el byte y la [prueba de movimiento](../../../crates/game/tests/monster_wandering.rs#L239) verifica la orientación al elegir el camino. Dar de alta a un Bull Fighter de la fila 300 ante un jugador. Comprobar `E0` en +12. Repetir ante otro observador después de [preparar un camino][camino] y antes del primer paso: debe llevar la dirección del último paso del camino. De (180,127) a (182,128) el recorrido es sudeste y este, así que ese anuncio lleva `30`; tras el primer [paso][paso] lleva `40` y al llegar, `30`. Al preparar el camino, el original arma el byte `Dir` con `0E` (los cuatro bits bajos de `FE`), pero enseguida entrega ese mismo paquete al manejador de movimiento (`004077d0.c:76–85`), que guarda como `Dir` la dirección del último paso (`00424470.c:51`).

## Defectos conocidos de la entrega de XP

Aparecen cuando el trabajador se satura, como en la [medición de la tarea 14](../evidencia/etapa-4.md#medición-de-la-fórmula-de-xp-tarea-14). Quedan para una tarea aparte.

- **El pedido no lleva su vencimiento.** El trabajador evalúa también bajas que el mundo ya cerró: entre el 13 % y el 28 % de las evaluaciones medidas.
- **Pierden siempre los mismos.** Los pedidos se ofrecen en el orden en que la vuelta recorre a los jugadores que rematan, ascendente por `PlayerId`. Con la cola llena, quedan sin XP las bajas rematadas por los identificadores más altos. Lo segundo se dedujo del código; la carga no lo midió.

## Comprobaciones del importador

Para interpretar los resultados, distinguir la reconstrucción histórica del criterio que se eligió para el mundo jugable.

| Caso | Qué comprobar |
|---|---|
| Población ordinaria | Contar solo la sección 1 de D para estos dos mapas. Sumando las [nueve filas de quince altas][filas] a las demás de [Lorencia][lorencia] y [Noria][noria] se obtienen **516 y 415** altas ordinarias, respectivamente. Verificar también los subtotales por tipo de F02. |
| Dorados | El [alcance del plan](2026-12-22-etapa-4-combate.md#orden-y-alcance) los reserva para la etapa 5. La [sección 3][dorados] añade 25 altas en Lorencia y 3 en Noria. Las 25 de Lorencia empiezan inactivas en el [GameServer][activacion]. El tipo 43 de Noria queda fuera de ese filtro. Mantener separadas las 28 del total ordinario y documentar la diferencia de esas tres al implementar. |
| Lectura de datos | La [fila 54 del catálogo][goblin] contiene el byte `B0` en el nombre del Goblin. Leer el archivo como UTF-8 estricto falla. Conservar una prueba con esa fila. El [Red Dragon][dragon] de la fila de aparición 329 tiene 9.999.999 de vida y daño 99.999–200.000 en el archivo. Verificar que los campos admitan esos valores. |
| Área de nacimiento | En el área del Hound de [D:326][lorencia], el [selector de F128][posicion] admite 17.990 de 20.038 celdas. Con extremos inclusivos hay 18.266 de 20.358 celdas válidas. Probar puntos en pared y zona segura y el `02` de [Noria](../../../generations/season-1/content/maps/noria.cells#L44) en (63,43). |
| Ejes y azar | El original reduce cada intervalo invertido a un punto. En el mundo jugable conservar los extremos de D:298 y D:299 y ordenarlos al usarlos. Separar la validación del área de los intentos de ubicación. Con 100 pares fallidos al arrancar, informar y omitir el alta. Al reaparecer, mantener el reintento de [F09](../evidencia/etapa-4.md#nacimiento-y-reserva-de-celdas). |

## Criterio para las tareas 5 y 6

**Decisión de Emanuel, 23 de diciembre de 2026.** Seguir a OpenMU en estos tres puntos. Los datos siguen siendo los del repack y se conserva la decisión sobre `FE`.

- **Nacimiento.** [Sortear dentro del área][limites] con los dos extremos incluidos. En ocho grupos de 15 hay cuatro celdas posibles por grupo. El Elite Bull Fighter tiene 68 por el intervalo de Y entre 94 y 127. Se permiten coincidencias.
- **Ocupación.** El [caminante][caminante] consulta el [terreno fijo][terreno]. No reservar celdas por actor. Cuando uno se va, los demás conservan sus posiciones y la transitabilidad queda igual.
- **Fuera de vista.** Al salir el último observador, [pausar las decisiones][pausa]. El [camino activo][pasos] puede terminar y la [reaparición][reaparece] sigue contando. Las [pruebas de movimiento](../../../crates/game/tests/monster_wandering.rs#L406) cubren la inactividad y la vuelta del observador.

## Decisiones que siguen abiertas

| Antes de | Qué falta acordar con Emanuel |
|---|---|
| 14 y 18 · Zen | **Resuelta el 2026-12-23.** La base de grupo es el total común `party_total` y, además del montón ordinario, puede haber hasta [cuatro montones extra](2026-12-22-etapa-4-combate.md#qué-aprueba-este-plan), incluso si cayó un ítem. |
| 15 · Nivel y VIP | **Puntos resueltos el 2026-12-23** con la [tabla de la tarea 15](2026-12-22-etapa-4-combate.md#15-entregar-xp-y-subir-de-nivel), también después del nivel 220. Elegir los importes de los demás paquetes (V1 arranca en +0 de XP y +0 de botín). También siguen pendientes los puntos por nivel por paquete VIP. |
| 16 · Puntos | **Resuelta el 2026-12-24.** El Dark Lord puede sumar mando (tipo 4). A las demás clases se les rechaza sin gastar. |
| 17 y 20 · Ítems y habilidades | **Resuelta el 2026-12-24.** No se elige entre D y V: manda la tabla del cliente. Los datos se publican por revisión en PostgreSQL y se editan desde el panel. La [rama de la tarea 17](https://github.com/GenmuOnline/mu-server/tree/3d60d370e2036910604f8a6e1f327887f9a8fdf1) está publicada como respaldo. El [plan](2026-12-24-catalogo-de-datos.md#las-ramas-en-curso) detalla qué se reutiliza. Quedan [seis preguntas](2026-12-24-catalogo-de-datos.md#preguntas-para-el-dueño), y ninguna frena el comienzo. |
| 15b · Recarga | **Resuelta el 2026-12-23.** El alcance de `reload` es el que describe la [tarea 15b](2026-12-22-etapa-4-combate.md#15b-publicar-las-tasas-y-las-reglas-en-caliente). |
| 23 · Área | **Resuelta el 2026-12-23.** Sin tope de golpes por blanco por ahora. Se conservan el anuncio y los límites de tiempo, listas y entradas. |
| 27 · XP de grupo | Rige el [plan][decisiones]. Con los valores iniciales cuenta quien está conectado en el mismo mapa a menos de diez celdas, aunque haya muerto. Una desconexión conserva el lugar durante la reserva y lo ganado en esa sesión. La [regla de la generación](../../../generations/season-1/scripts/monster_experience.luau) exige al mago, al caballero y a la elfa para el bono especial. Falta contrastar con el original la [inferencia sobre el Dark Lord][grupo]. |
| 33 y 34 · Reputación y guardias | Resolver `PKTIME` (1 en D, 10 en la VM). Los [ocho guardias de tipo 249][guardias] que exige la tarea 34 son de la VM. D no los trae en Lorencia. Decidir cómo incorporarlos o ajustar la prueba. |
| 35 · Velocidad | [Emanuel eligió](../evidencia/etapa-4.md#control-de-velocidad-del-golpe-básico) observar por defecto y permitir limitar los golpes básicos sin expulsar ni encolar. La [prueba de la tarea 35](2026-12-22-etapa-4-combate.md#35-controlar-velocidad-y-alcance) todavía propone desconectar a la tercera falta. Revisar ese criterio y las tolerancias con clientes de más de 30 FPS antes de implementarlo. |
| 37 · Paridad | Elegir las versiones de referencia y las diferencias admitidas. Separar un banco histórico de otro jugable sigue siendo [una propuesta](../evidencia/etapa-4.md#propuestas-del-coordinador). |

## Ítems y habilidades: qué queda abierto

El modelo está en [Ítems](../items.md) y [Habilidades](../habilidades.md). El orden y las [nueve decisiones del dueño](2026-12-24-catalogo-de-datos.md#decisiones-del-dueño) están en el [catálogo de datos](2026-12-24-catalogo-de-datos.md). El [PR #188](https://github.com/GenmuOnline/mu-server/pull/188) integró esos tres documentos.

| A cargo de | Qué queda |
|---|---|
| Tareas 20 a 25 | Comprobar los [ajustes del catálogo](2026-12-24-catalogo-de-datos.md#e3-las-demás-habilidades) y contrastar los paquetes con el cliente original. |
| Tarea 22, una parte sin rama | Seis habilidades con un blanco: Poison, Meteorite, Lightning, Ice, Power Wave y Fire Burst. Y los [efectos que duran sobre un monstruo](../habilidades.md#los-efectos): veneno, hielo, empuje, dejar quieto y bajar la defensa. Sus pergaminos entran al catálogo cuando esas habilidades existan. |
| Tarea 18 y E10 | La 18 ya entrega Zen. Las listas de ítems siguen vacías hasta E10. |
| E11 | Usar armaduras, armas de dos manos, ballestas, virotes, báculos, colgantes, mascotas y el anillo de transformación. Conectar el efecto de las alas y las mascotas, que hoy no se aplica. Leer en los descompilados qué daño suben los colgantes 25 a 28. |
| P3, puede empezar ya | Dejar entrar a quien tiene un ítem que su mundo no conoce, o puesta una pieza a la que se le quitó la clase. Hoy no puede. |
| E8a, puede empezar ya | Escribir los hechos de las tres tablas de datos. De ahí sale también la tabla para los viajes por puertas. Teleport ya funciona con la puerta 0. |
| P2 | Cambiar la casilla de la 15b que edita `items.toml` para subir la durabilidad de `kris`. Desde P2 el mundo no lee ese archivo. |
| E9 | Vaciar la salida del proceso hijo en el [lanzador](../../../apps/mu-world/tests/behavior/program.rs) antes de cargar el catálogo completo. Si no, la prueba se cuelga. |
| Sin tarea | Evolucionar de clase: lo piden siete habilidades. Force Wave, la de los cetros: su porcentaje tiene [dos lecturas](../habilidades.md#las-trece-que-todavía-no-tienen-rama). |

## Qué está integrado y qué queda por alinear

Los [bloques A a C](2026-12-22-etapa-4-combate.md#orden-y-alcance) cubren la referencia histórica, los monstruos y el combate básico. El orden de integración puso la tarea 9 antes de la 8 para que un golpe pendiente quede ligado a una vida concreta y no alcance al monstruo que la reemplaza.

| PR integrados | Resultado comprobable |
|---|---|
| [#158][pr158] y [#163][pr163] | Tarea 1. Evidencia, reglas y discrepancias con el plan. |
| [#157][pr157], [#160][pr160] y [#162][pr162] | Tarea 2. La simulación recibe el azar como dato. Las pruebas controlan las dependencias y los errores al obtener la semilla. |
| [#159][pr159] y [#164][pr164] | Tarea 3. Perfil de juego, tasas, control de plazos y diagnóstico de errores. En el [perfil inicial](../../../generations/season-1/profiles/repack-1.02i.toml) rigen XP ×1000, umbral común 30 y Zen ×2500 independiente. Con `ItemRate = 130` pasan 30 de 130. |
| [#161][pr161] y [#165][pr165] | El plan incorpora 15a y 15b para preparar y recargar reglas. Los PR [#203](https://github.com/GenmuOnline/mu-server/pull/203) y [#204](https://github.com/GenmuOnline/mu-server/pull/204) las integraron. |
| [#167][pr167] | Cada lanzamiento de prueba de `mu-world` reserva su propio directorio. |
| [#168](https://github.com/GenmuOnline/mu-server/pull/168) y [#170](https://github.com/GenmuOnline/mu-server/pull/170) | Tarea 4. Catálogos del repack, áreas inclusivas y terreno fijo. |
| [#174](https://github.com/GenmuOnline/mu-server/pull/174) y [#175](https://github.com/GenmuOnline/mu-server/pull/175) | Editor visual, publicación en PostgreSQL y tarea 5. Los monstruos entran y salen de la vista del jugador. |
| [#176](https://github.com/GenmuOnline/mu-server/pull/176) | Tarea 6. Deambulación y caminos reproducibles con [los mismos sorteos, reloj y órdenes](../../../crates/game/tests/monster_wandering.rs#L332). |
| [#177](https://github.com/GenmuOnline/mu-server/pull/177) | Tarea 7. Atributos de combate por clase, estadísticas y equipo. |
| [#178](https://github.com/GenmuOnline/mu-server/pull/178) | Tarea 9. [Una muerte por vida](../../../crates/game/tests/monster_kills.rs), registro de daño y reaparición. |
| [#179](https://github.com/GenmuOnline/mu-server/pull/179) | Tarea 8. Golpe básico, alcance y [cadencia](../../../crates/game/tests/attack_speed.rs). El perfil inicial conserva dos golpes y registra los excesos. |
| [#180](https://github.com/GenmuOnline/mu-server/pull/180) | Tarea 10. [Persecución, reacción y ataques](../../../crates/game/tests/monster_combat.rs). Con vista 5, el monstruo considera a quien está a distancia 4 y excluye a quien está a 5. |
| [#181](https://github.com/GenmuOnline/mu-server/pull/181) | Tarea 11. Recuperación de vida, maná y AG, consumo de pociones y munición. Las [tiendas](../../../generations/season-1/content/shops.toml) incluyen 36 ofertas de Amy, Lumen y Eo. En Lorencia, Lumen está en (123, 133) porque el terreno bloquea (123, 135). |
| [MUna #18](https://github.com/GenmuOnline/MUna/pull/18) y [#182](https://github.com/GenmuOnline/mu-server/pull/182) | Tarea 12. Muerte y regreso a zona segura. El [perfil de muerte](../perdida-de-zen.md) protege los baúles de forma predeterminada. Luau puede distribuir pérdidas entre la mochila y los baúles disponibles. |
| [#183](https://github.com/GenmuOnline/mu-server/pull/183) | Tarea 13. [Desgaste](../../../crates/game/tests/durability.rs) y [reparación](../../../apps/mu-world/tests/behavior/repair.rs) con cobro de Zen. |

**Límites comprobados.** Con puntería 42 y esquive 6, [F21 y F22][golpe] usan `(2 × r) % 42`. El dado bruto 2 falla y 3 acierta. Para daños a partir de 4096, el [paquete de daño](../../../protocols/custom-1.02.09/game/attack-result.toml) conserva 16 bits y separa el tipo de golpe. Esa [diferencia](../../differences.md) afecta solo al aviso y queda pendiente de confirmación con el cliente y con Emanuel. Si falla la regla de muerte se aplican los importes del TOML. Si falta confirmar un cobro, [se consulta el recibo](../perdida-de-zen.md#si-postgresql-no-confirma-el-cobro) antes de permitir la reaparición.

## Casos que conviene volver a comprobar

- **15a.** Conservar las dos validaciones de plazos del botín. Validar [cada plazo declarado](../../../crates/content/src/profile/loot.rs#L277-L313) contra el reloj y exigir una vida positiva, incluso si otra capa la reemplaza. [Al resolver las capas](../../../crates/content/src/profile/loot.rs#L328-L341) se compara la prioridad con la vida y el acceso efectivos. Probar un perfil de grupo con 30 s de prioridad y 20 s de vida. Si el mundo eleva la vida a 60 s, debe aceptarse el resultado de 30/60 s. Si el perfil declara [vida de 0 s](../../../apps/mu-world/src/config/startup_tests/game_profile/loot.rs#L135-L142), debe rechazarse aunque el mundo la reemplace.
- **15b.** A qué cambios se refiere [«retener todo»][reinicio] ya está resuelto, y hay tres resultados que no se confunden. Cuando el archivo trae un cambio recargable junto con otro que pide reinicio, como subir `limits.connections_per_address` junto con la tasa de XP, se publica entera la parte recargable, tasas y reglas de MUna como una sola unidad, y el límite anterior sigue en uso hasta reiniciar. Cuando cambia una modalidad, como un modo de `/move`, o la selección de perfil, generación o ruta de ajustes, el conjunto entero queda para el reinicio aunque las tasas sean válidas. Un alias que choca con `vault` o `wh` es un rechazo, con su origen, y no cambia nada. En los [ejemplos del plan][recargas], cambiar el límite de conexiones por dirección permite aplicar la nueva tasa de XP y deja el límite para el reinicio. Si cambia un modo de `/move`, tanto el modo como la tasa de XP esperan al reinicio. Distinguir ambos casos del rechazo por un alias en conflicto con el baúl. Comprobar en cada caso la tasa y la fórmula vigentes y el aviso que recibe el operador.
- **17 y 18.** La [validación de ítems](../../../crates/game/src/items.rs#L331-L338) distingue grupo, número y nivel. [Tres anillos](../../../generations/season-1/content/items.toml#L116-L138) comparten el par (13,20). La unicidad pasa a la [unidad E4](2026-12-24-catalogo-de-datos.md#e4-el-formato-de-los-ítems), que tiene que conservar esa regla. En 18 separar el umbral de referencia 70 del [umbral de ensayo 40](stage-4-monster-rewards.md#recarga-de-tasas) y corregir la prueba de opciones comunes según [F80][opciones]. Primero se sortea habilidad (`< 6`) y después suerte (`< 4`).
- **Tarea 19.** Conservar el retiro exacto en un paso y respetar una recogida ya reservada. El equipo tiene 30 s de prioridad y 60 s de vida. Para el Zen del perfil, comprobar el acceso público desde que aparece y una vida de 30 s.

## Seguimiento de la carga de MUna por mundo

Puntos que dejaron las revisiones de [S2 de MUna](2026-12-18-muna.md#s2--cargar-muna-en-el-mundo-que-lo-elija). Ninguno impide publicarla.

| A cargo de | Qué queda |
|---|---|
| 15a | Nombrar en los errores de `/move` y de la comisión el archivo, la clave y la línea con `Config::module_declaration`, que ya los conserva. |
| 15a | Pasar la pérdida de Zen por el lector acotado a `scripts/`, que la fórmula de XP ya usa. Hoy la pérdida de Zen usa `read_source` y lee de cualquier ruta. |
| 15a | Nombrar el mundo en el error de una pieza que no entra en el inventario o en la vista de creación. Ya da clase, ajustes y línea del módulo. |
| 15a | Dar a la prueba del bucle sin fin una guarda de tiempo externa y vencer el plazo sin dormir un segundo en `the_host_checks_count_against_the_preparation_deadline`. La prueba del cuervo usa los 500 ms del ejemplo y puede agotarlos en una máquina cargada. |
| MUna | Entregar una causa tipada para tiempo, memoria y copias. El mundo las reconoce por texto, así que un `error("time limit exceeded", 0)` de un módulo se atribuye al límite. |
| MUna | Comprobar con `prepare_kit` que un argumento con metatabla y poca memoria devuelve un error controlado. La revisión `a3d01c7` ya está fijada y tiene el mismo árbol que `2e9fcc9`, donde está la corrección posterior a `121305ca`. |
| S3 | Partir siempre de la base del arranque. `modules = []` copia las clases recibidas y conservaría premios ya preparados. |
| S3 | Probar una generación sin clases, que hoy no ejecutaría ningún módulo ni exigiría que registre su función. |
| S3 · medición en Windows | El lector exige `/proc` en Linux. En otros sistemas queda la ventana entre comprobar la ruta y abrirla, y fuera de Unix no se detectan los enlaces duros. |
| Próximo cambio de pruebas de kits | Fijar en `muna_uses_the_generation_types` la tabla literal de las otras cuatro clases, en lugar de compararlas con otra carga. |

**Actualización de las filas 15a, 25 de diciembre.** La tabla conserva los puntos tal como se anotaron. La 15a se integró en el [PR #203](https://github.com/GenmuOnline/mu-server/pull/203). Sobre lo que dejó [#202](https://github.com/GenmuOnline/mu-server/pull/202), incorpora tres cambios.

- Prueba la fórmula de XP antes de abrir con un Bull Fighter de nivel 6 y 120 de vida y dados en cero: un jugador de nivel 1 y, por separado, dos de nivel 10 en grupo. Los errores nombran perfil, fase y límite.
- Prepara la [tabla de puntos por nivel](../muna.md#puntos-por-nivel) con el contrato del [PR #21 de MUna](https://github.com/GenmuOnline/MUna/pull/21), revisión `17d5128`.
- Nombra el mundo en el error de un kit que no entra y ajusta las pruebas de plazos de kits señaladas arriba para que no dependan de una máquina descargada.

La publicación en caliente se integró con la 15b. Las [pruebas de recarga](../../../apps/mu-world/tests/behavior/reload.rs) distinguen lo que cambia en línea de lo que requiere reinicio.

## Controles y fallos intermitentes

Comprobar el CI de cada PR y el de `main` por separado. Las suites locales del bloque C pasaron con y sin ofuscación. En la tarea 11 se aislaron los pulsos automáticos de maná y AG en [pruebas que esperan otros paquetes](../../../apps/mu-world/tests/shared/delayed-resources.toml). En la tarea 13, una renovación de registro devolvió `Replaced` en lugar de `Renewed`. La misma prueba pasó al repetirla en serie. La causa no está confirmada.

El [CI de `main` en `832b4f2`][ci] pasó, incluidos el saludo de `mu-login` y las pruebas de `mu-world` sin ofuscación. En la máquina compartida conviene correr una sola verificación completa a la vez y registrar los fallos aunque pasen al repetir.

- **Mundos de prueba.** [El lanzador](../../../apps/mu-world/tests/behavior/program.rs#L57-L112) resuelve la colisión de directorios con la misma etiqueta. Queda sin determinar la causa del vencimiento aislado de `trade::a_full_receiving_backpack_rejects_trade_without_moving_items`. Si se repite, recoger la salida del hijo y los tiempos de escucha y anuncio. La [elección del puerto](../../../apps/mu-world/tests/behavior/support.rs#L12-L17) no garantiza que siga libre al arrancar.
- **Saludo de login.** En `fcd369b`, [el primer intento][fallo] venció leyendo el saludo antes de elegir un mundo lleno. [El reintento][reintento] pasó en el mismo commit. Registrar los tiempos de [preparación y comienzo del servicio](../../../apps/mu-login/src/program.rs#L81-L146) si se repite. No se estableció la causa.
- **Mejoras de pruebas para otro PR.** En el [lanzador](../../../apps/mu-world/tests/behavior/program.rs#L223-L253), acotar la espera del hijo y probar exactamente 64 colisiones con el candidato 65 libre. La subcadena `64 attempts` también coincide con `164 attempts`. Asegurar la limpieza del directorio desde [la reserva](../../../apps/mu-world/tests/behavior/program.rs#L87-L117), incluso si falla la preparación.

[filas]: https://github.com/EmaNLJN/mu-online-reverse-lab/blob/5894d34f5d0ac75c6717aa1c23feb389774ca004/analysis/mydll/evidence/new-packages/server-extracted/Muserver%201.2i%202020/Muserver/data/MonsterSetBase.txt#L295-L303
[lorencia]: https://github.com/EmaNLJN/mu-online-reverse-lab/blob/5894d34f5d0ac75c6717aa1c23feb389774ca004/analysis/mydll/evidence/new-packages/server-extracted/Muserver%201.2i%202020/Muserver/data/MonsterSetBase.txt#L320-L329
[noria]: https://github.com/EmaNLJN/mu-online-reverse-lab/blob/5894d34f5d0ac75c6717aa1c23feb389774ca004/analysis/mydll/evidence/new-packages/server-extracted/Muserver%201.2i%202020/Muserver/data/MonsterSetBase.txt#L343-L349
[dorados]: https://github.com/EmaNLJN/mu-online-reverse-lab/blob/5894d34f5d0ac75c6717aa1c23feb389774ca004/analysis/mydll/evidence/new-packages/server-extracted/Muserver%201.2i%202020/Muserver/data/MonsterSetBase.txt#L2716-L2726
[goblin]: https://github.com/EmaNLJN/mu-online-reverse-lab/blob/5894d34f5d0ac75c6717aa1c23feb389774ca004/analysis/mydll/evidence/new-packages/server-extracted/Muserver%201.2i%202020/Muserver/data/Monster.txt#L54
[dragon]: https://github.com/EmaNLJN/mu-online-reverse-lab/blob/5894d34f5d0ac75c6717aa1c23feb389774ca004/analysis/mydll/evidence/new-packages/server-extracted/Muserver%201.2i%202020/Muserver/data/Monster.txt#L191
[lector]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/0040d790.c#L74-L98
[carga]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/0040cfd0.c#L76-L86
[replica]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/0040cfd0.c#L116-L127
[instala]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/0045e2e0.c#L15-L41
[anuncia]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/004758b0.c#L290-L309
[convierte]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/mydll-gameserver/decompilacion-completa/static/pseudo/0x10007b6e.c#L55-L68
[cliente]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/004c9c60_FUN_004c9c60.c#L26-L49
[modelos]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/005141e0_FUN_005141e0.c#L22-L56
[tabla]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/005141e0_FUN_005141e0.asm#L154-L160
[especial]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/00430c90_FUN_00430c90.c#L365-L375
[camino]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/004077d0.c#L38-L77
[paso]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/00459e80.c#L39-L49
[activacion]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/0045e6c0.c#L75-L84
[posicion]: https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/0040cbb0.c#L21-L54
[decisiones]: https://github.com/GenmuOnline/mu-server/blob/6178fd0b4c49483f2d993859f0787372089e6057/docs/specs/planes/2026-12-22-etapa-4-combate.md#L83-L85
[reinicio]: https://github.com/GenmuOnline/mu-server/blob/6178fd0b4c49483f2d993859f0787372089e6057/docs/specs/planes/2026-12-22-etapa-4-combate.md#L515-L525
[recargas]: https://github.com/GenmuOnline/mu-server/blob/6178fd0b4c49483f2d993859f0787372089e6057/docs/specs/planes/2026-12-22-etapa-4-combate.md#L582-L594
[area]: https://github.com/GenmuOnline/mu-server/blob/6178fd0b4c49483f2d993859f0787372089e6057/docs/specs/planes/2026-12-22-etapa-4-combate.md#L725-L729
[evidencia-area]: https://github.com/GenmuOnline/mu-server/blob/6178fd0b4c49483f2d993859f0787372089e6057/docs/specs/evidencia/etapa-4.md#L632
[grupo]: https://github.com/GenmuOnline/mu-server/blob/6178fd0b4c49483f2d993859f0787372089e6057/docs/specs/evidencia/etapa-4.md#L636
[guardias]: https://github.com/GenmuOnline/mu-server/blob/6178fd0b4c49483f2d993859f0787372089e6057/docs/specs/evidencia/etapa-4.md#L643
[golpe]: https://github.com/GenmuOnline/mu-server/blob/6178fd0b4c49483f2d993859f0787372089e6057/docs/specs/evidencia/etapa-4.md#L281-L282
[opciones]: https://github.com/GenmuOnline/mu-server/blob/6178fd0b4c49483f2d993859f0787372089e6057/docs/specs/evidencia/etapa-4.md#L408
[ci]: https://github.com/GenmuOnline/mu-server/actions/runs/51352900253
[fallo]: https://github.com/GenmuOnline/mu-server/actions/runs/51137802837/job/157925287696#step:14:29
[reintento]: https://github.com/GenmuOnline/mu-server/actions/runs/51137802837/job/157934904639#step:14:15
[pr157]: https://github.com/GenmuOnline/mu-server/pull/157
[pr158]: https://github.com/GenmuOnline/mu-server/pull/158
[pr159]: https://github.com/GenmuOnline/mu-server/pull/159
[pr160]: https://github.com/GenmuOnline/mu-server/pull/160
[pr161]: https://github.com/GenmuOnline/mu-server/pull/161
[pr162]: https://github.com/GenmuOnline/mu-server/pull/162
[pr163]: https://github.com/GenmuOnline/mu-server/pull/163
[pr164]: https://github.com/GenmuOnline/mu-server/pull/164
[pr165]: https://github.com/GenmuOnline/mu-server/pull/165
[pr167]: https://github.com/GenmuOnline/mu-server/pull/167
[limites]: https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/NPC/NonPlayerCharacter.cs#L263-L287
[caminante]: https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/NPC/Monster.cs#L143-L159
[terreno]: https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/GameMapTerrain.cs#L364-L378
[pausa]: https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/NPC/Monster.cs#L307-L318
[pasos]: https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/Walker.cs#L456-L481
[reaparece]: https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/NPC/AttackableNpcBase.cs#L336-L350
