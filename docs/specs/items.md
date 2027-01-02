# Ítems

2026-12-24. **Modelo integrado en [#188](https://github.com/GenmuOnline/mu-server/pull/188).** Parte del modelo aprobado el 2026-12-16 y le suma las decisiones del dueño del 2026-12-24. Las [habilidades](habilidades.md) siguen el mismo criterio en su documento. El [plan del catálogo de datos](planes/2026-12-24-catalogo-de-datos.md) dice en qué orden se construye, qué puede empezar ya y qué preguntas quedan.

- **«A implementar (E6)»** marca lo que todavía no existe y nombra la unidad del plan que lo trae. Lo que no lleva esa marca ya funciona. Las líneas citadas del servidor son de `e42459b`.
- **El panel** es la página local de [`tools/spot-editor`](../../tools/spot-editor/README.md), que hoy edita monstruos y zonas. Ítems y habilidades van a ser otra página del mismo lanzador. La pantalla de consola de `mu-login` solo muestra su estado.
- **La revisión del catálogo** es una publicación numerada en PostgreSQL. **La revisión de reglas** es la que `reload` y `muna apply` preparan en la memoria de un mundo. Son cosas distintas y se nombran completas.

## Qué funciona hoy y qué falta

| Pieza | Hoy | A implementar |
|---|---|---|
| Nombre propio de cada ítem | Funciona, y es lo que guarda la base ([items.rs](../../crates/game/src/items.rs#L313-L325)) | |
| Grupo y número del cliente | Están en la definición. Los usa el adaptador, y también [varias reglas de juego](planes/2026-12-24-catalogo-de-datos.md#reglas-que-hoy-miran-el-número) | Que los lea solo el adaptador (E7b) |
| Lugar, manos y tipo de arma | Un solo campo con siete valores ([items.rs](../../crates/game/src/items.rs#L29-L46)) | Lugar, partes y familias (E4, E7a) |
| Opciones | Cinco tipos ([items.rs](../../crates/game/src/items.rs#L83-L96)). Las seis Excelentes se guardan juntas, como un número | Una fila por opción, con clave propia (E6) |
| Mejora por nivel | Una tabla de durabilidad para todos ([items.rs](../../crates/game/src/items.rs#L98-L105)) y excepciones escritas en las cuentas | Perfiles con nombre (E4) |
| Fuente que lee el servidor | `items.toml`, una vez al arrancar ([generation.rs](../../crates/content/src/generation.rs#L148)) | La última revisión publicada (P1, P2) |
| Validación | Corta en el primer error ([items.rs](../../crates/content/src/items.rs#L103-L128)) | Todos los errores juntos (E5) |
| Protección de lo entregado | Un registro permanente de tamaño e identidad ([catalog.rs](../../crates/storage/src/catalog.rs#L43-L74)), y una comparación que usa solo la recarga de archivos ([items.rs](../../crates/game/src/items.rs#L376-L387)) | La misma comparación al publicar (P1) |
| Un ítem que el mundo no conoce | El personaje no puede entrar ([playing.rs](../../apps/mu-world/src/playing.rs#L305-L332)) | Entra, y la fila se conserva (P3) |
| Qué se puede equipar | Armas de una mano, arcos, flechas, escudos, alas, Dark Raven y anillos ([equipment.rs](../../crates/game/src/inventory/equipment.rs#L102-L111)) | Armaduras, dos manos, ballestas, virotes, báculos, colgantes, mascotas y anillo de transformación (E11) |
| Ítems que dejan los monstruos | Ninguno | Las tablas de botín (E10) |
| Editor | De monstruos y zonas | De ítems (P4) y de habilidades (P5) |

## Decisiones

### Del 2026-12-16, siguen vigentes

Contestaron por separado [Fable](consultas/items-fable.md) y [Astra](consultas/items-astra.md), con la [misma pregunta](consultas/items-pregunta.md).

1. **Son tres cosas separadas:** qué es el ítem (una Kris), qué tiene este ejemplar (+7, suerte) y cómo lo ve el cliente (grupo 0, número 0).
2. **Cada ítem tiene un nombre propio y estable.** El grupo y el número quedan para hablar con el cliente.
3. **Si el nivel cambia qué es, son ítems distintos.** Box of Luck y Box of Kundun +1 comparten número en el cliente. Acá son dos.
4. **Un efecto es atributo, operación y valor.** La lista de atributos está en Rust, para que un nombre mal escrito falle al cargar. Un atributo con un significado nuevo necesita Rust.
5. **Lo especial son partes** que tiene quien las necesita. No hay columnas vacías en todos.
6. **Usar un ítem elige una acción de Rust y le da sus números.** Una poción chica y una grande son la misma acción.
7. **Lo calculado no se guarda.** Daño, defensa y requisitos salen de la definición.
8. **Lo que el cliente no puede mostrar no se carga.** El 1.02i no tiene dónde llevar engarces.
9. **Cada opción de un ejemplar es una fila.** La base puede impedir una repetida y contestar quién tiene tal ítem. Un sistema nuevo trae su tabla.
10. **El daño y la defensa tienen campo propio,** porque tienen reglas propias.
11. **Cambiar el tamaño de un ítem ya entregado pide una migración.** Es lo que menos puede perder.
12. **Los paquetes de otra season llegan con el segundo paquete.**

**Una cambió.** Aquel día se eligió TOML y no la base, porque OpenMU ya corregía sus datos con cientos de actualizaciones de base. Ahora la fuente es PostgreSQL, para poder editar desde el panel. El motivo de entonces se atiende con dos reglas: una corrección nuestra [solo cambia un valor que siga siendo el que entregamos](#la-revisión-inicial-y-las-entregas-siguientes), y una [exportación a TOML](#los-archivos-toml-son-una-exportación) muestra en cada pull request qué datos cambian.

### Del 2026-12-24

| Decisión del dueño | Por qué | Dónde se aplica |
|---|---|---|
| La tabla del cliente manda en lo que el jugador ve o el cliente comprueba. Las dos tablas del repack quedan de respaldo, con el motivo de cada decisión. Lo ya publicado no cambia | El cliente comprueba con su tabla antes de mandar el pedido. Si el servidor pide más, el jugador ve que cumple y lo rechazan | [Fuentes](#fuentes-política-y-decisiones-con-motivo) |
| Ítems y habilidades se editan desde el panel, como los monstruos | Balancear sin esperar una entrega de código | [Revisión publicada](#la-revisión-publicada), [editor](#el-editor) |
| El panel cambia solo lo que el cliente no usa para frenar, y avisa que la pantalla seguirá mostrando otro número. Requisitos, clases y tamaño quedan trabados a la tabla del cliente | Un requisito distinto deja al jugador sin poder equipar, o al servidor rechazando lo que la pantalla permite | [Qué puede cambiar el panel](#qué-puede-cambiar-el-panel) |
| El equipo que falta se puede usar antes de que los monstruos empiecen a dejar ítems | Las piezas que hoy no se pueden equipar son entre el 49 % y el 70 % de lo que caería. Sacarlas de la lista haría caer las joyas al doble o más | [Plan, E11 y E10](planes/2026-12-24-catalogo-de-datos.md#las-unidades) |
| No hay partidas que conservar con ítems de los paquetes de la tarea 17 | Nadie los publicó | Las claves nuevas nacen con su forma definitiva |

Las demás decisiones de ese día están en el [plan](planes/2026-12-24-catalogo-de-datos.md#decisiones-del-dueño) y en [habilidades](habilidades.md#decisiones-del-2026-12-24).

## Tres cosas separadas

| | Qué dice | Dónde vive | Ejemplo |
|---|---|---|---|
| **Definición** | Qué es | Catálogo | `kris`: espada de una mano, 1×2, daño 6 a 11 |
| **Ejemplar** | Qué tiene este | Tablas `items` e `item_options` | `kris`, nivel 7, durabilidad 20, con suerte |
| **Representación** | Cómo lo muestra un cliente | Catálogo, una por perfil de cliente | Grupo 0, número 0 en `custom-1.02.09` |

### La clave

- **Se escribe en inglés, con minúsculas, números y guion bajo,** y empieza con una letra ([items.rs](../../crates/game/src/items.rs#L314-L319)).
- **No cambia nunca,** tampoco entre generaciones. Si otra versión muestra la misma espada con otro número, cambia la representación.
- **Una clave que algún mundo ya usó no se borra. Se retira.** Mientras ningún mundo haya arrancado con ella, se corrige o se borra. Renombrar una clave usada pide una migración que cambie a la vez ejemplares, historial y registro.
- **Dos definiciones no pueden ocupar el mismo grupo, número y nivel.** Un ítem sin nivel fijo ocupa desde 0 hasta su nivel máximo. Con nivel fijo ocupa ese solo y no se mejora ([items.rs](../../crates/game/src/items.rs#L323-L340)). Por eso conviven `arrow` y `arrow_plus_4`.
- **Una fila de una tabla externa se reconoce por grupo y número, nunca por nombre.** El cliente escribe «Horn of Unilia» y llama «Ring of Ice» a un colgante.

## La definición

A implementar (E4 los ítems publicados, E9 los demás). Así se escribe un ítem. La Kris y las Wings of Dragon llevan sus valores publicados, y los demás los de la tabla del cliente.

```toml
[items.kris]
client = { group = 0, number = 0 }
size = [1, 2]
classes = "all"
base_level = 6
drops = "equipment"
requires = { strength_factor = 39, agility_factor = 39 }
equip = "right_hand"
weapon = { family = "sword", damage = [6, 11], attack_speed = 50 }
durability = 20
upgrade = { profile = "standard", max = 13 }
options = ["luck", "additional_damage", "excellent_weapon"]

[items.arrow_viper_bow]
client = { group = 4, number = 20 }
size = [2, 4]
classes = ["muse_elf"]
base_level = 135
drops = "equipment"
requires = { strength_factor = 52, agility_factor = 245 }
equip = "left_hand"
weapon = { family = "bow", two_handed = true, damage = [166, 190], attack_speed = 45 }
durability = 86
upgrade = { profile = "standard", max = 13 }
options = ["luck", "additional_damage", "excellent_weapon"]
grants_skill = "triple_shot"

[items.dragon_helm]
client = { group = 7, number = 1 }
size = [2, 2]
classes = ["dark_knight"]
base_level = 57
drops = "equipment"
requires = { strength_factor = 120, agility_factor = 30 }
equip = "helm"
armor = { defense = 24, set = "dragon" }
durability = 68
upgrade = { profile = "standard", max = 13 }
options = ["luck", "additional_defense", "excellent_armor"]

[items.wings_of_dragon]
client = { group = 12, number = 5 }
size = [3, 3]
classes = ["blade_knight", "dark_lord"]
base_level = 150
requires = { level = 215 }
equip = "wings"
armor = { defense = 30 }
wings = { damage_increase_percent = 32, damage_absorb_percent = 25 }
durability = 210
upgrade = { profile = "second_wings", max = 13 }
options = ["luck", "additional_life_recovery", "additional_damage", "second_wings"]

[items.scroll_of_fire_ball]
client = { group = 15, number = 3 }
size = [1, 2]
classes = ["dark_wizard", "magic_gladiator"]
base_level = 5
drops = "scroll"
teaches_skill = "fire_ball"

[items.box_of_kundun_1]
client = { group = 14, number = 11, level = 8 }
size = [1, 1]
```

**Cinco reglas de forma**

1. Un campo tiene un solo significado.
2. La unidad va en el nombre: `_factor`, `_percent`, `_divisor`, `seconds`. Un valor final no lleva sufijo.
3. Lo que se puede deducir no se escribe. Que una habilidad se aprenda o venga con el equipo sale de los ítems que la enseñan u otorgan.
4. Lo que se decide se escribe siempre. Si `drops` falta, el ítem no cae.
5. Un campo entra con la regla que lo usa.

| Campo | Qué dice | Regla | Entra en |
|---|---|---|---|
| Clave | El nombre propio | [Arriba](#la-clave) | Ya |
| `client` | Grupo, número y nivel fijo si lo tiene | Lo lee solo el [adaptador](#el-adaptador-de-cada-cliente) | Ya |
| `size` | Ancho y alto, de 1 a 8 | No cambia en una clave usada | Ya |
| `classes` | `"all"` o una lista | Obligatorio con `equip` o `teaches_skill`, y prohibido sin ellos. `dark_knight` incluye a su evolución. `blade_knight` la exige. Igual con `soul_master` y `muse_elf` | E4 |
| `base_level` | Nivel de las fórmulas, el precio y la caída, de 0 a 255 | Al menos 1 con `drops`, `weapon` o `armor` | Ya |
| `drops` | La [tabla de botín](#qué-dejan-los-monstruos) a la que pertenece | Ausente, no cae | E10 |
| `requires` | `level`, `strength_factor`, `agility_factor`, `energy_factor` | Solo con `equip`. `level` es el valor en +0. Los factores usan la escala del cliente, [explicada abajo](#las-dos-cuentas-de-requisitos). Ningún ítem equipable del cliente pide vitalidad ni mando | E4 |
| `equip` | El lugar: `right_hand`, `left_hand`, `helm`, `armor`, `pants`, `gloves`, `boots`, `wings`, `companion`, `pendant`, `ring` | Dice el lugar y nada más. Una clase que usa dos armas puede llevar en la izquierda una `right_hand` de una mano | E4, E11 |
| `weapon` | `family`, `two_handed`, `damage`, `attack_speed`, `magic_power` | Solo en las manos. Familias: `sword`, `axe`, `mace`, `scepter`, `spear`, `bow`, `crossbow`, `staff`. Un báculo exige `magic_power`. También lo tienen siete cetros y tres espadas | E4, E7a |
| `ammunition` | `"arrow"` o `"bolt"` | Va en la mano contraria a su arma, y excluye `weapon` | E7a |
| `armor` | `defense`, `set`, y `attack_speed` en los guantes | `set` va de casco a botas, con una pieza por lugar. Los conjuntos del Magic Gladiator no tienen casco | E4, E7a, E11 |
| `shield` | `blocking` | Solo en `left_hand`, con `armor` y sin `weapon` | E4 |
| `companion`, `pendant`, `wings` | Una parte por sistema, con los números que usa su regla | Solo en su lugar. El Dark Raven va en `left_hand` con `life`, y no necesita parte todavía | E11 |
| `resistances` | `{ ice = 1 }`, con `ice`, `poison`, `lightning`, `fire`, `earth`, `wind`, `water` | Por nombre y no por posición | E9 |
| `durability`, `quantity`, `life` | Desgaste, unidades o vida, de 1 a 255 | Una sola, o ninguna. Sin ninguna es una unidad suelta. Solo se repara lo que tiene `durability` | E4 |
| `upgrade` | El [perfil](#perfiles-de-mejora) y el nivel máximo | Prohibido con nivel fijo. En el nivel máximo la durabilidad tiene que entrar en un byte | E4 |
| `options` | Las [opciones](#opciones) o grupos que admite | Solo con `equip` | E4, E6 |
| `grants_skill` | La habilidad que da el equipo | Solo con `equip`. Permite que el ejemplar traiga la opción `skill` | E2 |
| `teaches_skill` | La habilidad que se aprende al usarlo | Solo sin `equip`. El ítem se gasta | E2 |
| `on_use`, `on_drop` | Una acción de una lista cerrada en Rust | Decisión 6 del 16 de diciembre | Con su tarea |

`durability`, `quantity` y `life` se guardan en la misma columna `items.durability`, que no cambia. La definición dice qué cuenta ese número. Coinciden con el `condition.kind` de [contratos-lua-items.md](contratos-lua-items.md#datos-y-respuestas).

En memoria, el lugar y sus partes forman un tipo por lugar, así «casco con daño» no se puede construir.

**Qué cambia respecto de lo aprobado el 16 de diciembre**

| Aprobado | Ahora | Por qué |
|---|---|---|
| `equip = "one_hand"` | `equip = "right_hand"` y `two_handed` en `weapon` | Lugar, manos y familia eran un solo campo |
| `requires = { strength = 40 }` | `strength_factor = 40` | El jugador no ve 40. En una Kris +0 ve 27, que sale del factor y del nivel |
| `[options.excellent_weapon.attack_speed]` | `[options.excellent_attack_speed]`, con `group` | `item_options` guarda una sola palabra |
| `profile = "weapon"` | `profile = "standard"` | Armas, armaduras y escudos ganan la misma durabilidad y piden los mismos niveles |
| `pet` | `companion` | Es el nombre que ya usa [`wear.toml`](../../generations/season-1/content/wear.toml) |
| Sin nivel base, caída ni habilidad | `base_level`, `drops`, `grants_skill`, `teaches_skill` | Los usan las fórmulas, el botín y el aprendizaje |

### Las dos cuentas de requisitos

El cliente calcula `nivel × factor × 3 / 100 + 20` (MuRet `e4b5ed16`, `Client/src/game/Kernel/ItemState.cpp:243–274`). El servidor calcula `factor × nivel / 100 × 3 + 20`, que divide antes de multiplicar ([attributes.rs](../../crates/game/src/items/attributes.rs#L140-L145)). El nivel es el base, más 25 si la pieza es Excelente y más 3 por mejora. **Con el mismo factor, el servidor nunca pide más de lo que el cliente muestra.** Para una Kris +0 con factor 40, el cliente muestra 27 y el servidor pide 26.

La energía es la excepción: el servidor usa otra escala, `× 3 / 10` ([attributes.rs](../../crates/game/src/items/attributes.rs#L116-L121)), y el cliente `× 4 / 100`. Ningún ítem publicado pide energía. A implementar (E7b): la del cliente, con su fila en [differences.md](../differences.md).

## Opciones

Desde E6, `item_options` guarda una fila por nombre, con el grado de la opción adicional o 1 para las demás. El catálogo y el adaptador conservan las reglas y bytes vigentes. La configuración de efectos que sigue corresponde a la revisión publicada.

```toml
[options.excellent_attack_speed]
kind = "excellent"
group = "excellent_weapon"
client_bit = 2
effects = [{ attribute = "attack_speed", operation = "add", value = 7 }]

[options.wing_maximum_life]
kind = "wings"
group = "second_wings"
client_bit = 0
effects = [{ attribute = "maximum_life", operation = "add", value = { base = 50, per_item_level = 5 } }]
```

- **`kind` es una lista cerrada en Rust:** `skill`, `luck`, `additional`, `excellent`, `wings`. Decide en qué orden se sortea, cuántas entran y cómo viaja.
- **`group`** permite escribir un nombre en el ítem en lugar de seis. Una opción sin `group` forma un grupo con su mismo nombre.
- **Un ejemplar tiene como máximo una opción `additional`.** Un ítem admite un solo grupo `excellent` o `wings`, porque comparten el byte del cliente. Tener una `excellent` es lo que hace Excelente a la pieza.
- **`client_bit`** es la representación, y la lee solo el adaptador.
- **`value`** es un número por grado, o una cantidad con fórmula como las de las [habilidades](habilidades.md#cantidades).
- **El orden y los redondeos siguen en Rust.** Los datos dicen cuánto, no cuándo.

| Clave | Grupo | Bit | Qué da | Evidencia |
|---|---|---:|---|---|
| `skill` | | | El ejemplar puede usar la habilidad que otorga su definición | |
| `luck` | | | +4 puntos de probabilidad de golpe crítico | F120 |
| `additional_damage` | | | +4 de daño por grado | F120 |
| `additional_wizardry` | | | +4 de magia por grado | F120 |
| `additional_defense` | | | +4 de defensa por grado | F120 |
| `additional_blocking` | | | +5 de bloqueo por grado | F120 |
| `additional_life_recovery` | | | 1 % de la vida máxima por grado en cada turno de recuperación | F32, F120 |
| `excellent_mana_per_kill` | `excellent_weapon` | 0 | Un octavo del maná máximo por baja | F33, F122 |
| `excellent_life_per_kill` | `excellent_weapon` | 1 | Un octavo de la vida máxima por baja | F33, F122 |
| `excellent_attack_speed` | `excellent_weapon` | 2 | +7 de velocidad de ataque | F122, F124 |
| `excellent_damage_percent` | `excellent_weapon` | 3 | +2 % de daño | F122 |
| `excellent_damage_by_level` | `excellent_weapon` | 4 | +1 de daño cada 20 niveles del personaje | F122 |
| `excellent_rate` | `excellent_weapon` | 5 | +10 puntos de probabilidad de golpe Excelente | F122 |
| `excellent_zen` | `excellent_armor` | 0 | +40 % de Zen de los monstruos | F123 |
| `excellent_blocking` | `excellent_armor` | 1 | +10 % de bloqueo | F123 |
| `excellent_reflect` | `excellent_armor` | 2 | Devuelve 5 % del daño | F123 |
| `excellent_damage_reduction` | `excellent_armor` | 3 | Reduce 4 % del daño | F123 |
| `excellent_maximum_mana` | `excellent_armor` | 4 | +4 % de maná máximo | F123 |
| `excellent_maximum_life` | `excellent_armor` | 5 | +4 % de vida máxima | F123 |
| `wing_maximum_life` | `second_wings` | 0 | +50 de vida y 5 más por nivel del ítem | F121 |
| `wing_maximum_mana` | `second_wings` | 1 | +50 de maná y 5 más por nivel del ítem | F121 |
| `wing_ignore_defense` | `second_wings` | 2 | Tasa 3 para ignorar la defensa. La comparación la incluye, así que son 4 de cada 100 | F24, F109 |

Los números salen de la [evidencia de la etapa 4](evidencia/etapa-4.md). En las segundas alas, el bit 5 del cliente elige entre dos adicionales. Con el nombre alcanza: la opción guardada dice cuál es, y el adaptador pone el bit. El Horn of Dinorant usa tres bits propios (F109, F121), que entran con las mascotas en E11.

## Perfiles de mejora

Un perfil en `upgrades.toml` dice cuánto agrega cada nivel.

| Perfil | Quién lo usa | Niveles de personaje que suma cada mejora | Extra de durabilidad si es Excelente | Daño y absorción por mejora |
|---|---|---:|---:|---|
| `standard` | Todo lo que se mejora y no son alas | 4 | 15 | |
| `first_wings` | (12,0) a (12,2) | 4 | 0 | +2 % y +2 % |
| `second_wings` | (12,3) a (12,6) | 5 | 0 | +1 % y +2 % |
| `cape` | Cape of Lord (13,30) | 4 | 0 | +1 % y +2 % |

- La durabilidad que suma cada nivel es la misma en todos: 0, 1, 2, 3, 4, 6, 8, 10, 12, 14, 17, 21, 26, 32, 38 y 44.
- **Las segundas alas son las únicas que suben 5 niveles por mejora.** Lo dicen F118 y el cliente (MuRet `e4b5ed16`, `Client/src/game/Kernel/ItemState.cpp:235–240`). `defense_per_upgrade` suma 2 de defensa por mejora para las segundas alas y 3 para las primeras alas, la capa y las armaduras (F119). Los escudos conservan su regla de 1 de defensa por mejora.
- Los incrementos de daño y absorción salen de F109. Su aplicación queda para E11. `cape` tiene fila propia porque combina el requisito de unas alas con el efecto de las otras.

## El adaptador de cada cliente

El perfil de cliente traduce entre la definición y los bytes del mensaje. Hoy hay uno, `custom-1.02.09`. Empaqueta grupo, número, nivel, durabilidad y opciones en cuatro bytes, y los expande a siete para el inventario ([items.rs](../../apps/mu-world/src/profile/custom_1_02_09/items.rs#L41-L70)). El equipo visible tiene su propio mensaje ([equipment.rs](../../apps/mu-world/src/profile/custom_1_02_09/items/equipment.rs#L14-L47)).

- **A implementar (E7b): ninguna regla de juego pregunta por un número.** El grupo, el número, el nivel fijo y los bits los lee solo el adaptador, y el registro permanente los guarda para comparar. La [lista de lo que hoy sí pregunta](planes/2026-12-24-catalogo-de-datos.md#reglas-que-hoy-miran-el-número) está en el plan.
- **Un segundo cliente trae sus propias filas y su adaptador.** Las definiciones no cambian.
- **Un valor que no entra en el mensaje es un error al publicar.** Nunca se recorta.
- **El tope del número lo pone el adaptador.** Hoy es 31, al cargar ([items.rs](../../crates/content/src/items.rs#L13-L16)) y al enviar ([items.rs](../../apps/mu-world/src/profile/custom_1_02_09/items.rs#L50)). El cliente lee nueve bits (MuRet `e4b5ed16`, `Client/src/game/Protocol/Items/InventoryList.cpp:26, 40–46`). E9 lo sube con las armaduras, porque Volcano y Sunlight son los números 32 y 33.
- **El disfraz del anillo de transformación también es representación.** Cada nivel del anillo muestra un monstruo distinto, así que hay una definición por disfraz: niveles 0 a 5, monstruos 2, 7, 14, 8, 9 y 41 (MuRet `e4b5ed16`, `Client/src/game/Items/ItemNames.cpp:138, 202–207`).

### Cinco arcos y ballestas que cambian

A implementar (E7b). Hoy cada regla tiene su propia lista de arcos y ballestas por número. Con `family` queda una sola. El original trata distinto a cinco arcos y ballestas (F19, F37, F38), y el servidor de hoy lo copia. El cliente los trata como a los demás: exige flechas (MuRet `e4b5ed16`, `Client/src/game/Tables/ItemCode.h:558–563`, `Client/src/game/Movement/GameMovement.cpp:396–412`) y les calcula el daño base de arquera (`Client/src/game/Player/OwnStatHelpers.cpp:268–291`). Por la decisión 1 del dueño rige el cliente:

| Arma | Original y servidor de hoy | Con el dato `family` |
|---|---|---|
| Arrow Viper Bow (4, 20) y Sylph Wind Bow (4, 21) | No gastan flechas ni reciben el bono de las flechas mejoradas | Gastan flechas y reciben el bono |
| Las dos anteriores, Divine Crossbow of Archangel (4, 18) y Great Reign Crossbow (4, 19) | El daño base sale de la fuerza y la agilidad | Sale de la agilidad |
| Celestial Bow (4, 17), Arrow Viper Bow y Sylph Wind Bow | No se desgastan al pegar | Se desgastan como los demás arcos |

Ninguna está publicada, así que ningún jugador nota el cambio. Las diferencias van a [differences.md](../differences.md) con E7b.

## La revisión publicada

A implementar (P1). El catálogo se publica como los monstruos: un encabezado por generación, tablas con la copia completa de esa publicación, y la última es la que rige. Es el patrón de [population.rs](../../crates/storage/src/population.rs#L42-L61) y de la migración [0010](../../crates/storage/migrations/0010_monster_catalogs.sql).

**Una sola revisión para todo:** ítems, habilidades, opciones, perfiles de mejora y botín. Un pergamino nombra su habilidad, un arma sus opciones y el botín a los ítems. Con revisiones separadas habría que publicarlas en orden y comprobar cada combinación. A cambio, dos personas no pueden editar a la vez cosas distintas: la segunda recibe un conflicto y recarga, igual que hoy con las zonas.

**Los monstruos siguen aparte,** con su revisión y su editor. El único cruce es la especie que trae una habilidad de invocar. Se comprueba al publicar cualquiera de las dos revisiones y otra vez al arrancar. La tarea 25 ya lo comprueba contra `skills.toml`. Con P2, el programa del editor de zonas lee las habilidades de la última revisión del catálogo.

| Tabla | Una fila por | Columnas, además de la revisión | Entra con |
|---|---|---|---|
| `content_catalogs` | Publicación | `generation`, `revision`, `published_at`, `published_by`, `note` | P1 |
| `item_definitions` | Ítem | `item_key`, `position`, `is_retired`, `width`, `height`, `base_level`, `classes`, `equipment_slot`, `required_level`, `strength_factor`, `agility_factor`, `energy_factor`, `condition_kind`, `condition_maximum`, `upgrade_profile_key`, `maximum_upgrade`, `ammunition`, `teaches_skill_key`, `grants_skill_key` | P1 |
| `item_weapons` | Arma | `item_key`, `family`, `is_two_handed`, `minimum_damage`, `maximum_damage`, `attack_speed`, `magic_power` | P1 |
| `item_armors` | Pieza que defiende | `item_key`, `defense`, `set_key`, `blocking`, `attack_speed` | P1 |
| `item_client_representations` | Ítem y perfil de cliente | `client_profile`, `item_key`, `client_group`, `client_number`, `client_level` | P1 |
| `option_groups` | Grupo de opciones | `group_key`, `kind` | P1 |
| `option_definitions` | Opción | `option_key`, `group_key`, `maximum_rank`, `client_bit` | P1 |
| `option_effects` | Efecto de una opción | `option_key`, `position`, `attribute`, `operation`, `amount` | P1 |
| `item_option_groups` | Grupo que admite un ítem | `item_key`, `group_key` | P1 |
| `upgrade_profiles` | Perfil de mejora | `profile_key`, `durability_bonuses`, `excellent_durability_bonus`, `required_levels_per_upgrade` | P1 |
| `skill_definitions`, `skill_effects`, `skill_client_representations` | Habilidad, efecto, habilidad y perfil de cliente | [En habilidades](habilidades.md#en-la-base) | P1 |
| `content_catalog_decisions` | Valor que necesita explicación | Clave, campo, fuente elegida y motivo | P1 |
| `content_catalog_sources` | Tabla de origen | Archivo y SHA-256 con los que se comparó | E9 |
| `item_resistances` | Ítem y elemento | `item_key`, `element`, `amount` | E9 |
| `loot_tables`, `loot_extras`, `loot_variants` | Tabla de botín, ítem extra y variante | Pesos y ventanas de nivel. `item_definitions` suma la tabla a la que pertenece cada ítem | E10 |
| Mascotas, colgantes y alas | Una tabla por sistema | Lo que use su regla | E11 |

- **La base cuida lo que un editor puede romper:** claves mal escritas, números repetidos, referencias a algo que no existe y valores fuera de rango. Las reglas del juego siguen en Rust, como pide [base-de-datos.md](base-de-datos.md).
- **La misma terna de grupo, número y nivel no se repite** en una revisión y un perfil, con `UNIQUE NULLS NOT DISTINCT`. Esa restricción no ve que `arrow`, sin nivel fijo, ocupa varios niveles. Ese cruce lo comprueba Rust, como hoy.
- **`jsonb` solo para las cantidades con fórmula.** La base no puede comprobar una fórmula y nadie va a consultar adentro.
- **`classes` es texto sin clave ajena,** porque las clases viven en [classes.toml](../../generations/season-1/content/classes.toml). Las comprueba Rust.
- **Una condición nueva se agrega en Rust, y no como `CHECK`.** Una restricción en la tabla también alcanza a las revisiones viejas, que no la cumplían.
- **Tamaño.** Medido con los 366 ítems de los dos paquetes de la tarea 17, son unas 2.900 filas por publicación y 115 KB de JSON. E9 trae algunos más. El límite de un pedido del editor es 2 MiB.

## Publicar

A implementar (P1).

1. La página manda el número de la revisión de base, el borrador completo, los motivos, la nota y quién publica.
2. Un programa en Rust arma el catálogo con el mismo código que el mundo. Lo compara con la carpeta de la generación instalada: tiendas, kits, habilidades iniciales, pociones y plazos. Junta todos los problemas.
3. En una sola transacción bloquea el registro permanente, igual que un mundo al arrancar ([catalog.rs](../../crates/storage/src/catalog.rs#L47-L52)). Reserva el número siguiente y compara el borrador con la revisión anterior.
4. Inserta todo y confirma. Ante cualquier falla no queda nada escrito. Si otra persona publicó antes, contesta «conflicto» y el borrador se conserva.

**Publicar nunca achica lo que un ítem ya entregado podía ser.** Para cada clave que algún mundo ya usó, la revisión nueva no puede:

- quitarla, cambiarle el tamaño ni la identidad de cliente;
- cambiarle el lugar, las manos, la familia del arma ni el tipo de condición;
- bajar el nivel máximo, la durabilidad o la cantidad máxima, ni sacarle opciones.

La primera y la tercera ya están escritas en `check_compatible_with` ([items.rs](../../crates/game/src/items.rs#L376-L425)). La segunda se agrega en P1. «Ya usada» quiere decir que está en el registro, y eso pasa cuando un mundo arranca con ella. Antes de eso la clave se puede corregir o borrar. Importa, porque el grupo y el número no se repiten: un tamaño mal escrito que no se pudiera corregir dejaría ese número ocupado para siempre.

**Retirar es dejar de entregar.** Un ítem con `is_retired` no sale del botín, de una tienda, de un kit ni de un módulo. Los que existen se siguen usando, moviendo y guardando. Es el `issuance = "retired"` de [contratos-lua-items.md](contratos-lua-items.md#publicar-retirar-y-volver-atrás).

**Volver atrás** arma un borrador con el contenido de la revisión vieja, más las claves que algún mundo usó después, marcadas como retiradas. Conserva los máximos que no pueden bajar. Se revisa y se publica con un número nuevo.

**Un cambio vale para todos los ejemplares,** también los ya entregados, desde el próximo arranque de cada mundo.

## Validar antes de publicar

A implementar (E5 para juntar los errores, P1 para publicar, P4 para el formulario). Manda el programa en Rust. El formulario solo adelanta el aviso.

| Fase | En el formulario | Al publicar, en Rust | En la transacción | Al arrancar |
|---|---|---|---|---|
| 1. Formato | Tipos y rangos | Campos desconocidos | Los `CHECK` | Sí |
| 2. Forma | Solo los campos del lugar elegido | Las reglas de [la definición](#la-definición) | Las que comparan dos columnas | Sí |
| 3. Referencias | Listas para elegir, no texto libre | Clases, habilidades, opciones, perfiles y los archivos de la generación. Que un conjunto no repita lugar. Que las clases de un pergamino estén entre las de su habilidad | Claves ajenas | Sí, y también los ajustes de ese mundo |
| 4. Cliente | Número repetido y campos trabados | Que todo valor entre en el mensaje y que lo trabado coincida con el cliente | `UNIQUE` | Que todo valor entre en el mensaje |
| 5. Guardado | Campos fijos bloqueados | | Que no achique | El registro, como hoy |
| 6. Capacidad | «El servidor todavía no sabe equiparlo» | Aviso, y error si además cae | | Sí |
| 7. Población | | Que la especie invocada exista en la última revisión de monstruos | | Con las dos revisiones leídas |

- **Se devuelven todos los problemas juntos,** cada uno con código, clave y campo. Hoy el editor de zonas recibe un solo texto ([response.rs](../../apps/mu-world/examples/spot_editor/response.rs#L8-L26)) y la carga de ítems corta en el primer error.
- **Nunca se corrige en silencio.** Un valor equivocado es un error con su clave, y no un ajuste.
- **La capacidad no es un dato.** El catálogo dice «casco» desde el primer día. Que el servidor sepa equiparlo es una lista en Rust. Cuando E11 la completa, desaparece el aviso y no se toca ningún ítem.

```text
error[unknown-skill] scroll_of_fire_ball.teaches_skill: no skill "fireball"
error[client-taken] arrow_viper_bow.client: (4, 20) belongs to "sylph_wind_bow"
error[locked-to-client] dragon_helm.strength_factor: 90, the client table has 120
error[used-item-changed] kris.size: 1x3, saved copies use 1x2
warning[not-wearable-yet] dragon_helm: the server cannot equip a helm yet
```

## Qué puede cambiar el panel

A implementar (P4 ítems, P5 habilidades, E10 botín). Es la decisión 3 del dueño del 24 de diciembre: **el panel cambia solo lo que el cliente no usa para frenar.** Todo campo que no aparezca acá como editable queda trabado.

| Grupo | Campos | Qué deja hacer el panel |
|---|---|---|
| **Trabado al cliente** | Requisitos y nivel base, clases, tamaño, lugar, manos, familia, munición, conjunto, tipo de condición, grupo y número, qué habilidad enseña u otorga. De una habilidad: clases, requisitos, maná, AG, alcance, espera, blanco y elemento | Dejar el valor publicado o poner el de la tabla del cliente. Otro valor es un error, `locked-to-client` |
| **Editable con aviso** | Daño, poder mágico, defensa, bloqueo y resistencias. Durabilidad y cantidad máximas, solo hacia arriba. De una habilidad: daño y escalado, cantidades y duraciones de sus efectos | Cualquier valor dentro del rango. Si el cliente muestra otro número, avisa y pide un motivo |
| **Libre** | Todo el botín, los radios y retirar un ítem o una habilidad | Cualquier valor válido |
| **De solo lectura** | Las opciones, los perfiles de mejora, y qué opciones y nivel máximo admite cada ítem | Verlos. Cambiarlos altera a la vez todos los ejemplares que los llevan. Lo hace una entrega nuestra, y solo hacia arriba. En un ítem nuevo los propone la importación, según su familia |

**A confirmar por el dueño: la velocidad de las armas y de los guantes.** El cliente marca con ella el ritmo de sus golpes, así que la propuesta es dejarla trabada. La pregunta está en el [plan](planes/2026-12-24-catalogo-de-datos.md#preguntas-para-el-dueño).

**Por qué el nivel base está trabado.** El cliente calcula los requisitos con ese nivel, y además mueve el precio, el bono de los Excelentes y desde qué monstruo cae.

### Cómo avisa

```text
Revisión 14 → 15        Nota: ajuste del conjunto Dragon

dragon_helm · defensa           24 → 26     cliente 24
    El jugador seguirá viendo 24.
    Motivo: el conjunto queda corto en nivel 60

box_of_kundun_1 · retirado      no → sí
    Deja de entregarse. Los que ya existen siguen funcionando
```

- **Se pide un motivo** cuando el valor se aparta de lo que el cliente muestra, o cuando el cliente no trae el dato y las dos tablas del repack no coinciden. En los demás casos alcanza con la nota de la publicación, que es obligatoria.
- **El motivo se copia de una revisión a la siguiente** mientras el valor siga apartado, y se borra solo si vuelve al del cliente.
- **Un filtro de la lista** muestra todo lo que se aparta del cliente.
- **Los números que el cliente tiene escritos en su código** y no en una tabla se anotan a mano entre sus hechos, para que el aviso también los alcance. Son lo que suman las opciones y los carteles de cuatro habilidades. Soul Barrier ya muestra uno y aplica otro: con 500 de energía y 100 de agilidad promete 14 % durante 72 segundos, y el servidor original da 5 % durante 10 (F98).

### Cómo se cambia algo trabado

1. Se reparte a los jugadores un cliente con otra tabla.
2. Un pull request regenera `client.toml` desde esa tabla, con su SHA-256.
3. El editor ofrece los valores nuevos, y se publican.
4. Cada mundo los toma al reiniciar.

Cambiar el tamaño de un ítem que algún mundo ya usó pide además una migración. Desde el panel no se agrega un ítem que la tabla del cliente no tenga.

**Las excepciones que ya existen se conservan.** Los [valores publicados que no coinciden](#la-revisión-inicial-y-las-entregas-siguientes) con el cliente y el Dark Lord fuera de [seis habilidades](habilidades.md#el-dark-lord) llegan en nuestras entregas, con su motivo, y no desde el panel.

## El editor

A implementar (P4 y P5). Es otra página del lanzador de las zonas, con la misma clave de sesión y los mismos límites. La atiende un programa hermano, `catalog_editor`, con cinco acciones: leer, historial, comprobar, publicar y exportar. La página de las zonas no cambia.

| Pantalla | Qué tiene | Entra con |
|---|---|---|
| Lista | Buscar por clave. Filtrar por familia, clase, retirado, con problemas y distinto del cliente | P4 |
| Ficha del ítem | Las partes de su lugar. Al lado de cada valor, el del cliente y los de las dos tablas del repack. Los campos trabados, bloqueados y con el porqué | P4 |
| Revisar y publicar | Diferencias por clave y campo, motivos, claves nuevas aparte, nota y quién publica | P4 |
| Historial | Número, fecha, autor y nota. Comparar dos revisiones y restaurar una | P4 |
| Importar | Lo que está en las fuentes y falta en el catálogo | P4 |
| Habilidades | Lista y ficha, con quién la enseña y quién la otorga | P5 |
| Opciones y mejoras | Solo lectura | P5 |
| Botín | Tablas, pesos y qué dejaría un monstruo de cada nivel | E10 |

**Importar propone y nunca pisa.**

| Situación | Qué hace |
|---|---|
| El ítem ya está publicado | Conserva lo publicado y muestra la diferencia. Se acepta campo por campo |
| Es nuevo y el cliente trae el dato | Propone el del cliente |
| El cliente no lo trae y las dos tablas del repack coinciden | Propone ese |
| El cliente no lo trae y las dos tablas difieren | Queda sin valor hasta que una persona elija y escriba el motivo |
| Ya hay una decisión escrita | Propone la decisión con su motivo |

**Permisos.** Los mismos que las zonas: publica quien tiene la credencial de la base y el enlace de esa sesión. No hay cuentas del panel. El autor es un nombre que se escribe: dice quién fue y no lo prueba. Cada revisión queda entera, con fecha, autor, nota y motivos, y ninguna acción cambia ni borra una ya publicada.

**Límite heredado.** Hacen falta el repositorio, Rust y Python en la máquina desde donde se edita ([README del editor](../../tools/spot-editor/README.md)). La imagen de Docker trae solo `mu-login` y `mu-world` ([Dockerfile](../../Dockerfile#L12-L20)).

## El arranque, y qué pide reinicio

A implementar (P2). Hoy el mundo carga los archivos con sus ítems, después abre la base, y recién ahí lee los monstruos y compara el registro ([program.rs](../../apps/mu-world/src/program.rs#L174-L182)). Con los ítems en la base, lo que nombra un ítem ya no se puede resolver al leer su archivo. El arranque se parte en dos fases: leer y resolver.

1. **Archivos.** Configuración, clases, mapas, tiendas, kits y perfiles. Se comprueban el formato y los rangos. Las claves de ítem quedan anotadas sin resolver. Un archivo malo se ve antes de tocar la base, como hoy.
2. **Base.** Conexión y migraciones, con `schema_updates` sin cambios.
3. **Revisiones.** La última de monstruos y la última del catálogo. El registro de eventos dice los dos números. Si falta alguna en `season-1`, el mundo no arranca. **Nunca se reemplaza una revisión rota por los archivos.**
4. **Resolver.** Tiendas, kits, habilidades iniciales, pociones, plazos, módulos y entregas de inicio contra el catálogo, con todos los errores juntos.
5. **Lo guardado.** El registro permanente de ítems y las habilidades aprendidas. El registro comprueba, en su propia transacción, que la revisión leída siga siendo la última. Si alguien publicó mientras tanto, pide arrancar de nuevo.
6. **Simulación.**

El trabajo está en el paso 4. Así se resuelve hoy cada archivo:

| Quién nombra ítems o habilidades | Hoy | Dónde |
|---|---|---|
| Kits y entregas de inicio | Anotan la clave y la resuelven al final | [grants.rs](../../crates/content/src/classes/grants.rs#L71-L81), [classes.rs](../../crates/content/src/classes.rs#L88-L98) |
| Plazos por ítem | Buscan la clave mientras leen, y saben volver a resolverse | [loot.rs](../../crates/content/src/profile/loot.rs#L80-L83) |
| Pociones | Buscan la clave mientras leen | [recovery.rs](../../crates/content/src/profile/recovery.rs#L136-L143) |
| Tiendas | Arman el ítem entero mientras leen | [shops.rs](../../crates/content/src/shops.rs#L96-L154) |
| Habilidad inicial de cada clase | En un paso aparte, con las habilidades ya leídas | Tarea 20 |
| Módulos de kits | Corren antes de abrir la base, con la lista de ítems | Tareas S2 y 15a |

Plazos, pociones y tiendas se parten en dos. Los demás solo pasan a correr después. El costo es que un módulo de kits con un error se ve con la base ya migrada.

**Qué se aplica cómo**

| Cambio | Cómo entra |
|---|---|
| Una revisión del catálogo o de monstruos | Reiniciando cada mundo |
| Tiendas, clases, kits en TOML y plazos | Reiniciando, como hoy |
| Tasas, módulos, traslado y comisión del baúl | Con `reload`, cuando entre la [tarea 15b](planes/2026-12-22-etapa-4-combate.md#15b-publicar-las-tasas-y-las-reglas-en-caliente) |
| Kits de personajes nuevos | Con `muna check` y `muna apply`, cuando entre [S3](planes/2026-12-18-muna.md). Usan el catálogo en marcha |

**El alcance de la 15b no cambia.** El catálogo ya pedía reinicio en ese diseño. P2 le hace dos ajustes: `reload` usa el catálogo del arranque en lugar de volver a leer `items.toml`, y avisa si la base tiene una revisión más nueva, del catálogo o de monstruos. Sin ese aviso, quien publica y escribe `reload` creería que el cambio entró.

**Comprobar antes de reiniciar.** `mu-world --check` hace los pasos 1 a 5 en solo lectura y sin abrir puertos. Si faltan migraciones, comprueba los archivos y lo dice. `mu-world --muna-types` pasa a leer la última revisión de la base, porque la exportación del repositorio no trae lo que cada instalación publique.

**Pasar un catálogo a caliente es otra tarea.** Hay que coordinar inventarios, ingresos y conectados. Cuando se haga, la unidad es la revisión entera, porque sus partes se nombran entre sí.

## Nadie queda afuera

A implementar (P3). Una fila que el mundo no entiende no le cierra la puerta al jugador. Con el editor va a pasar más seguido: un mundo reinicia con la revisión 15 y entrega un ítem nuevo, y su dueño pasa a otro mundo que sigue con la 14.

| Caso | Hoy | Con P3 |
|---|---|---|
| El personaje tiene un ítem que este mundo no conoce | No entra ([playing.rs](../../apps/mu-world/src/playing.rs#L305-L332)). En la lista aparece sin equipo ([characters.rs](../../apps/mu-world/src/characters.rs#L89-L99)) | Entra. La fila se conserva y no se muestra |
| El ítem desconocido está en el baúl | El baúl no abre ([playing.rs](../../apps/mu-world/src/playing.rs#L481-L487)) | Abre, con la misma regla |
| A un ítem puesto se le quitó la clase del personaje | No entra: al cargar se perdonan los requisitos y nada más ([equipment.rs](../../crates/game/src/inventory/equipment.rs#L57-L66)) | Queda puesto hasta que se lo saque. Para volver a ponérselo rige la clase nueva |
| Una habilidad aprendida que su clase ya no puede usar | Todavía no hay habilidades guardadas. La rama de la tarea 20 ya conserva la fila y no la muestra | [Igual](habilidades.md#habilidades-aprendidas) |

- **El lugar de la fila desconocida sigue ocupado,** con el tamaño del registro permanente, para que nada se guarde encima. El tamaño siempre está: el mundo que entregó el ítem registró su clave antes de abrir.
- **No se puede mover, tirar, vender ni comerciar,** y queda anotada en el registro de eventos con su identificador. Cuando ese mundo reinicie con la revisión nueva, el ítem aparece.
- **Nunca se borra.**

**Al arrancar no cambia nada.** Si una fila guardada nombra una clave que la revisión leída no tiene, el mundo se detiene y nombra la clave ([catalog.rs](../../crates/storage/src/catalog.rs#L77-L93)). Con la regla de no achicar, eso solo puede venir de un error que hay que mirar, y todavía no entró nadie.

## La revisión inicial y las entregas siguientes

A implementar (P1). **Una migración crea las tablas y publica la revisión 1,** como la 0010 hizo con los monstruos. Lleva los ítems y las habilidades que haya en `main` ese día.

| Si en `main` están | Ítems | Habilidades |
|---|---:|---:|
| La tarea 20 | Los 27 publicados | 3 |
| Las tareas 20 y 21 | 28, con el pergamino de Fire Ball | 3 |
| Las tareas 20 a 25 y el teletransporte | 28 | 41 |

El plan la integra al final de la pila de habilidades, para que ninguna de esas ramas tenga que escribir una migración del catálogo.

**Los 27 ítems publicados conservan sus valores.** Son `kris`, `wings_of_dragon`, `box_of_luck`, `box_of_kundun_1`, `dark_raven`, `small_axe`, `arrow`, `arrow_plus_4`, `short_bow`, `short_sword`, `small_shield`, `wizard_ring`, `ring_of_warrior_40`, `ring_of_warrior_80`, `apple`, las seis pociones y sus seis variantes `_11`. Hay 17 valores en 10 de ellos que no coinciden con la tabla del cliente. Entran con el motivo «ya publicado»:

| Ítem | Campo | Publicado | Cliente |
|---|---|---|---|
| Kris | Factores de fuerza y agilidad | 39 y 39 | 40 y 40 |
| Small Axe | Factor de fuerza | 33 | 50 |
| Short Bow | Factores de fuerza y agilidad | 17 y 67 | 20 y 80 |
| Short Sword | Factor de fuerza | 56 | 60 |
| Small Shield | Factor de fuerza | 67 | 70 |
| Wings of Dragon | Durabilidad, defensa y clases | 210, 30 y con Dark Lord | 200, 45 y sin Dark Lord |
| Dark Raven | Nivel base y clases | 50 y solo Dark Lord | 0 y las cinco |
| Wizard's Ring y los dos Ring of Warrior | Nivel requerido | 94 | 0 |
| Ring of Warrior de 40 y de 80 | Durabilidad | 31 y 32 | 30 |

En todos los factores lo publicado es menor, así que el servidor no rechaza lo que la pantalla permite. **En los tres anillos es al revés:** el cliente no muestra requisito y el servidor pide nivel 94, según la [regla leída en MyDLL](#anillos-del-grupo-13-número-20).

**Aparte, nueve consumibles tienen guardado el precio como nivel base:** la manzana (5, y en el cliente 1), la poción mediana y la grande de vida y de maná (20 y 30, y en el cliente 25 y 40) y sus cuatro variantes `_11`. Ninguna regla lee hoy ese nivel: la tienda no cotiza consumibles ([purchase.rs](../../crates/game/src/shop/purchase.rs#L41-L51)). Lo va a leer el botín. Corregirlos cambia algo publicado, así que es una [pregunta para el dueño](planes/2026-12-24-catalogo-de-datos.md#preguntas-para-el-dueño).

**Cada entrega nuestra posterior es una migración que copia la última revisión y la publica con el número siguiente.** El precedente es la tarea 25, que agrega cinco especies así. Tres reglas:

1. **Una clave nueva** se agrega, salvo que el operador ya la tenga.
2. **Una corrección nuestra** cambia un valor solo si sigue siendo el que entregamos. Si el operador lo cambió, queda el suyo.
3. **Nunca se borra nada.**

El SQL lo genera la herramienta de exportación. Una prueba recorre toda tabla que apunte a `content_catalogs` y compara la revisión nueva con la anterior, para que olvidar una no pierda datos.

## Los archivos TOML son una exportación

A implementar (P1 la exportación, P2 dejar de leerlos). Hasta P2, el servidor sigue leyendo [items.toml](../../generations/season-1/content/items.toml).

| Archivo | Qué pasa |
|---|---|
| `items.toml`, `skills.toml` | El servidor deja de leerlos. Si los encuentra avisa que no los usa, como con `monsters.toml` ([program.rs](../../apps/mu-world/src/program.rs#L277-L280)) |
| Los mismos, y `options.toml`, `upgrades.toml`, `loot.toml` y `decisions.toml` | Exportación generada de la última revisión, en el formato de este documento. No se editan a mano |
| `client.toml`, `vm.toml`, `repack.toml` | Hechos de cada fuente. Los leen el editor y las pruebas, nunca el servidor |
| `classes.toml`, `maps.toml`, `npcs.toml`, `shops.toml`, `characters.toml`, `wear.toml` y los perfiles | Siguen siendo archivos del servidor |

La exportación muestra en un pull request qué datos cambian, algo que una migración con cientos de filas no deja ver. También alimenta las pruebas que hoy cargan ítems sin base.

**Una prueba obliga a que coincidan:** base vacía, más todas las migraciones, igual a la exportación. Compara con la **última** revisión, no con la primera.

**Una instalación que haya cambiado su `items.toml`** no pasa sola a la base. Una clave propia con ejemplares guardados detiene el arranque y se nombra. Un valor cambiado vuelve al nuestro, y lo único que lo anuncia es el aviso de que el archivo ya no se usa. Esa instalación necesita el editor (P4) antes de actualizar, para cargar sus cambios. El de zonas ya pidió el mismo cuidado.

## Fuentes, política y decisiones con motivo

A implementar (E8). Las tablas originales no entran al repositorio. Una herramienta las lee afuera, comprueba su SHA-256 y escribe sus datos con nuestros nombres y unidades.

| Fuente | Qué es | SHA-256 |
|---|---|---|
| **Cliente** | `item.bmd` de MuRet `e4b5ed16` | `952a95b5d3e032e772cbdb2fad62a5a79dcc10a9f2caffc24852fed391dd87e9` |
| **Cliente** | `skill.bmd` de MuRet `e4b5ed16` | `6e59c761e7eb2eb121b66942bf7cc77162fec21eef64c1ebe3ac010f585db55c` |
| **D** | `item(Kor).txt` del repack extraído | `1770bcc5b49798ac7bed6b525902f77f4b81f14277310a1909ec1270baf83318` |
| **V** | `item(Kor).txt` de la copia de la máquina virtual | `1aefed8c684287d28080ed184705ccdb074416da46eef057884d9fc810a9f07f` |

**La política,** de mayor a menor:

1. **Lo ya publicado.** No cambia.
2. **La tabla del cliente,** en todo lo que el jugador ve o el cliente comprueba.
3. **La evidencia de MyDll y del GameServer,** en las reglas y en lo que el cliente no trae: radios, porcentajes y duraciones.
4. **Una decisión escrita por fila,** en lo que ninguna fuente resuelve, como qué cae.

**Por qué el cliente va antes que D y V:**

- Al equipar comprueba lugar, clase y requisitos con su tabla antes de mandar el pedido (MuRet `e4b5ed16`, `Client/src/game/Items/InventoryMoves.cpp:735–759, 798–820`).
- Con los factores de V, el servidor pediría más que el cliente en 25 de 269 armas, escudos y armaduras. Con los de D, en 20. Con los del cliente, en ninguna.
- Trae datos que D y V no tienen: durabilidad de los báculos, siete elementos de resistencia, lugar de cada ítem, dos manos y habilidad que otorga.
- De 3.166 valores comparados, 2.773 son iguales en las tres tablas. En 364 de los otros 393, el cliente coincide con D o con V.

**Cada valor que se aparta de la política lleva su decisión:** clave, campo, valor de cada fuente y motivo. Un número cambiado a mano sin explicación falla la prueba. Quedan por decidir a mano 22 valores y 29 marcas de caída. Los listados y la propuesta para cada uno están en el [plan](planes/2026-12-24-catalogo-de-datos.md#lo-que-queda-por-decidir-fila-por-fila).

## Qué dejan los monstruos

A implementar (E10). Hoy ningún monstruo deja ítems. La tarea 18 trae el sorteo con las listas vacías, y E10 las llena. `drops` nombra la tabla del ítem, y al cargar se arma una lista por nivel de monstruo.

```toml
[tables.equipment]
weight = 5880
excellent_weight = 1560
levels_below_monster = 15
levels_per_upgrade = 3
```

| Qué | Peso | Peso de Excelente | Qué monstruos lo dejan |
|---|---:|---:|---|
| Tabla `equipment` | 5880 | 1560 | Los del nivel del ítem y hasta 15 más. +1 cada 3 niveles de diferencia |
| Tabla `consumable` | 5880 | 1560 | Hasta 8 más. Siempre +0 y de a una unidad |
| Tabla `scroll` | 6840 | 2200 | Hasta 15 más. Siempre +0 |
| Tabla `orb` | 8440 | 1560 | Hasta 15 más. Siempre +0 |
| Aparte, cada uno: Jewel of Bless, of Soul, of Life y of Creation, Guardian Angel, Imp, Horn of Uniria, Blue Feather, Ale y Town Portal Scroll | 735 | 195 | Todos los de nivel mayor que el del ítem |
| Aparte: Jewel of Chaos | 1470 | 312 | Igual |
| Los siete orbes de invocación | 844 | 1560 | La variante sale del nivel del monstruo: nivel dividido por 10, menos 1, hasta la última |
| Los seis anillos de transformación | 588 | 1560 | Igual |

- **De dónde salen los pesos.** De F75, F76, F77 y F113, que describen cómo el original arma sus listas. Los comunes están sobre 3.072.000 y los de la reserva Excelente sobre 819.200. Hay un supuesto: en la rama de 1 en 50, los grupos 12 y 15 salen mitad y mitad. La evidencia no lo dice.
- **La reserva Excelente** busca con el nivel del monstruo menos 25 y siempre da +0 (F113).
- **Diferencia deliberada, a anotar en [differences.md](../differences.md) con E10.** El original llena cada lista con una muestra al azar de hasta 1.000 entradas al cargar, así que dos arranques reparten distinto. Acá rigen los pesos exactos.
- **Lo que decide la muerte sigue en el perfil:** la probabilidad del monstruo, la de Excelente y el Zen.
- **Un ítem que todavía no se puede equipar no lleva botín.** Es un error al publicar.

## Qué va en cada lado

| | Datos | Rust | Lua |
|---|---|---|---|
| Tamaño, clases, requisitos | todo | comprueba | |
| Valores por nivel | tablas del perfil | la cuenta, igual a la del cliente | |
| Daño de cada golpe | | todo | |
| Opciones y sets | cuáles, cuánto dan, probabilidad | sortea y aplica | |
| Pociones, orbes, invitaciones | acción y números | la acción | |
| Joyas y mezclas | ingredientes y tasas | cobra, sortea y transforma | la tasa |
| Caída de monstruos | tablas y pesos | sortea y crea | eventos |
| Precio | valores | la cuenta | descuentos |
| Quién puede usarlo | clase y requisitos | comprueba | restricciones del dueño |
| Mascotas y engarces | curvas y límites | todo lo demás | multiplicador de experiencia |

**La regla: los datos dicen cuánto, Lua decide, y Rust hace.** Igual que en los [resets](resets.md): el script contesta, y nunca toca el inventario.

**Por qué no más Lua:** cada pregunta tarda entre 7 y 9 µs. Para una mezcla no se nota; con mil golpes serían 7 a 9 ms de un hilo que es uno solo. Y si Lua cambia el daño que muestra el cliente, el jugador ve un número y recibe otro.

Las recetas de mejora tienen su propio [spec de Chaos Mix](chaos-mix.md) y [plan para la etapa 5](planes/chaos-mix.md).

## Cómo se guarda

La migración [0004](../../crates/storage/migrations/0004_items.sql) creó `items`, con la clave de la definición, el nivel, la durabilidad y el lugar, e `item_options`, con una fila por opción. Las mascotas y los engarces traen su tabla cuando se construyan.

| Qué | Con el catálogo en la base |
|---|---|
| `items` | No cambia. La clave, el nivel y la durabilidad quedan como están |
| `item_options` | La migración [0014](../../crates/storage/migrations/0014_named_item_options.sql) sustituye las filas agrupadas por filas con el nombre de cada opción |
| `inventory_catalog_layouts` | No cambia. Suma dos usos: dice qué claves ya usó algún mundo, y da el tamaño de un ítem que este mundo no conoce |
| `item_history_entries` | No cambia. No guarda opciones |

**La conversión de E6.** Solo seis ítems publicados admiten opciones: Kris, Small Axe, Short Bow, Short Sword, Small Shield y Wings of Dragon.

| Fila de hoy | Armas y arcos | Escudo | Wings of Dragon |
|---|---|---|---|
| `skill`, grado 1 | Solo Short Bow | No admitida | No admitida |
| `luck`, grado 1 | Igual para las cuatro armas | Igual | Igual |
| `additional`, grado n | `additional_damage`, n | `additional_blocking`, n | `additional_life_recovery`, n. Con el bit 5, `additional_damage`, n |
| Bit 0 | `excellent_mana_per_kill` | `excellent_zen` | `wing_maximum_life` |
| Bit 1 | `excellent_life_per_kill` | `excellent_blocking` | `wing_maximum_mana` |
| Bit 2 | `excellent_attack_speed` | `excellent_reflect` | `wing_ignore_defense` |
| Bit 3 | `excellent_damage_percent` | `excellent_damage_reduction` | |
| Bit 4 | `excellent_damage_by_level` | `excellent_maximum_mana` | |
| Bit 5 | `excellent_rate` | `excellent_maximum_life` | Con grado adicional se guarda como `additional_damage`. Sin grado se guarda como `wing_additional_damage_selected`, rango 1 |

Si aparece una fila que esta tabla no contempla, la migración se detiene entera y no toca nada. Va antes de que los monstruos dejen Excelentes, porque después habría muchas más combinaciones guardadas. Aplicá la migración con los mundos que usan la base detenidos. La fila `wing_additional_damage_selected` conserva el bit sin agregar un grado ni un efecto. Puede coexistir con los bits 0 a 2 y se rechaza si aparece junto con una opción adicional.

### Procedencia del ejemplar

El [historial persistente](../../crates/storage/migrations/0004_items.sql) ya vincula el UUID del ejemplar a la operación que lo creó o modificó. El diseño amplía ese registro para que cada ejemplar persistente nuevo conserve su procedencia inicial. El servidor registra cómo se obtuvo, por ejemplo botín, equipo inicial, compra, mezcla, premio o canje, junto con el mundo, la fecha y la referencia de la operación. Si viene de una campaña, identifica la edición y la oferta que dio lugar a la entrega. La procedencia queda consultable después de archivar la campaña.

El registro se confirma junto con la entrega y permanece asociado al mismo UUID al moverlo, guardarlo, venderlo o aplicarle mejoras que conservan el ejemplar. El historial registra los movimientos y cambios posteriores. En los ejemplares anteriores se puede recuperar la procedencia si el historial la acredita. Cuando falta ese dato, se muestra como desconocida.

Dos ejemplares de la misma definición pueden pertenecer a ediciones distintas. El catálogo y los permisos de cada mundo siguen definiendo dónde se puede usar o comerciar el ítem. El registro de procedencia se incorpora al entregar el ejemplar y queda disponible para una futura subasta. [Campañas y ediciones en el monedero](monedero.md#campañas-temporales-y-ediciones-de-ítems) · [Subastas a futuro](monedero.md#subastas-a-futuro)

## Cómo se prueba

- **Contra el 1.02i:** una tabla con cada ítem, en cada nivel, normal y Excelente, comparada con las fórmulas recuperadas y con lo que muestra el cliente. OpenMU hace algo parecido cuando cambia sus fórmulas (`ItemFormulasEqualTodayTest.cs`), y las dos consultas de diciembre recomendaron copiarlo.
- **Cada cambio de formato da lo mismo que antes.** El catálogo en memoria, los atributos de cada ejemplar y los bytes que recibe el cliente se comparan antes y después de E4, E6 y E7b.
- **Una revisión vuelve igual.** Se publica un ítem y una habilidad con todos los campos, se leen y se comparan. Un campo olvidado en el `INSERT` no da error: desaparece.
- **Dos escritores a la vez.** Uno publica y el otro recibe el conflicto.
- **Migraciones igual a exportación,** contra la última revisión.
- **Las tres reglas de una entrega:** clave que ya tiene el operador, valor que el operador cambió y valor que sigue siendo el nuestro.

## Qué no se construye todavía

Paquetes de otra season, engarces, armonía, vencimiento, herencia entre ítems y un lenguaje de fórmulas. Del editor: cuentas y permisos, unir dos borradores solos, elegir una revisión distinta por mundo y cambiar opciones o perfiles de mejora. Tampoco el catálogo en caliente, generar la tabla del cliente ni mover puertas. Cada uno llega con el primer contenido que lo use.

## Catálogo de 1.02i y despliegue en varios mundos

Este apartado describe lo que funciona hoy. Desde P2, «el catálogo» es la última revisión publicada en la base. El registro permanente, la comprobación entre mundos y el orden de despliegue siguen iguales.

La generación carga [items.toml](../../generations/season-1/content/items.toml). La clave de definición identifica el tipo de objeto. Cada ejemplar conserva la clave, el nivel de mejora, la durabilidad actual y sus opciones. El grupo y número del cliente se consultan al traducir paquetes. En una caja con variante fija el nivel del cliente distingue la definición. Por ejemplo, el nivel 8 del grupo 14, número 11 corresponde a la primera Box of Kundun. El ejemplar se guarda con mejora 0.

La recarga de contenido con `Generation::reload_items` prepara un catálogo y sus bonos de durabilidad juntos. Si falla, siguen vigentes ambos anteriores. Por precaución se protege cada clave ya publicada. Reducir opciones o niveles admitidos, quitar una clave, cambiar su geometría o representación o reducir la durabilidad máxima en un nivel u opción ya admitidos requiere una migración coordinada. Al cargar equipo reparable, el catálogo comprueba su durabilidad actual contra el máximo calculado del ejemplar. Las flechas usan el byte como cantidad y Dark Raven como vida. La API de contenido se prueba sin abrir una consola de administración.

Al arrancar, cada `mu-world` coteja su catálogo con `inventory_catalog_layouts` antes de iniciar la simulación o anunciarse. PostgreSQL conserva la huella y la identidad de cliente (grupo, número y nivel fijo, cuando lo hay) por clave de definición. Un cambio en esos valores o una clave de un ejemplar guardado que falte en el catálogo impide el arranque e identifica la clave. Las definiciones nuevas se registran juntas en una transacción que serializa este paso entre mundos. Los requisitos de uso siguen en el catálogo.

En una instalación existente, detener los mundos que comparten la base. Hacer el primer arranque con el catálogo desplegado que ya usa esa base antes de introducir cambios de contenido. Ese arranque establece el registro de referencia. La migración 0005 comprueba que las filas de `items` tengan un lugar de equipo entre 0 y 11 o un lugar de mochila entre 0 y 63. Si hay una fila fuera de esos límites, la migración falla y conserva los datos. Corregir su lugar con el mundo detenido y volver a arrancar. Si se necesita cambiar una huella o identidad ya registrada, detener todos los mundos que comparten la base y migrar los ejemplares afectados junto con las huellas e identidades registradas antes de volver a arrancar con el catálogo nuevo.

Para agregar una definición en mundos con contenedores compartidos se sigue este orden.

1. Mantener deshabilitada la entrega del ítem. Instalar la ampliación en cada mundo que pueda abrir el contenedor.
2. Comprobar con `check_compatible_with` que cada consumidor entienda todas las claves, variantes, dimensiones y opciones que puede entregar el emisor. Repetir en sentido inverso si ambos entregan objetos.
3. Arrancar con el catálogo ampliado en todos los mundos antes de habilitar la entrega, incluso si llega por equipo inicial. Si ya existe un ejemplar con la clave nueva, un mundo con el catálogo anterior rechaza el arranque o, si seguía en ejecución, rechaza cargar el inventario que contiene ese ejemplar. Antes de abrir o reemplazar un contenedor compartido, validar las filas con `validate_shared_container` contra el catálogo de referencia. Rechazar la operación entera si falla alguna. La prueba de dos generaciones usa un baúl en memoria. La conexión de esa verificación con un baúl persistente corresponde a la tarea 16.

## Equipo al crear un personaje

La lista `starter_items` de cada clase aparece en [classes.toml](../../generations/season-1/content/classes.toml). En el [archivo de ajustes del mundo](../../config/content.example.toml), omitir la lista hereda la de la generación. Escribir `starter_items = []` la vacía. Una lista con elementos reemplaza la lista completa de esa clase. Solo se aplica a personajes nuevos.

Este ejemplo equipa al Dark Lord y guarda una Kris en la primera casilla de la mochila.

```toml
[[class]]
key = "dark_lord"
starter_items = [
    { slot = 0, item = "short_sword" },
    { slot = 1, item = "small_shield" },
    { slot = 12, item = "kris", level = 3, durability = 9, options = { luck = 1 } },
]
```

Los lugares 0–11 son de equipo y los lugares 12–75 son de mochila. Una pieza en la mochila puede tener requisitos superiores a los de un personaje recién creado. Si se omite la durabilidad, se calcula el máximo del ejemplar. Antes de publicar un catálogo nuevo, se reconstruyen las listas con los ajustes de ese mundo y se validan de nuevo. Un error conserva el catálogo y las listas anteriores.

La transacción de alta conserva el personaje, sus objetos y la entrega en el historial. Un borrado suave permite restaurar los mismos identificadores. La purga elimina los objetos y anota su última ubicación. Con una confirmación incierta de PostgreSQL se consulta el identificador de la entrega bajo el mismo bloqueo. Si la base sigue inaccesible, el resultado puede seguir siendo incierto para el cliente. Volver a la lista permite comprobar el alta sin volver a entregar el equipo.

## Entregas adicionales al crear un personaje

Cada mundo puede sumar objetos al equipo inicial con bloques `[[starter_grant]]` en su archivo de ajustes. Se usa el archivo indicado por `world.content_settings`. La lista `starter_items` de cada clase sigue eligiendo el equipo base. Las entregas se agregan a esa lista, incluso si se reemplazó por una lista vacía. Solo se ejecutan al crear el personaje.

Las claves de las entregas se resuelven en el catálogo de la generación elegida por el mundo. El perfil de protocolo define cómo se envían al cliente. Hoy se admite 1.02i. Otra generación puede tener sus propias definiciones y debe verificar la compatibilidad antes de compartir objetos persistidos.

El ejemplo del repositorio deja desactivados los dos anillos. Para dárselos al Dark Lord y a la elfa en un mundo, conservar sus armas y escudos y agregar dos cajas a todas las clases de ese mismo mundo, se puede escribir lo siguiente.

```toml
[[starter_grant]]
enabled = true
classes = ["dark_lord", "fairy_elf"]
items = [
    { item = "ring_of_warrior_40" },
    { item = "ring_of_warrior_80" },
]

[[starter_grant]]
enabled = true
items = [{ item = "box_of_luck", count = 2 }]
```

- Solo se activan los bloques con `enabled = true`. Omitir `classes` incluye a todas las clases. Una lista vacía, una clase repetida o una clase desconocida son errores.
- Cada entrada elige una definición del catálogo. Admite los mismos campos de nivel, durabilidad, opciones y casilla que el equipo inicial. Por ejemplo, `{ item = "kris", level = 3, durability = 9, options = { luck = 1 } }`. La cantidad crea ejemplares separados con identidad propia. Para una casilla fija se indica un solo ejemplar.
- Primero se reservan las casillas explícitas, incluido el equipo de la clase. Para los objetos sin casilla se busca el primer rectángulo libre en la mochila de izquierda a derecha y de arriba abajo, en orden de declaración. No se equipa automáticamente lo que se entrega sin casilla.
- Si el conjunto no cabe, hay un solapamiento o el objeto es inválido, se rechaza la configuración antes de aceptar altas. Al recargar el catálogo se comprueban de nuevo las entregas y se conserva la versión anterior ante un fallo.
- Se guardan el personaje y todos los objetos en la misma transacción. No se repite la entrega al volver a entrar, reconectar o restaurar.

### Preparar las entregas en memoria

`Generation::starter_classes` recibe una lista de `StarterAddition` y devuelve una propuesta completa de clases. Cada pedido identifica clase, definición, cantidad, propiedades, casilla opcional, archivo y línea. Los datos en memoria se validan junto con el equipo y las entregas TOML del mundo. El constructor usa la ubicación para informar errores sin abrir ese archivo.

Por ejemplo, si el mundo entrega una caja sin lugar fijo y un pedido reserva la casilla 12 para un anillo, la propuesta deja el anillo en 12 y la caja en 13. `ClassData::starter_origin` permite consultar de dónde salió cada ejemplar por su casilla inicial. Si dos objetos se superponen, el diagnóstico señala ambas ubicaciones.

Preparar una propuesta deja intactas las clases activas. Una nueva lista reemplaza los pedidos anteriores. La lista vacía recupera los kits configurados en TOML. Al recargar el catálogo con las clases elegidas, se vuelven a validar las entregas y se recalculan las durabilidades omitidas. Un error conserva el catálogo y todas las clases anteriores.

Este paso de [MUna](https://github.com/GenmuOnline/mu-server/pull/116) solamente prepara datos. La ejecución de módulos, la activación desde la consola y la integración de la recarga con las altas pertenecen a entregas posteriores.

### Anillos del grupo 13, número 20

| Clave | Nivel fijo del cliente | Durabilidad máxima de ejemplo | Nivel al intentar tirarlo en 1.02i |
|---|---:|---:|---|
| `wizard_ring` | 0 | 30 | Sin este control |
| `ring_of_warrior_40` | 1 | 31 | 40 |
| `ring_of_warrior_80` | 2 | 32 | 80 |

El nombre de la variante ya indica qué se entrega. El nivel de mejora del ejemplar queda en cero. La regla de MyDLL para equipar el tipo en los lugares 10 y 11 exige nivel 94. Es independiente del control al tirarlo. [Evidencia y referencias](evidencia/etapa-3.md#anillos-del-guerrero). Las recompensas al tirar un anillo quedan pendientes.

## Equipo al volver a entrar

Si suben los requisitos de nivel o atributos, el personaje conserva el ejemplar equipado en su ranura al entrar o recuperar el inventario desde la base, incluso con la mochila llena. La restauración comprueba el catálogo, la ranura, la clase, la vida del compañero y la combinación de las manos. Equipar un ítem aplica los requisitos vigentes, incluso si el mismo personaje lo llevaba puesto antes. El alta de personajes valida sus equipos iniciales con esos mismos requisitos. Desde P3, una clase quitada se trata igual que un requisito que subió: la pieza queda puesta hasta que se la saque.
