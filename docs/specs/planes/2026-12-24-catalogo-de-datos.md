# Catálogo de datos: ítems y habilidades

> Para ejecutar el plan con agentes, usar `superpowers:subagent-driven-development` o `superpowers:executing-plans` por unidad. Las casillas indican resultados comprobados.

**Estado al 25 de diciembre de 2026.** E0 se integró en [#188](https://github.com/GenmuOnline/mu-server/pull/188). Las comparaciones con `e42459b` y las ramas citadas abajo documentan el punto de partida. El [relevo de combate](2026-12-22-stage-4-handoff.md#por-dónde-seguir) registra las entregas posteriores.

**Objetivo.** El equipo del 1.02i se puede usar y los monstruos lo dejan caer. El operador ajusta ítems, habilidades y botín desde el panel, sin tocar archivos ni esperar una entrega de código.

**Modelo.** Está en [Ítems](../items.md) y [Habilidades](../habilidades.md). Este plan dice en qué orden se construye, qué puede empezar ya y qué decisiones faltan.

**Qué reemplaza.** La [tarea 17](2026-12-22-etapa-4-combate.md#17-completar-el-catálogo-de-ítems-que-caen) de la etapa 4 y la parte de la [tarea 18](2026-12-22-etapa-4-combate.md#18-sortear-el-botín-ordinario-y-el-zen) que llena las listas de ítems. El resto de la etapa sigue en su plan.

## Decisiones del dueño

Todas del 24 de diciembre de 2026.

| Nº | Decisión | Qué cambia en el plan |
|---:|---|---|
| 1 | **Fuente:** manda la tabla del cliente en lo que el jugador ve o el cliente comprueba. Las dos tablas del repack quedan de respaldo, con el motivo de cada decisión. Lo ya publicado no cambia | E8 extrae las tres y exige un motivo por cada valor que se aparta |
| 2 | **Edición:** ítems y habilidades se editan desde el panel, como los monstruos. Es una revisión publicada en PostgreSQL con su editor, en otra página del lanzador de `tools/spot-editor` | Aparecen P1 a P5 |
| 3 | **Qué puede cambiar el panel:** solo lo que el cliente no usa para frenar, es decir daño, defensa, duraciones y todo el botín. Avisa que la pantalla seguirá mostrando otro número. Requisitos, clases y tamaño quedan trabados a la tabla del cliente. Para cambiarlos se reparte un cliente con otra tabla | P4 rechaza un valor trabado, venga de donde venga |
| 4 | **Habilidades aprendidas:** se guardan por clave propia del catálogo. El número del cliente queda como representación del perfil | E1 corrige la migración 0011 antes de publicarla |
| 5 | **Dark Lord:** no tiene la habilidad 18 ni las 19 a 23, como se leyó en los ejecutables descompilados | [Excepción documentada](../habilidades.md#el-dark-lord) |
| 6 | **Equipo que falta:** se puede usar antes de activar la caída. Incluye armaduras, armas de dos manos, ballestas, virotes, báculos, los seis colgantes, las cuatro mascotas y el anillo de transformación | E11 va antes de E10 |
| 7 | **Partidas guardadas:** no hay ninguna base con partidas que conservar donde se haya aplicado la migración de habilidades ni se hayan entregado ítems de los paquetes de la tarea 17 | Las claves nuevas nacen definitivas y nada se convierte |
| 8 | **Siguen vigentes:** la publicación por lotes. Los límites de la cola de experiencia: 256 lugares, 200 ms para la propuesta, 200 ms de ejecución, 4 MiB de memoria y 64 KiB de fuente. Y que MUna reutilice la máquina de Luau en eventos frecuentes | Nada acá. Las dos últimas son de las tareas 14 y 15 y del plan de MUna |

## Qué aprueba este plan

`AGENTS.md` pide preguntar antes de cambiar el esquema, sumar un programa o una dependencia. El merge aprueba esta lista y nada más.

| | |
|---|---|
| **Esquema** | Las catorce tablas de la [revisión publicada](../items.md#la-revisión-publicada) (P1). Después, `content_catalog_sources` e `item_resistances` (E9), tres de botín (E10) y una por sistema para mascotas, colgantes y alas (E11). `item_options` cambia su forma (E6) y `character_skills` nace con `skill_key` (E1). Cada cambio llega en la migración de su unidad |
| **Programas** | `catalog_editor`, que atiende la página como `spot_editor` atiende la de las zonas. Es un ejemplo de `mu-world`, no va en la imagen de Docker. Una orden que genera los archivos de hechos y la exportación. `mu-world --check` |
| **Dependencias y crates** | Ninguna prevista |
| **Datos en el repositorio** | Los hechos de las tres tablas de ítems, de la de habilidades y de la de puertas, con nuestros nombres y el SHA-256 de cada original. Los originales quedan afuera |
| **Archivos que el servidor deja de leer** | `items.toml` y `skills.toml`, desde P2. Quedan como exportación |

**Decisiones de diseño que se aprueban con el documento.** Son propuestas, y cada una se puede objetar en el pull request.

| Tema | Propuesta | Dónde |
|---|---|---|
| Cinco arcos y ballestas | Se tratan como los demás, igual que en el cliente. El original los trata distinto | [Ítems](../items.md#cinco-arcos-y-ballestas-que-cambian) |
| Qué más queda trabado | El nivel base de un ítem. De una habilidad, maná, AG, alcance, espera, tipo de blanco y elemento | [Ítems](../items.md#qué-puede-cambiar-el-panel), [habilidades](../habilidades.md#qué-puede-cambiar-el-panel) |
| Qué más se puede editar | Además de daño y defensa: poder mágico, bloqueo y resistencias. Durabilidad y cantidad máximas, solo hacia arriba | [Ítems](../items.md#qué-puede-cambiar-el-panel) |
| Perfiles de mejora | Cuatro: `standard`, `first_wings`, `second_wings` y `cape` | [Ítems](../items.md#perfiles-de-mejora) |
| Cuándo entra un cambio | En el próximo arranque de cada mundo, y para todos los ejemplares | [Ítems](../items.md#el-arranque-y-qué-pide-reinicio) |
| Retirar | Es dejar de entregar. Lo que ya existe se sigue usando | [Ítems](../items.md#publicar) |
| Botín | Pesos exactos, en lugar de listas llenadas al azar al arrancar | [Ítems](../items.md#qué-dejan-los-monstruos) |
| Requisitos que las ramas no tienen | Fire Slash 596 de fuerza. Soul Barrier 408 de energía. Teleport 88 de energía, en lugar del nivel 17. Las invocaciones, de 30 a 300 de energía. Electric Spike y el aumento crítico, con mando | [Habilidades](../habilidades.md#la-tabla-de-habilidades) |
| Soul Barrier | Los números del servidor original, aunque el cartel del cliente prometa otros | [Habilidades](../habilidades.md#cantidades) |
| Fire Ball | Conserva al Dark Lord en su lista de clases. No tiene efecto | [Habilidades](../habilidades.md#el-dark-lord) |
| Claves nuevas | `increase_critical_damage`, y las de las trece habilidades que no tienen rama | [Habilidades](../habilidades.md#la-tabla-de-habilidades) |
| Alas y mascotas | Su efecto en el combate se conecta en E11. Hoy no se aplica, tampoco el de las Wings of Dragon ya publicadas | [E11](#e11-usar-el-equipo-que-falta) |
| Tope de la lista de habilidades | Los 20 lugares pasan de `skills.toml` al perfil de juego | [Habilidades](../habilidades.md#el-adaptador-de-cada-cliente) |
| Cierre de la etapa 4 | Termina con la caída de ítems (E10). El panel, P4 y P5, no la frena | [Etapa 4](2026-12-22-etapa-4-combate.md#cuándo-está-terminada) |

## Preguntas para el dueño

Ninguna frena E1 a E7 ni P1 a P3.

1. **¿La velocidad de las armas y los guantes queda trabada?** El cliente marca con ella el ritmo de sus golpes. Propongo que sí. Hace falta para P4.
2. **¿Se corrige el nivel de nueve consumibles?** Hoy tienen el precio escrito en lugar del nivel. Corregirlo choca con «lo ya publicado no cambia». Propongo corregirlo: ningún jugador lo ve, y solo lo va a leer la caída. Hace falta para E10.
3. **¿Se aprueban los 23 valores y la lista de qué cae?** Están [abajo, uno por uno](#lo-que-queda-por-decidir-fila-por-fila), con la propuesta. Los valores hacen falta para E9 y la lista para E10.
4. **¿El cliente que se va a repartir trae estas tablas?** Todo el plan toma como referencia un `item.bmd` y un `skill.bmd` con el [SHA-256 anotado](../items.md#fuentes-política-y-decisiones-con-motivo). Con otras tablas cambian los valores, no el modelo. Hace falta para E9.
5. **¿Caen los pergaminos y orbes que todavía nadie puede aprender?** Siete piden una clase evolucionada, y evolucionar no está construido: Teleport Ally, Decay, Ice Storm, Nova, Rageful Blow, Death Stab e Ice Arrow. Dos piden un grupo, Teleport Ally otra vez y Summon. Propongo que caigan como en el 1.02i, cada uno cuando su habilidad esté en el catálogo. Hace falta para E10.
6. **¿Cae el Dark Raven?** Con el nivel 50 ya publicado caería. En la tabla del cliente tiene 0, y el nivel 0 nunca cae. Hace falta para E10.

## Las unidades

El tamaño cuenta líneas escritas a mano, sin los datos generados: **S** hasta 400, **M** hasta 1.200, **L** más. Las letras E son del catálogo y sus reglas. Las P son de la base y del panel.

| Unidad | Qué trae | Espera a | Tamaño |
|---|---|---|---|
| **E0** | Estos documentos | | M, de texto |
| **E1** | La lista de habilidades por clave, con el formato nuevo. Es la rama de la tarea 20 | E0 | M |
| **E2** | Aprender separado de otorgar. Es la rama de la tarea 21 | E1 | S |
| **E3** | Las demás ramas de habilidades con el formato y los números del cliente | E2 | S cada una |
| **E4** | El formato definitivo de los ítems publicados, y los perfiles de mejora | E2 en `main` | M |
| **E5** | Todos los errores juntos | E4 | M |
| **E6** | Una fila por opción. Migración 0013 | E4 | M |
| **E7a** | Las partes de un ítem, y un constructor de ítems de ensayo | E4 | M |
| **E7b** | Las reglas leen la definición y no el número del cliente | E6 y E7a | M |
| **E8a** | Los hechos de las tres fuentes, y la tabla de puertas | | S |
| **E8b** | La política, las decisiones con motivo y la prueba que las exige | E4 y E8a | M |
| **P1** | Las tablas, la lectura y la publicación. En otro pull request, la revisión 1 y la exportación | E6, E7a y las ramas de habilidades | M y M |
| **P2** | El arranque en dos fases, `--check` y el aviso en `reload` | P1 y la tarea 15b | M |
| **P3** | Nadie queda afuera por una fila que el mundo no entiende | | M |
| **E9** | Los datos que faltan, en cuatro pull requests | P2, E7b y E8b | S cada uno |
| **E11** | Usar el equipo que falta, en cuatro partes | E7b. Para cerrar, E9 | L |
| **E10** | Las tablas de botín y la caída de ítems activada. Aparte, su pantalla | E9, E11, P3 y la tarea 18 | M y S |
| **P4** | El editor de ítems, en dos pull requests | P1, P3, E5 y E8a. La importación, E8b. Para usarlo, P2 | L |
| **P5** | El editor de habilidades | P4 | M |

```text
Partidas     P3 ──────────────────────────────────────────────────┐
                                                                  │
Reglas       E1 ─► E2 ─► E4 ─► E6 y E7a ─► E7b ─► E11 ────────────┤
                   │              │                               │
Habilidades        └─► E3 ────────┤                               │
                                  │                               │
Base                              └─► P1 ─► P2 ─► E9 ─────────────┴─► E10: caen ítems
                                      │
Panel                                 └─► P4 ─► P5
```

Es el camino principal. Lo exacto está en la columna «Espera a».

### Qué puede empezar ya

| Cuándo | Qué | Por qué |
|---|---|---|
| **Ya, con el merge de E0** | E1, y detrás E2 y E3, cada una en su rama | Las ramas existen. Falta escribirlas en el formato aprobado |
| **Ya, sin esperar a nadie** | **P3** y **E8a** | P3 arregla un caso que existe hoy: dos mundos con la misma base y catálogos distintos. E8a no toca el servidor |
| **Cuando E2 esté en `main`** | E4 | Las dos cambian [`crates/content/src/items.rs`](../../../crates/content/src/items.rs) |
| **Cuando E4 esté en `main`** | E5, E6, E7a y E8b, en paralelo | Ninguna depende de otra |
| **Cuando E7b esté en `main`** | E11, con ítems de ensayo | Sus reglas no necesitan los datos. Solo los pide para cerrar |

- **El panel no frena la caída.** P4 y P5 corren aparte.
- **E7b va antes que E11.** Al revés, el equipo nuevo se escribiría con números del cliente y habría que rehacerlo.
- **P1 espera a las ramas de habilidades** para nacer completa. Si se demoran, sale con los ítems solos y la caída no espera. Los pergaminos entran después, cada uno con su habilidad.
- **E4 a P2 se publican en el mismo lote.** Si no, una instalación tendría que adaptar su `items.toml` al formato nuevo para después dejar de usarlo.
- **P3 comparte dos archivos con las ramas de habilidades y con la 15b:** `playing.rs` y `characters.rs`. Puede escribirse ya, y conviene integrarla después de E2.

## Las ramas en curso

Estos commits corresponden a la revisión del 24 de diciembre de 2026. Las ramas siguen cambiando. El orden que sigue es una propuesta de integración.

La [rama de la tarea 17](https://github.com/GenmuOnline/mu-server/tree/3d60d370e2036910604f8a6e1f327887f9a8fdf1) está respaldada en GitHub. Sus [25 commits sobre la base de #185](https://github.com/GenmuOnline/mu-server/compare/10aa1f441a25899078eaad43c4d0dbdb5023e5c1...3d60d370e2036910604f8a6e1f327887f9a8fdf1) conservan los lectores, datos y pruebas del primer catálogo. El plan propone reutilizarlos por partes porque el formato de los paquetes del repack difiere del modelo de edición y publicación por revisión. La tarea 18 puede avanzar con Zen y las listas de ítems vacías hasta E10.

| Tarea | Rama y commit | Qué pasa con ella | Qué ajusta |
|---|---|---|---|
| 17 | `feat/droppable-item-catalog` `3d60d37` | Respaldo publicado, fuera de la secuencia de integración | [Se rescata una parte](#qué-se-rescata-de-la-tarea-17) |
| 18 | `feat/monster-loot` `6b94a31` | Se publica con su lógica y el Zen | Las listas de ítems van vacías hasta E10 |
| 19 | `feat/zen-loot-deadlines` `7cdc2bd` | Se publica como está | |
| 20 | `feat/skill-list` `882bfd0` | Es E1 | |
| 21 | `feat/skill-learning` `97e2e8b` | Es E2 | |
| 22 | `feat/targeted-skills` `31db4bf` | E3 | [Tabla de E3](#e3-las-demás-habilidades). Además le queda una parte sin hacer |
| 23 | `feat/area-skills` `8e2499f` | E3 | |
| 24 | `feat/buffs` `593f191` | E3 | |
| 25, invocaciones | `feat/summons` `d629dab` | E3 | Su migración 0012 queda como está |
| 25, teletransporte | `feat/teleport` `2066cf0` | E3 | Las puertas esperan a `gates.toml` (E8a) |
| 15b | `feat/world-rule-reload` `a220e2d` | Sigue igual | P2 va encima |

**Lo que queda de la tarea 22.** Seis habilidades con un blanco: Poison, Meteorite, Lightning, Ice, Power Wave y Fire Burst. Y los [efectos que duran sobre un monstruo](../habilidades.md#los-efectos), que tampoco tienen las ramas 22 y 23: veneno, hielo, empuje, dejar quieto y bajar la defensa. Las casillas de esa tarea ya los piden. Sus pergaminos entran al catálogo cuando esas habilidades existan.

**El número de cada migración se asigna al integrarla.** Hoy la 0011 es de la tarea 20 y la 0012 de la 25. La 0013 queda para las opciones (E6).

### Qué se rescata de la tarea 17

| Qué | Dónde está en `3d60d37` | Lo usa |
|---|---|---|
| Los 355 nombres en inglés, por grupo y número | `crates/content/examples/import_items/keys.txt` | E8a, E9 |
| Los lectores de las tablas del repack | `crates/content/examples/import_items/source.rs` | E8a |
| Las validaciones de un catálogo grande y sus mensajes | `check_item_catalog`, commit `f6d815d` | E5 |
| El tope de niveles por durabilidad | Commit `a8ed220` | E4 |
| Las pruebas de compatibilidad con lo publicado | Pruebas de `crates/content` | E4 |

- **Los dos paquetes no se copian.** Tienen 348 y 363 ítems en el formato descartado, y solo lo que el original deja caer. Quedan como comparación.
- **Antes de cargar un catálogo grande,** E9 tiene que vaciar la salida del proceso hijo en [`tests/behavior/program.rs`](../../../apps/mu-world/tests/behavior/program.rs). Si no, la prueba se cuelga cuando el aviso no entra en la tubería.
- **Una tabla del repack suma dos durabilidades** en 22 armas, la normal y la mágica. Una Explosion Blade Excelente daría 259, que no entra en un byte. La del cliente no tiene ese problema.

## Reglas para todas las unidades

- **Una unidad, una rama, un pull request.** Las que dicen «cuatro partes» son cuatro.
- **Cambiar de forma no cambia una cuenta.** E1 a E7a se cierran comparando con lo de antes. Una prueba que hay que tocar es una diferencia que se explica.
- **Una diferencia con el 1.02i** va a [differences.md](../../differences.md) con su prueba, en el pull request que la crea.
- **Un valor que se aparta de su fuente** lleva su motivo.
- **Todo cambio de datos** viene con la exportación regenerada.
- **Ninguna migración se edita** después de llegar a `main`.

## Habilidades: E1 a E3

### E1. La lista, por clave

**Archivos.** `crates/content/src/skills.rs`, `crates/game/src/skills.rs`, `crates/storage/migrations/0011_character_skills.sql`, `crates/storage/src/characters/skills.rs`, `generations/season-1/content/{skills,classes}.toml`.

**Toca.** La rama de la 20, y detrás todas las de habilidades.

Trae el [formato nuevo](../habilidades.md#una-habilidad) para las tres habilidades de la rama, `skill_key` en la migración 0011, `evolution` en `classes.toml` y el Magic Gladiator en Energy Ball. También corrige lo que la rama escribió en `base-de-datos.md`, que describe `skill_number`.

- [x] Con otro número para Energy Ball en el archivo, el cliente recibe ese número y lo guardado no cambia.
- [x] Una clave guardada que el catálogo no tiene detiene el arranque y se nombra. La misma clave, escrita después de arrancar, no deja afuera a su dueño.
- [x] Un personaje al que se le quitó la clase conserva la fila en su lugar y no la ve en la lista.
- [x] Fuera del adaptador y del catálogo, nadie usa el número de una habilidad.

Integrado a `main` con #190. La revisión publicada en la base es de P1 y P2.

### E2. Aprender separado de otorgar

**Archivos.** `crates/content/src/items.rs`, `crates/game/src/items.rs`, `crates/game/src/skills/learning.rs`, `generations/season-1/content/{items,skills}.toml`.

**Toca.** La rama de la 21. Después de ella, E4.

- [x] Un arma con `teaches_skill` y un pergamino con `grants_skill` son errores de carga que nombran la clave.
- [x] Energy Ball y Triple Shot quedan sin requisito. Fire Ball se aprende con 40 de energía desde el nivel 1.
- [x] Quitar del catálogo el pergamino de una habilidad ya aprendida no detiene el arranque, y quien la tiene la sigue usando.

Verificado en la rama `feat/skill-learning`. Del tercer punto, la tarea 21 probó que el mundo arranca y la habilidad sigue en la lista. La tarea 22 prueba que además se lanza (`casting::a_learned_fire_ball_is_still_cast_after_its_scroll_leaves_the_catalog`).

### E3. Las demás habilidades

Un pull request por rama. Cada una escribe sus habilidades en el formato nuevo y corrige lo de esta tabla. El motivo de cada valor está en [Habilidades](../habilidades.md#decisiones-con-motivo).

| Rama | Qué corrige |
|---|---|
| 22 | `death_stab` queda sin daño base |
| 23 | `twisting_slash`: alcance 2, sin daño base. `power_slash`: 15 de maná, sin AG, alcance 5, sin daño base. `electric_spike`: sin maná, 100 de AG, 340 de mando. `nova`: alcance 6. `fire_slash`: 596 de fuerza, sin daño base. Los seis radios sin evidencia, anotados como elegidos |
| 24 | `defense` por `grants_skill` y no por el número del escudo. `increase_critical_damage` con 300 de mando. `soul_barrier` con 408 de energía. Las cantidades de sus efectos, en la forma común. Fire Ball con la lista de clases de la 20, porque está sobre una versión anterior |
| 25, invocaciones | El maná y la energía del cliente. `summons` por clave de monstruo y no por número de especie |
| 25, teletransporte | 88 de energía, sin nivel. El efecto, con la forma común |

La rama de la 22 ya escribe en el formato nuevo `falling_slash`, `lunge`, `uppercut`, `cyclone`, `slash` y `death_stab`, este sin daño base, con su porcentaje en la [forma común](../habilidades.md#cantidades). Ningún ítem del catálogo las da todavía, así que el arranque avisa por las seis. El catálogo todavía rechaza `bow` con `enemy`. Siguen pendientes las seis habilidades y los efectos de [más arriba](#las-ramas-en-curso).

La rama de la 23 agrega 17 habilidades de área a las 17 anteriores, entre ellas Triple Shot, que ya usaba `listed`. Con las correcciones de la tabla quedan siete habilidades de tipo `around` y dos de tipo `enemy_then_listed`. Los seis radios elegidos figuran con ¹ en la [tabla de habilidades](../habilidades.md#la-tabla-de-habilidades). Ninguna de las 17 nuevas tiene un ítem o una clase que la otorgue. Al integrarla, el arranque avisaba por 31 de las 34. La [tarea 23](2026-12-22-etapa-4-combate.md#23-usar-habilidades-de-área) ya conecta los anuncios y las listas con la sesión.

La [tarea 24](2026-12-22-etapa-4-combate.md#24-aplicar-mejoras-y-curación) conecta las [siete habilidades de apoyo](../habilidades.md#lo-que-trae-la-tarea-24) con la sesión. Usa los números y costos de la tabla. Los ítems que las enseñan u otorgan quedan en [E9](#e9-los-datos). Hasta entonces el arranque avisa por las siete.

De la tarea 25, el teletransporte ya está en el formato nuevo, con 88 de energía, sin nivel, y el efecto `teleport` sobre una celda. Ningún ítem lo enseña todavía, así que el arranque también avisa por él. Las siete invocaciones están escritas en el formato nuevo, con el maná y la energía del cliente y `summons` por clave de monstruo, que se comprueba contra la población. La [tarea 25](2026-12-22-etapa-4-combate.md#25-teletransportarse-e-invocar) ya las conecta con la sesión y avisa a quienes las ven. Con ellas el catálogo tiene 41 habilidades y el arranque avisa por 38. Las puertas esperan a `gates.toml`.

- [ ] Las pruebas de daño, área, mejoras, invocación y traslado dan las mismas cuentas, salvo en los valores de esta tabla.
- [ ] Con las cinco integradas, `skills.toml` tiene 41 habilidades y cada número coincide con [la tabla](../habilidades.md#la-tabla-de-habilidades).
- [ ] `just spot-check` pasa con las 23 especies de la rama de invocaciones, que ya adaptó sus dos pruebas del editor. La integración continua no corre ese control.

## Reglas: E4 a E7

### E4. El formato de los ítems

**Archivos.** `crates/content/src/items.rs`, `crates/game/src/items.rs`, `crates/game/src/items/attributes.rs`, `generations/season-1/content/{items,options,upgrades}.toml`.

**Toca.** Las ramas de habilidades y la 15b, que también cambian `crates/content/src/items.rs`.

Pasa los 28 ítems a la [forma definitiva](../items.md#la-definición): los 27 de hoy y el pergamino de Fire Ball que trae la 21. Suma los [perfiles de mejora](../items.md#perfiles-de-mejora).

- [ ] El catálogo en memoria es igual al anterior en los 28, campo por campo. Si el dueño aprueba corregir los nueve niveles, esa es la única diferencia.
- [ ] Tiendas, kits, pociones y plazos cargan sin cambiar sus archivos.
- [ ] Con ítems de ensayo, las primeras alas y Cape of Lord suben 4 niveles y 3 de defensa por mejora. Las segundas, 5 y 2.
- [ ] Un campo desconocido, una clave repetida o una parte en un lugar que no le corresponde se rechazan con la clave y el campo.

### E5. Todos los errores juntos

**Archivos.** `crates/content/src/`.

**Toca.** Ninguna rama abierta, si E4 ya está.

- [ ] Un archivo con tres errores en tres ítems da tres avisos, cada uno con código, clave y campo.
- [ ] Cada código tiene una prueba que lo provoca.
- [ ] Un mundo con cualquiera de esos errores no arranca, igual que hoy.

### E6. Una fila por opción

**Archivos.** La migración 0013, `crates/storage/src/items/` y `.sqlx/`, `crates/game/src/items.rs`, `apps/mu-world/src/profile/custom_1_02_09/items.rs`.

**Toca.** La 19, que cambia el mismo adaptador.

- [ ] Una base con las [combinaciones de los seis ítems que admiten opciones](../items.md#cómo-se-guarda) se convierte entera. Una fila que la tabla no contempla detiene la migración sin cambiar nada.
- [ ] Para cada ejemplar de ensayo, los atributos y los bytes que recibe el cliente son iguales antes y después.
- [ ] Dos opciones adicionales, o una Excelente junto a una de alas, se rechazan.

### E7a. Las partes

**Archivos.** `crates/game/src/items.rs` y `crates/content/src/items.rs`.

**Toca.** Las ramas 22 a 25, si todavía no están en `main`.

- [ ] Las pruebas que existen pasan sin cambiar un valor esperado.
- [ ] Un casco con daño no se puede construir.
- [ ] Un constructor arma un ítem de ensayo de cada parte. Lo usan las pruebas de E7b y de E11.

### E7b. Las reglas leen la definición

**Archivos.** `crates/game/src/{attributes,ammunition,durability}.rs`, `crates/game/src/{durability,inventory,items,shop}/`, `apps/mu-world/src/presence/`.

**Toca.** Las ramas 22 a 25, que cambian `attributes.rs`.

- [ ] No queda nada de [la lista](#reglas-que-hoy-miran-el-número). Una prueba recorre el código y falla si algo fuera del adaptador y del registro lee el grupo o el número.
- [ ] Un báculo de ensayo pide la misma energía que muestra el cliente.
- [ ] Los [cinco arcos y ballestas](../items.md#cinco-arcos-y-ballestas-que-cambian) gastan munición, calculan su daño y se desgastan como los demás, con sus filas en [differences.md](../../differences.md).
- [ ] Los 28 publicados dan los mismos atributos, desgaste, alcance y precio que antes.

## Datos y base: E8, P1, P2 y E9

### E8. Las fuentes y sus decisiones

**E8a. Los hechos.** Un programa lee las tablas fuera del repositorio, comprueba su SHA-256 y escribe `client.toml`, `vm.toml` y `repack.toml` con nuestros nombres y unidades. De la misma forma sale `gates.toml`. No toca ninguna rama.

- [ ] Un archivo con otro SHA-256 detiene el programa.
- [ ] `client.toml` tiene los 394 ítems y las 73 habilidades con nombre de la tabla del cliente. `gates.toml`, las 125 puertas.
- [ ] Generarlos dos veces da los mismos bytes.

**Las puertas quedan fuera de la revisión y del editor.** El cliente decide con su propia tabla cuándo se pisa una (MuRet `e4b5ed16`, `Client/src/game/Movement/GateCheck.h:9–21`). Mover una solo en el servidor la rompe. Es un archivo más junto a los mapas, y lo espera el teletransporte de la tarea 25.

**E8b. La política.** Trae `decisions.toml` y la prueba que compara el catálogo con los hechos. No toca ninguna rama.

- [ ] Cambiar a mano un número sin escribir su decisión falla en la integración continua, y dice clave, campo y los tres valores.
- [ ] Una decisión que ya no hace falta, porque el valor volvió al de su fuente, también falla.
- [ ] Los valores publicados que no coinciden con el cliente tienen su motivo.

### P1. La revisión publicada

**Archivos.** Una migración con las tablas, `crates/storage/src/content/` y `.sqlx/`, `crates/content/src/`, la orden de exportar.

**Toca.** Ninguna rama abierta, si las de habilidades ya están. La migración sigue el patrón de la [0010](../../../crates/storage/migrations/0010_monster_catalogs.sql).

**Primer pull request: tablas, lectura y publicación.**

- [ ] Un ítem y una habilidad con todos los campos se publican, se leen y son iguales. Un campo olvidado al insertar hace fallar la prueba.
- [ ] Dos personas parten de la misma revisión. Una publica y la otra recibe el conflicto, sin nada escrito.
- [ ] En una clave que un mundo ya usó se rechazan otro tamaño, otro lugar, una opción menos y un máximo más bajo. En una clave sin usar, lo mismo se acepta.
- [ ] Un número repetido, una habilidad inexistente y un rango imposible los rechaza la base, aunque el programa no los mire.

**Segundo: la revisión 1 y la exportación.**

- [ ] La revisión 1 tiene los ítems y habilidades de los archivos de ese día. Con todas las ramas integradas son 28 y 41. Si E8b ya está, lleva también sus decisiones. Si no, las suma E9.
- [ ] Una base vacía con todas las migraciones es igual a la exportación, contra la última revisión.
- [ ] Las [tres reglas de una entrega nuestra](../items.md#la-revisión-inicial-y-las-entregas-siguientes), una prueba para cada una.

### P2. El arranque

**Archivos.** `apps/mu-world/src/program.rs` y `apps/mu-world/src/program/`, `crates/content/src/{generation,shops}.rs`, `crates/content/src/profile/`.

**Toca.** La 15b, las tareas 15a y S2, y la 19 en los plazos.

- [ ] Un mundo arranca sin `items.toml` ni `skills.toml`. Si los encuentra, avisa que no los usa.
- [ ] Una revisión ausente o rota detiene el arranque. Nunca se reemplaza por los archivos.
- [ ] Una tienda, un kit y un plazo que nombran ítems inexistentes salen los tres en el mismo aviso.
- [ ] `mu-world --check` no abre puertos y pasa con un usuario de la base que solo puede leer.
- [ ] Con una revisión más nueva publicada, `reload` avisa y no la aplica. El catálogo en marcha no cambia.
- [ ] El programa del editor de zonas lee las habilidades de la última revisión y rechaza borrar una especie que alguna invoca.
- [ ] `--muna-types` escribe los ítems de la base, y no los de la exportación.

**Dos ajustes que arrastra.** El tope de 20 lugares de la lista de habilidades pasa de `skills.toml` al perfil de juego. Y la casilla de la 15b que edita `items.toml` para subir la durabilidad de `kris` deja de valer, porque ese archivo ya no se lee: pasa a publicar una revisión.

### E9. Los datos

Cuatro pull requests. Cada uno es una migración generada con su exportación y sus decisiones.

| Parte | Trae | Además |
|---|---|---|
| 1 | Armas y escudos | La tabla `content_catalog_sources`. `grants_skill` según [la tabla de habilidades](../habilidades.md#qué-ítem-otorga-cada-una) |
| 2 | Armaduras | El tope del número del cliente sube de 31 a 33, al cargar y al enviar, por Volcano y Sunlight |
| 3 | Alas, mascotas y joyería | `item_resistances` |
| 4 | Pergaminos, orbes, consumibles y joyas | |

**Qué entra (propuesta).** 373 de los 394 ítems de la tabla del cliente:

- Los 356 que traen los paquetes de la tarea 17.
- 17 que esos paquetes no traen, porque el original no los deja caer: las nueve piezas de Volcano y Sunlight, el Horn of Dinorant, seis alas y la Cape of Lord. Necesitan clave nueva.

**Qué queda afuera.** Los otros 21, hasta que una tarea los use:

- De eventos y del asedio: Order (Guardian/Life Stone), Invisibility Cloak, Absolute Weapon of Archangel, Heart, Devil's Invitation, Remedy of Love y Rena.
- Jewel of Bless +1 y Jewel of Soul +1, que son paquetes de joyas. Spirit. Y el Zen, que no es un ítem.
- Horn of Doom y nueve con el nombre en chino, (12, 26), (12, 32–34) y (13, 32–36). No están en la evidencia.

**Una habilidad que no existe frena solo a su ítem.** Un pergamino o un orbe entra cuando su habilidad está en el catálogo. Un arma o una mascota entra igual, y suma `grants_skill` cuando su habilidad existe. Hoy esperarían nueve pergaminos y orbes, por las [trece habilidades sin rama](../habilidades.md#las-trece-que-todavía-no-tienen-rama).

**Toca.** Ninguna rama abierta.

- [ ] La cantidad por familia coincide con la del cliente, menos lo que se dejó afuera con su motivo.
- [ ] Todo valor que se aparta tiene su decisión. De las 23 de [abajo](#lo-que-queda-por-decidir-fila-por-fila) quedan solo las dos de Spirit, que no entra todavía.
- [ ] Las clases de cada pergamino están entre las de su habilidad.
- [ ] Ningún ítem nuevo se entrega todavía: ni cae, ni se vende, ni viene en un kit.

## Partidas y equipo: P3, E11 y E10

### P3. Nadie queda afuera

**Archivos.** `apps/mu-world/src/{playing,characters}.rs`, `crates/game/src/inventory/equipment.rs`, `crates/game/src/inventory.rs`.

**Toca.** Las ramas de habilidades y la 15b, que cambian `playing.rs` y `characters.rs`.

- [ ] Un personaje con un ítem que el mundo no conoce entra. La fila sigue guardada, su lugar está ocupado y el jugador no la ve.
- [ ] El baúl con un ítem desconocido abre con la misma regla.
- [ ] Una fila desconocida no se mueve, no se tira, no se vende y no se comercia.
- [ ] Una pieza puesta a la que se le quitó la clase queda puesta. Una vez sacada, no se vuelve a poner.
- [ ] La lista de personajes muestra el equipo que sí conoce.
- [ ] Una clave desconocida que ya estaba al arrancar detiene el mundo y se nombra, como hoy.

### E11. Usar el equipo que falta

Es la «17 parte 2» completa. Cuatro partes, cada una con su pull request.

| Parte | Trae | Qué falta averiguar |
|---|---|---|
| 1. Armaduras | Casco, armadura, pantalón, guantes y botas, y cómo los ven los demás. Los conjuntos | |
| 2. Manos | Armas de dos manos, ballestas, virotes y báculos | |
| 3. Colgantes y anillo | Los seis colgantes y el anillo de transformación con sus seis disfraces | Los colgantes 25 a 28 ¿suben daño físico o mágico? El servidor solo conoce los dos primeros ([attributes.rs](../../../crates/game/src/attributes.rs#L353-L363)). Hay que leerlo en los descompilados |
| 4. Mascotas y alas | Guardian Angel, Imp, Horn of Uniria y Horn of Dinorant. El efecto de todas las alas | |

**Archivos.** `crates/game/src/inventory/equipment.rs`, `crates/game/src/{attributes,durability}.rs`, `crates/game/src/combat/`, `apps/mu-world/src/profile/custom_1_02_09/items/equipment.rs`, `apps/mu-world/src/world_thread/attack.rs`.

**Toca.** Las ramas 22 a 25, si todavía no están en `main`.

**Hallazgo que resuelve la parte 4.** El modelo de daño ya sabe aplicar alas y mascotas ([damage.rs](../../../crates/game/src/combat/damage.rs#L31-L34)). El mundo no se lo pide: arma cada golpe con la lista de efectos vacía y sin la tasa que ignora la defensa ([attack.rs](../../../apps/mu-world/src/world_thread/attack.rs#L295-L296)). Las Wings of Dragon ya publicadas se equipan y no suman daño ni absorben. Ninguna rama lo cambia.

- [ ] Cada pieza se equipa con sus requisitos, la ven los demás, cuenta en los atributos, se desgasta y se repara.
- [ ] Un arma de dos manos no admite nada en la otra mano. Una ballesta gasta virotes y un arco, flechas.
- [ ] Un báculo suma su poder a la magia. Un conjunto completo da su bono, y mezclado no.
- [ ] Unas alas suben el daño y absorben lo que dice su perfil, también las ya publicadas.
- [ ] Cada mascota hace su efecto ([F109](../evidencia/etapa-4.md#habilidades)) y pierde vida como dice la evidencia ([F112](../evidencia/etapa-4.md#otras-comprobaciones-de-equipo-y-botín)). El Horn of Dinorant otorga Fire Breath, y con su montura y una lanza sale Impale.
- [ ] El anillo cambia la apariencia según su nivel, se gasta con el tiempo y desaparece al agotarse ([F111](../evidencia/etapa-4.md#otras-comprobaciones-de-equipo-y-botín)).
- [ ] El aviso `not-wearable-yet` no aparece para ningún ítem de estas familias.

**El Dinorant se puede usar y no cae.** El original lo excluye de sus listas (F77), y se consigue con mezclas, que son de la etapa 5.

### E10. La caída de ítems

**Archivos.** Las tablas de botín en una migración, `crates/content/src/loot.rs`, `crates/game/src/loot/`, `apps/mu-world/src/world_thread/`.

**Toca.** La 18, que tiene que estar en `main`.

Llena las listas que la tarea 18 dejó vacías, con los [pesos](../items.md#qué-dejan-los-monstruos), y escribe `drops` en cada ítem. La pantalla de botín del panel va en un segundo pull request.

**Comprobaciones que toma E10 del plan de combate**

- [Tarea 18](2026-12-22-etapa-4-combate.md#18-sortear-el-botín-ordinario-y-el-zen), extras con ítem y dos respuestas tardías tras vencer la espera de XP. Queda un ítem y ningún montón. Se cuenta una muerte sin XP, una pérdida de Zen y un descarte.
- Tarea 18, grupo sin elegibles con lista vacía y `party_total = 0`. El ítem conserva al mayor aportante como titular y no cae Zen ni se cuenta una pérdida.
- Tarea 18, ítem válido sin extras al vencer la espera de XP. El ítem sigue disponible y se cuenta una muerte sin XP y ninguna pérdida de Zen.
- [Tarea 19](2026-12-22-etapa-4-combate.md#19-aplicar-prioridad-vida-y-recogida-única), grupo sin elegibles. El ítem conserva su titular y los plazos de la caída y no se cuenta una pérdida de Zen.

- [ ] Un monstruo de nivel 6 solo deja ítems de su lista. Es la comprobación que sale de la tarea 18.
- [ ] En un sorteo largo con dado de ensayo, la proporción de cada tabla y de cada joya es la de los pesos.
- [ ] Una pieza que no se puede equipar y lleva `drops` es un error al publicar.
- [ ] Un ítem caído tiene los plazos de la tarea 19, y al recogerlo queda guardado con su procedencia.
- [ ] Cada ítem que sale en el sorteo se coloca con los plazos de prioridad y vida de la tarea 19. Si no puede colocarse, se registra la caída perdida. Hasta E10, [`draw_zen`](../../../apps/mu-world/src/world_thread/loot.rs#L141) ya cuenta y registra una pérdida si sale un ítem de una tabla poblada.
- [ ] La frecuencia del Zen ordinario baja a la del 1.02i, porque vuelve a depender de que no haya salido un ítem.
- [ ] Un cambio de botín publicado en el panel rige desde el próximo arranque.

## Panel: P4 y P5

### P4. El editor de ítems

**Archivos.** `tools/spot-editor/`, `apps/mu-world/examples/catalog_editor.rs`.

**Toca.** La rama de invocaciones, que cambia dos pruebas de `tools/spot-editor`.

**Primer pull request: lista, ficha, publicar e historial.**

- [ ] Cambiar la defensa de una armadura muestra el valor del cliente, pide un motivo y lo guarda con la revisión.
- [ ] Un requisito distinto se rechaza con `locked-to-client`, también si el pedido no viene del formulario.
- [ ] Ante un conflicto, el borrador se conserva y se puede comparar con la última revisión.
- [ ] Restaurar una revisión vieja conserva, retiradas, las claves que algún mundo usó después.
- [ ] La página de las zonas funciona igual que antes.

**Segundo: importar desde las fuentes.**

- [ ] Un ítem que falta se propone con los valores del cliente. Donde el cliente no trae el dato y las dos tablas del repack difieren, queda vacío hasta que alguien elija y escriba el motivo.
- [ ] Un ítem ya publicado conserva lo suyo, y la diferencia se acepta campo por campo.

**Una instalación que haya cambiado su `items.toml`** necesita este editor antes de actualizarse a P2, para cargar sus cambios.

### P5. El editor de habilidades

**Archivos.** Los de P4.

- [ ] La ficha dice qué ítems la enseñan y cuáles la otorgan.
- [ ] Daño, porcentajes, cantidades, duraciones y radios se cambian. Maná, AG, alcance, requisitos y clases se rechazan.
- [ ] Quitar el último ítem que la enseña avisa y deja publicar.
- [ ] Borrar una habilidad que alguien aprendió se rechaza y propone retirarla.

## Riesgos

| Riesgo | Cómo se acota |
|---|---|
| Una publicación mala no se nota hasta reiniciar | El editor valida con el mismo código del mundo y contra los archivos instalados. `--check` antes de reiniciar. La salida es publicar de nuevo la anterior |
| Una clave mal escrita queda para siempre | Se corrige mientras ningún mundo haya arrancado con ella. Las claves nuevas se listan aparte antes de confirmar |
| Mundos de la misma base con revisiones distintas | El número en el registro de arranque y en `status`. P3 para lo que cruza de un mundo a otro |
| Un campo que se pierde al guardar | La inserción de monstruos escribe las columnas a mano ([statements.rs](../../../crates/storage/src/population/statements.rs#L37-L60)). Una prueba publica todos los campos y los compara |
| Una entrega nuestra pisa lo que cambió el operador | Una corrección solo cambia un valor que siga siendo el que entregamos |
| Los módulos y las entregas de inicio de cada mundo, que el editor no ve | `--check` en ese mundo. Una clave en uso se retira y no se borra |
| Se reparte un cliente con otra tabla | La pregunta 4. El SHA-256 queda en la revisión |
| Las ramas de habilidades se demoran | P1 sale con los ítems solos |

## Lo que queda por decidir, fila por fila

Se decide con el pull request de datos que lo usa. «VM» es la tabla de la máquina virtual y «Repack» la del repack extraído. Salen de comparar 3.166 valores de los 375 ítems presentes en las tres tablas.

### Valores

Son 23: los 22 de ítems en los que el cliente no coincide con ninguna de las otras dos, y el daño de Nova.

| Ítem o habilidad | Campo | VM | Repack | Cliente | Propuesta |
|---|---|---:|---:|---:|---|
| Xin Hua | Nivel | 116 | 140 | 150 | 150 |
| Solei Scepter | Durabilidad | 100 | 100 | 95 | 95 |
| Solei Scepter | Fuerza y agilidad, dos factores | 99 y 48 | 116 y 21 | 80 y 15 | 80 y 15 |
| Guantes Thunder Hawk, Dragon Knight, Venom Mist y Sylphid Ray | Velocidad, cuatro valores | 6 | 0 | 7 | 7 |
| Guantes Dark Master | Velocidad | 5 | 0 | 4 | 4 |
| Jewel of Chaos | Clases | Todas menos Dark Lord | Igual | Todas | No lleva `classes` |
| Dark Horse | Clases | Magic Gladiator y Dark Lord | Ninguna | Dark Lord | Dark Lord |
| Dark Raven | Clases | Magic Gladiator y Dark Lord | Ninguna | Todas | Dark Lord, como está publicado |
| Spirit | Clases | Todas | Ninguna | Dark Lord | No lleva `classes` |
| Spirit | Durabilidad | 255 | 255 | 0 | Unidad suelta |
| Ring of Fire, Ring of Wind, Pendant of Wind, of Water y of Ability | Resistencias, cinco valores | Distintas | Distintas | Un elemento cada uno. Ability, ninguno | La del cliente |
| Siege Potion | Nivel | 100 | 40 | 0 | No cae |
| Jewel of Creation | Nivel | 30 | 75 | 78 | 78. OpenMU usa 72 |
| Jewel of Guardian | Valor | 0 | 0 | 75 | Sin precio hasta su tarea |
| Nova | Daño | 350 | 250 | 0 | 250, el de la rama de la tarea 23. El panel lo puede cambiar |

Otros siete valores que tampoco coincidían desaparecen: eran la energía de siete pergaminos y orbes, y ahora está en la habilidad.

### Qué cae

La marca de caída es distinta entre las dos tablas del repack en 29 ítems. El cliente no la trae, así que se comparó con OpenMU.

| Propuesta | Ítems |
|---|---|
| **No caen,** como en el repack extraído y en OpenMU | Chaos Dragon Axe, Bolt, Arrow, Chaos Lightning Staff |
| **Caen,** como en el repack extraído y en OpenMU | Sylphid Ray Helm, Horn of Uniria, Ring of Fire, of Earth, of Wind y of Magic, Pendant of Ice, of Wind, of Water y of Ability, Antidote, Town Portal Scroll |
| **No caen por la lista general,** como en la máquina virtual. OpenMU no los marca o usa otra regla | Fruit, Scroll of Archangel, Blood Bone, Wizard's Ring, Armor of Guardsman, Siege Potion, Box of Luck, Devil's Eye, Devil's Key, Lost Map, Symbol of Kundun, Jewel of Guardian |
| **Cae con su propia regla** ([F76](../evidencia/etapa-4.md#ítems-y-zen-de-monstruos)) | Transformation Ring, según el nivel del monstruo |

- Horn of Uniria y Town Portal Scroll entran además por las excepciones de F77.
- Devil's Eye y Devil's Key salen solo con su evento activo.
- Scroll of the Emperor, Broken Sword, Tear of Elf y Soul Shard of Wizard tienen la marca en las dos tablas y nivel 0. F76 excluye el nivel 0, así que tampoco caen.

### Un requisito que cambia según el archivo

La tabla del cliente en uso pide nivel 0 donde otras dos copias de la misma carpeta, `item.bmd.bak` e `itemtest.bmd`, piden 380. Son Bone Blade, Explosion Blade, Solei Scepter, Sylph Wind Bow y Grand Viper Staff, y los conjuntos Dragon Knight, Venom Mist, Sylphid Ray, Volcano y Sunlight. Los demás números son iguales. Rige la tabla en uso. Es el motivo práctico de la pregunta 4.

## Reglas que hoy miran el número

Es la lista de lo que hoy se decide por grupo y número fuera del adaptador, y del dato que lo reemplaza. E7a crea las partes y E7b cambia las reglas. Las líneas sin ruta son de `crates/game/src/`.

| Qué decide hoy por número | Dónde | Qué dato lo reemplaza |
|---|---|---|
| Arco en la izquierda: (4, 0–6) y (4, 17) para el daño y las flechas. Para el alcance se suman (4, 20) y (4, 21). Para el desgaste queda afuera (4, 17) | `attributes.rs:275–277, 407, 422, 441, 544`, `ammunition.rs:54–56`, `durability.rs:232` | `family = "bow"` |
| Ballesta en la derecha: (4, 8–14) y (4, 16), y desde (4, 18) según la regla. Son cuatro listas distintas | `attributes.rs:406, 426, 441, 546`, `ammunition.rs:58–60`, `durability.rs:236` | `family = "crossbow"` |
| Lanza, cuerpo a cuerpo y arma, por grupo | `attributes.rs:410, 419, 425, 487, 569` | `family` |
| Flecha y virote | `attributes.rs:305–307, 545–553`, `ammunition.rs:10–11, 50–60`, `durability.rs:287` | `ammunition` |
| Qué sube el adicional, y el bit que lo alterna | `attributes.rs:327–343, 674, 684`, `durability/hits.rs:104` | Las opciones `additional_*` |
| Colgante, y cuál da magia | `attributes.rs:354, 363, 522` | `equip = "pendant"` y su parte |
| Báculo | `attributes.rs:522`, `durability.rs:216, 238` | `family = "staff"` |
| Escudo, y si cuentan sus opciones Excelentes (número menor que 16) | `attributes.rs:518, 597`, `durability.rs:285, 294, 395` | La parte `shield`. El corte en 16, como decisión anotada |
| Horn of Dinorant y Guardian Angel | `attributes.rs:366, 648, 664` | La parte `companion` |
| Anillo de transformación, niveles 3 y 5 | `attributes.rs:626, 633, 642`, `durability.rs:336, 343` | Una definición por disfraz, con su efecto |
| Crystal Sword (2, 5) | `attributes.rs:636` | Un efecto en ese ítem |
| Segundas alas (12, 3–6) | `attributes.rs:657`, `shop/purchase.rs:34, 47` | `profile = "second_wings"` |
| Conjunto por igualdad de número, y los dos que cuentan para el Magic Gladiator | `attributes.rs:706–731`, `set_numbers` en [classes.toml](../../../generations/season-1/content/classes.toml) | `set` en la armadura, y `sets` por nombre en la clase |
| Desgaste por familia | `durability.rs:212–240, 281–302, 394–406` | `family` y las partes |
| Qué se puede reparar | `durability/repair.rs:136–141` | Lo que tiene `durability`. Por eso el anillo de transformación usa `life`: se gasta con el tiempo y no se repara |
| Escala de la energía | `items/attributes.rs:120` | `energy_factor` en la escala del cliente |
| Desgaste de las mascotas 0 a 3, por posición | [wear.toml](../../../generations/season-1/content/wear.toml) | La parte `companion` |
| Familia para el precio, y descuento de las armas de una mano | `shop/purchase.rs:41–51, 107–110` | `equip` y `two_handed` |
| Armas con habilidad que suben el precio, y las dos que la traen siempre | `shop/purchase.rs:118–130` | `grants_skill`. Bone Blade y Sylph Wind Bow, con una marca |
| Caja que no se tira (14, 11) | `apps/mu-world/src/presence/ground.rs:758`, `apps/mu-world/src/presence/death.rs:598` | Una marca en el ítem |
| Lo que compra la tienda: solo Kris y Small Axe sin mejora | `apps/mu-world/src/presence/shop.rs:360–370` | Una regla de precio, con su tarea |
| Quién usa dos armas, por nombre de clase | `inventory/equipment.rs:108` | `dual_wield_percent`, que ya existe |
