# Habilidades

2026-12-24. **Modelo integrado en [#188](https://github.com/GenmuOnline/mu-server/pull/188).** Sigue el mismo criterio que los [ítems](items.md): una clave propia, el número del cliente solo en el adaptador y una revisión publicada en PostgreSQL. El [plan del catálogo de datos](planes/2026-12-24-catalogo-de-datos.md) dice en qué orden se construye.

- **«A implementar (E1)»** nombra la unidad del plan que lo trae.
- Las ramas de las tareas 20 a 25 se compararon con `e42459b`. El [plan](planes/2026-12-24-catalogo-de-datos.md#las-ramas-en-curso) identifica las revisiones originales. El [relevo de combate](planes/2026-12-22-stage-4-handoff.md#por-dónde-seguir) indica qué se integró después.
- **Clases:** DW es Dark Wizard, DK Dark Knight, EL Fairy Elf, MG Magic Gladiator y DL Dark Lord. SM, BK y ME son las evoluciones: Soul Master, Blade Knight y Muse Elf.

## Qué funciona hoy y qué falta

En el punto de partida, `e42459b`, todavía no había habilidades. El [catálogo actual](../../generations/season-1/content/skills.toml) incluye 41. En la generación incluida, el Dark Wizard empieza con [Energy Ball](../../generations/season-1/content/classes.toml#L4). El equipo otorga [Triple Shot](../../generations/season-1/content/items.toml#L88) y el pergamino enseña [Fire Ball](../../generations/season-1/content/items.toml#L255).

| Pieza | Qué traen las ramas | A implementar |
|---|---|---|
| Catálogo | E1 y las entregas de habilidades de las tareas 22 a 25, con 41 claves | La revisión publicada (P1, P2) |
| Las otras trece | Nada | [Cada una con la regla que necesita](#las-trece-que-todavía-no-tienen-rama) |
| Habilidades aprendidas | La tabla `character_skills`, [por clave](#habilidades-aprendidas) (E1, #190) | La revisión publicada contra la que se comprueban las claves (P1, P2) |
| Aprender con un pergamino o un orbe | Sí (tarea 21), con `teaches_skill` separado de `grants_skill` (E2) | Los pergaminos y orbes de las demás habilidades |
| Usarlas | Sí, con las habilidades que el personaje ya conoce (tareas 22 a 25) | Las habilidades y efectos que faltan, y contrastar el resultado con el cliente original |
| Habilidad que da el equipo | `grants_skill` la suma a la lista mientras la pieza está puesta | Incorporar el resto del equipo en E9 |
| Editor | No | P5 |

## Decisiones del 2026-12-24

| Decisión del dueño | Por qué | Dónde se aplica |
|---|---|---|
| **Lo aprendido se guarda por clave propia.** El número del cliente es la representación de un perfil | Un número corregido, o un segundo cliente con otros números, no le quita nada a nadie | [Habilidades aprendidas](#habilidades-aprendidas) |
| **Manda la tabla del cliente** en lo que el jugador ve o el cliente comprueba | El cliente mira maná, AG, energía y alcance antes de mandar el pedido. Con otro número, el botón no responde o el servidor rechaza | [La tabla](#la-tabla-de-habilidades) |
| **El Dark Lord no tiene la 18 ni las 19 a 23** | El servidor original no se las da. Se leyó en los ejecutables descompilados | [El Dark Lord](#el-dark-lord) |
| **Se editan desde el panel,** en otra página del lanzador de las zonas | Balancear sin esperar una entrega de código | [Qué puede cambiar el panel](#qué-puede-cambiar-el-panel) |
| **El panel cambia solo lo que el cliente no usa para frenar,** con aviso de que la pantalla seguirá mostrando otro número | Con otro requisito u otro costo, el botón del cliente no responde o el servidor rechaza | [Qué puede cambiar el panel](#qué-puede-cambiar-el-panel) |
| **No hay ninguna base con partidas que conservar** donde se haya aplicado la migración de habilidades | Ninguna rama se publicó | La clave entra en la misma migración, sin convertir nada |

## Una habilidad

A implementar (E1 a E3).

```toml
[skills.fire_ball]
client = { number = 4 }
classes = ["dark_wizard", "magic_gladiator", "dark_lord"]
requires = { energy = 40 }
cost = { mana = 3 }
range = 6
target = { kind = "enemy" }
damage = { school = "magic", base = 8, element = "fire" }

[skills.twisting_slash]
client = { number = 41 }
classes = ["dark_knight", "magic_gladiator"]
requires = { level = 80 }
cost = { mana = 10, ag = 10 }
range = 2
target = { kind = "around", radius = 4 }

[skills.twisting_slash.damage]
school = "weapon"
percent = { base = 200, energy_divisor = 10, by_class = { magic_gladiator = { energy_divisor = 30 } } }
element = "wind"

[skills.greater_defense]
client = { number = 27 }
classes = ["fairy_elf"]
requires = { energy = 72 }
cost = { mana = 30 }
range = 6
target = { kind = "ally" }

[[skills.greater_defense.effects]]
kind = "raise_defense"
amount = { base = 2, per_skill_level = 2, energy_divisor = 8 }
receiver_percent = { dark_wizard = 90, dark_knight = 110 }
seconds = 60

[skills.defense]
client = { number = 18 }
classes = ["dark_knight", "magic_gladiator"]
cost = { mana = 30 }
target = { kind = "self" }
effects = [{ kind = "reduce_damage", percent = 50, seconds = 4 }]

[skills.summon_goblin]
client = { number = 30 }
classes = ["fairy_elf"]
requires = { energy = 30 }
cost = { mana = 40 }
target = { kind = "self" }
summons = "goblin"
```

| Campo | Qué dice | Regla | Reemplaza en las ramas a |
|---|---|---|---|
| Clave | El nombre propio | Igual que [la de un ítem](items.md#la-clave) | `key` |
| `client` | El número, de 1 a 255 | Único. Lo lee solo el [adaptador](#el-adaptador-de-cada-cliente) | `number` |
| `classes` | Quién puede usarla | `dark_knight` incluye a su evolución y `blade_knight` la exige. Quién puede aprenderla lo dicen a la vez el ítem y la habilidad | La lista con `promoted` |
| `requires` | `level`, `strength`, `agility`, `energy`, `command` | **Lo que pide aprenderla,** en valores finales y [en este solo lugar](#los-requisitos-en-un-solo-lugar) | `required_level`, `required_energy` |
| `cost` | `mana` y `ag` de cada uso | Ausente es 0 | `mana`, `ag` |
| `range` | Hasta cuántas celdas llega | Ausente es 0: sobre quien la usa, o a su alrededor | `range` |
| `target` | [A quién alcanza](#el-blanco) y el `radius` | `radius` es obligatorio cuando alcanza a varios y prohibido en los demás | `effect` |
| `damage` | `school`, con `base` o `percent`, y `element` | [Abajo](#el-daño) | `damage`, `weapon_scaling`, `shoots` |
| `effects` | [Lo que hace además de pegar](#los-efectos) | Una lista cerrada en Rust, con cantidades y duración | `heal`, `defense_raise`, `damage_raise`, `fortitude`, `barrier`, `halving`, `critical_increase`, `teleport` |
| `summons` | La clave del monstruo que trae | Tiene que existir en la última revisión de monstruos | `species`, con el número |

- **`equipment_only` desaparece.** Una habilidad se aprende si algún ítem la enseña o si una clase empieza con ella. Si solo la otorga el equipo, no se aprende. Las dos cosas salen de los ítems y las clases, y no hay que repetirlas.
- **Una habilidad que nadie da es un aviso** al publicar y al arrancar, no un error. Los datos pueden llegar antes que su ítem.
- **La espera entre dos usos entra con la regla que la mire.** El cliente ya la tiene en tres de esta lista y la controla solo: Earthshake 10 s, Summon 30 s y Electric Spike 5 s. Ninguna rama la comprueba.
- **Los nombres de las evoluciones** se declaran en [classes.toml](../../generations/season-1/content/classes.toml) con `evolution` (E1). Hoy ningún personaje puede evolucionar, así que nadie puede aprender todavía las siete que lo piden.

### Los requisitos, en un solo lugar

Van en la habilidad y no en el pergamino. Son números finales: 40 de energía es 40 de energía. Hay dos motivos:

- **La tabla de habilidades del cliente no alcanza.** Guarda la energía en un byte, y a Nova la deja en 2. Su pergamino pide 1.052.
- **Un orbe puede enseñar siete.** El Orb of Summoning enseña una distinta en cada nivel, cada una con su energía.

**Al aprender** se comprueba todo lo que diga `requires`. El cliente mira nivel, energía y fuerza antes de mandar el pedido (MuRet `e4b5ed16`, `Client/src/game/Items/GridItemUse.cpp:93–118`). El servidor original mira fuerza y agilidad y no compara nivel ni energía ([evidencia](evidencia/etapa-4.md#aprender-fire-ball)). La tarea 21 ya comprueba los cuatro. El mando se suma con la primera habilidad que lo pida.

**Al usarla el servidor no vuelve a mirarlos,** igual que el original ([F89](evidencia/etapa-4.md#habilidades)). El cliente sí vuelve a mirar la energía, con su tabla: `nivel × energía × 4 / 100 + 20`, o nada si la energía es 0 (MuRet `e4b5ed16`, `Client/src/game/Skills/Skill551f40.cpp:26–41`). Al Dark Lord le mira además el mando (`Client/src/game/Skills/HeroSkillsKnight.cpp:179–191`). En las que vienen con el arma o el escudo, de la 18 a la 23, solo mira el maná y la espera (`Client/src/game/Skills/HeroSkillCasts.cpp:669–720`).

**Una habilidad que nadie enseña no lleva `requires`.** Energy Ball viene con el Dark Wizard y Triple Shot la da el arco. La tarea 21 les había escrito 28 y 20 de energía. El cliente no les pide nada, así que no se piden (E2).

### El blanco

| `kind` | Quién elige | Ejemplos |
|---|---|---|
| `enemy` | El cliente nombra un blanco | Fire Ball, Death Stab |
| `ally` | El cliente nombra un jugador, que puede ser uno mismo | Heal, Greater Defense |
| `self` | Nadie: cae en quien la usa | Defense, Greater Fortitude, las invocaciones |
| `cell` | El cliente nombra una celda | Teleport |
| `around` | El servidor: todos los que estén a `radius` de la celda anunciada | Twisting Slash, Nova |
| `listed` | El cliente manda la lista, y el servidor comprueba que cada uno esté a `radius` | Evil Spirit, Hellfire |
| `enemy_then_listed` | Un blanco nombrado, y después una lista | Cometfall, Ice Arrow |

Las que alcanzan al grupo suman su tipo con el bloque de grupos de la etapa. Soul Barrier cubre a un compañero. Greater Fortitude e Increase Critical Damage, a todos ([F98, F103 y F107](evidencia/etapa-4.md#habilidades)). Hasta entonces las tres son `self` y solo cubren a quien las usa, como en la rama de la tarea 24.

### El daño

| `school` | Con qué pega | Lleva |
|---|---|---|
| `magic` | Con la magia de quien la usa, más el daño de la habilidad | `base` |
| `weapon` | Con el arma, multiplicada | `percent` |
| `bow` | Igual, con un arco o una ballesta, y cada uso gasta una flecha o un virote | `percent` |

- **`base` y `percent` no van juntos.** La tabla del cliente trae un daño base también en doce habilidades de arma. El servidor original no lo suma: usa el daño físico ([F94](evidencia/etapa-4.md#habilidades)), que sale de las manos ([F24](evidencia/etapa-4.md#atributos-y-golpe)). Las ramas tampoco lo suman.
- **`element` es opcional en las tres.** Dice qué resistencia se mira para el veneno, el hielo y el empuje ([F95 y F96](evidencia/etapa-4.md#habilidades)). Las 41, 42, 43, 51, 52, 55 y 62 son de arma y también lo tienen en la tabla del cliente.
- **La cuenta, el orden y los redondeos siguen en Rust.** Los datos dicen cuánto.

### Los efectos

| `kind` | Qué hace | Números | Quién lo usa |
|---|---|---|---|
| `heal` | Devuelve vida en el momento | `amount` | Heal |
| `raise_defense` | Suma defensa | `amount`, `receiver_percent`, `seconds` | Greater Defense |
| `raise_damage` | Suma daño después de restar la defensa | `amount`, `receiver_percent`, `seconds` | Greater Damage |
| `raise_maximum_life` | Sube la vida máxima un porcentaje | `percent`, `seconds` | Greater Fortitude |
| `mana_shield` | Quita un porcentaje de cada golpe mientras alcance el maná | `percent`, `mana_percent`, `seconds` | Soul Barrier |
| `reduce_damage` | Quita un porcentaje de cada golpe | `percent`, `seconds` | Defense |
| `raise_left_hand_damage` | Sube el daño máximo de la mano izquierda | `percent`, `seconds` | Increase Critical Damage |
| `teleport` | Mueve a quien la usa | `reach` | Teleport |
| `poison` | Quita vida cada tanto | Los de su regla (F95) | Poison y Decay |
| `slow` | Frena | Los de su regla (F95) | Ice e Ice Storm |
| `push` | Corre al blanco una celda | Los de su regla (F96) | Lightning y las cinco de arma |
| `root` | Lo deja quieto | 40 de cada 100 veces (F105) | Ice Arrow |
| `lower_defense` | Le baja la defensa | 45 de cada 100 veces, 10 % durante 10 s (F105) | Fire Slash del Magic Gladiator |

**Los cinco últimos no existen todavía en ninguna rama.** El servidor ya sortea veneno y hielo para la Crystal Sword y el anillo de transformación ([substitution.rs](../../crates/game/src/combat/substitution.rs#L36-L41)), pero no deja el efecto puesto en el monstruo. Es [lo que queda de la tarea 22](planes/2026-12-24-catalogo-de-datos.md#las-ramas-en-curso).

## Cantidades

Hay una sola forma de decir «tanto, más algo que crece». Reemplaza a las cinco que hoy tienen las ramas: `WeaponScaling` en la 22, y `Growth`, `Fortitude`, `Barrier` y `CriticalIncrease` en la 24. La usan también las [opciones de los ítems](items.md#opciones).

Una cantidad suma los términos que traiga. Un número suelto vale como `base`.

| Término | Qué suma | Dónde se admite |
|---|---|---|
| `base` | Un número fijo | En todas |
| `per_skill_level` | Ese número por cada nivel de la habilidad | Habilidades |
| `strength_divisor`, `agility_divisor`, `vitality_divisor`, `energy_divisor` | El atributo de quien la usa, dividido por ese número | Habilidades |
| `by_class` | Cambia cualquiera de los términos según la clase de quien la usa | Habilidades |
| `per_item_level` | Ese número por cada nivel del ítem | Opciones |
| `character_level_divisor` | El nivel del personaje, dividido por ese número | Opciones |

- **Un término que no corresponde es un error,** y un divisor nunca es 0.
- **El porcentaje de un arma tiene que pegar.** Cada clase de la habilidad tiene que sacar más de 0 con la energía con la que empieza. El requisito de energía no cuenta: [solo se mira al aprender](#los-requisitos-en-un-solo-lugar). Un `by_class` de otra clase también es un error.
- **El redondeo es de cada efecto y está en Rust.** La defensa que suma la elfa corta la parte de la energía, y el daño conserva la fracción hasta el final. La rama de la tarea 24 ya lo hace así.
- **No es un lenguaje de fórmulas.** Una cuenta que no entre en esta suma es una regla nueva, en Rust.
- **Un porcentaje de arma solo admite `base` y `energy_divisor` por ahora,** porque un lanzamiento solo trae la energía. Los otros términos son un error al cargar. Los [efectos de soporte](#lo-que-trae-la-tarea-24) los admiten todos.

Estos son los números de cada efecto. Salen de la evidencia y no del cliente, que no los trae en su tabla.

| Habilidad | Cuánto | Cuánto dura | Fuente |
|---|---|---|---|
| `heal` | 5, más 5 por nivel, más energía / 5 | | F101 |
| `greater_defense` | 2, más 2 por nivel, más energía / 8. DW recibe el 90 % y DK el 110 % | 60 s | F101 |
| `greater_damage` | 3, más 3 por nivel, más energía / 7. DW recibe el 90 % y DK el 110 % | 60 s | F101 |
| `greater_fortitude` | 12 %, más vitalidad / 100, más energía / 60 | 60 s, más energía / 10 | F103 |
| `soul_barrier` | 5 %, más agilidad / 2.000, más energía / 900. Cada golpe cuesta 2 % del maná | 5 s, más energía / 100 | F98 |
| `defense` | 50 % | 4 s | F99 |
| `increase_critical_damage` | 150 % del daño máximo de la mano izquierda | 60 s | F107 |
| `falling_slash`, `lunge`, `uppercut`, `cyclone`, `slash`, `twisting_slash` | 200 %, más energía / 10. MG divide por 30 | | F100 |
| `rageful_blow` | 240 %, más energía / 10 | | F100 |
| `death_stab` | 230 %, más energía / 10 | | F100 |
| `triple_shot` | 100 % | | F100 |
| `ice_arrow` | 200 % | | F105 |
| `penetration` | 250 % | | F105 |
| `fire_slash`, `power_slash`, `electric_spike` | 230 %, más energía / 30 | | F105, F106 |

## La tabla de habilidades

Son 54: las 53 que un ítem o una clase puede dar en el 1.02i, y Force, que hoy no la da nadie. El maná, el AG, el alcance, los requisitos, las clases y el elemento son de la tabla del cliente (`skill.bmd` e `item.bmd` de MuRet `e4b5ed16`, con el [SHA-256 de cada una](items.md#fuentes-política-y-decisiones-con-motivo)). La última columna dice qué tarea la trae.

- **«Pide»** es lo que hace falta para aprenderla.
- **«Costo»** es maná y AG.
- **¹** marca un radio elegido por nosotros, porque ninguna fuente lo dice.

### Magia

| Nº | Clave | Clases | La enseña | Pide | Costo | Alcance | Blanco | Daño o efecto | Tarea |
|---:|---|---|---|---|---|---:|---|---|---|
| 1 | `poison` | DW, MG | (15, 0) | Energía 140 | 42 | 6 | `enemy` | 12, veneno. Envenena | Falta |
| 2 | `meteorite` | DW, MG | (15, 1) | Energía 104 | 12 | 6 | `enemy` | 21, tierra | Falta |
| 3 | `lightning` | DW, MG | (15, 2) | Energía 72 | 15 | 6 | `enemy` | 17, rayo. Empuja | Falta |
| 4 | `fire_ball` | DW, MG, [DL](#el-dark-lord) | (15, 3) | Energía 40 | 3 | 6 | `enemy` | 8, fuego | 20 |
| 5 | `flame` | DW, MG | (15, 4) | Energía 160 | 50 | 6 | `listed`, 2 | 25, fuego | 23 |
| 6 | `teleport` | DW | (15, 5) | Energía 88 | 30 | 6 | `cell` | Hasta 8 celdas por eje | 25 |
| 7 | `ice` | DW, MG | (15, 6) | Energía 120 | 38 | 6 | `enemy` | 10, hielo. Frena | Falta |
| 8 | `twister` | DW, MG | (15, 7) | Energía 180 | 60 | 6 | `listed`, 2 | 35, viento | 23 |
| 9 | `evil_spirit` | DW, MG | (15, 8) | Energía 220 | 90 | 6 | `listed`, 8¹ | 45 | 23 |
| 10 | `hellfire` | DW, MG | (15, 9) | Energía 260 | 160 | 0 | `listed`, 3 | 120, fuego | 23 |
| 11 | `power_wave` | DW, MG | (15, 10) | Energía 56 | 5 | 6 | `enemy` | 14 | Falta |
| 12 | `aqua_beam` | DW, MG | (15, 11) | Energía 345 | 140 | 6 | `listed`, 8¹ | 80, agua | 23 |
| 13 | `cometfall` | DW, MG | (15, 12) | Energía 500 | 150 | 3 | `enemy_then_listed`, 2 | 70, rayo | 23 |
| 14 | `inferno` | DW, MG | (15, 13) | Energía 724 | 200 | 0 | `listed`, 3 | 100, fuego | 23 |
| 15 | `teleport_ally` | SM | (15, 14) | Energía 644 | 90 y 25 | 6 | Un compañero y una celda | Lo mueve | Falta |
| 16 | `soul_barrier` | DW | (15, 15) | Energía 408 | 70 y 22 | 6 | `self` | `mana_shield` | 24 |
| 17 | `energy_ball` | DW, MG | DW empieza con ella | | 1 | 6 | `enemy` | 3 | 20 |
| 38 | `decay` | SM | (15, 16) | Energía 953 | 110 y 7 | 6 | `around`, 4 | 95, veneno. Envenena | 23 |
| 39 | `ice_storm` | SM | (15, 17) | Energía 849 | 100 y 5 | 6 | `around`, 4 | 80, hielo. Frena | 23 |
| 40 | `nova` | SM | (15, 18) | Energía 1.052 | 180 y 45 | 6 | `around`, 10 | 250, fuego | 23 |

### Armas

| Nº | Clave | Clases | La enseña u otorga | Pide | Costo | Alcance | Blanco | Tarea |
|---:|---|---|---|---|---|---:|---|---|
| 18 | `defense` | DK, MG | [Escudos](#qué-ítem-otorga-cada-una) | | 30 | 0 | `self` | 24 |
| 19 | `falling_slash` | DK, MG | [Armas](#qué-ítem-otorga-cada-una) | | 9 | 3 | `enemy`. Empuja | 22 |
| 20 | `lunge` | DK, MG | Armas | | 9 | 2 | `enemy`. Empuja | 22 |
| 21 | `uppercut` | DK, MG | Armas | | 8 | 2 | `enemy`. Empuja | 22 |
| 22 | `cyclone` | DK, MG | Armas | | 9 | 2 | `enemy`. Empuja | 22 |
| 23 | `slash` | DK, MG | Armas | | 10 | 2 | `enemy`. Empuja | 22 |
| 41 | `twisting_slash` | DK, MG | (12, 7) | Nivel 80 | 10 y 10 | 2 | `around`, 4. Viento | 23 |
| 42 | `rageful_blow` | BK | (12, 12) | Nivel 170 | 25 y 20 | 3 | `around`, 4. Tierra | 23 |
| 43 | `death_stab` | BK | (12, 19) | Nivel 160 | 15 y 12 | 2 | `enemy`. Viento | 22 |
| 47 | `impale` | DK, MG | (12, 13) | Nivel 28 | 8 | 3 | `enemy` | Falta |
| 48 | `greater_fortitude` | DK | (12, 14) | Nivel 120 | 22 y 24 | 0 | `self` | 24 |
| 49 | `fire_breath` | DK | Horn of Dinorant (13, 3) | | 9 | 3 | `enemy` | Falta |
| 55 | `fire_slash` | MG | (12, 16) | Fuerza 596 | 15 y 20 | 2 | `listed`, 4¹. Veneno | 23 |
| 56 | `power_slash` | MG | Armas | | 15 | 5 | `around`, 5 | 23 |

### Elfa

| Nº | Clave | Clases | La enseña u otorga | Pide | Costo | Alcance | Blanco | Tarea |
|---:|---|---|---|---|---|---:|---|---|
| 24 | `triple_shot` | EL | [Arcos y ballestas](#qué-ítem-otorga-cada-una) | | 5 | 6 | `listed`, 8¹ | 20 y 23 |
| 26 | `heal` | EL | (12, 8) | Energía 52 | 20 | 6 | `ally` | 24 |
| 27 | `greater_defense` | EL | (12, 9) | Energía 72 | 30 | 6 | `ally` | 24 |
| 28 | `greater_damage` | EL | (12, 10) | Energía 92 | 40 | 6 | `ally` | 24 |
| 30 | `summon_goblin` | EL | (12, 11) +0 | Energía 30 | 40 | 0 | Trae la especie 26 | 25 |
| 31 | `summon_stone_golem` | EL | (12, 11) +1 | Energía 60 | 70 | 0 | Trae la especie 32 | 25 |
| 32 | `summon_assassin` | EL | (12, 11) +2 | Energía 90 | 110 | 0 | Trae la especie 21 | 25 |
| 33 | `summon_elite_yeti` | EL | (12, 11) +3 | Energía 130 | 160 | 0 | Trae la especie 20 | 25 |
| 34 | `summon_dark_knight` | EL | (12, 11) +4 | Energía 170 | 200 | 0 | Trae la especie 10 | 25 |
| 35 | `summon_bali` | EL | (12, 11) +5 | Energía 210 | 250 | 0 | Trae la especie 150 | 25 |
| 36 | `summon_soldier` | EL | (12, 11) +6 | Energía 300 | 350 | 0 | Trae la especie 151 | 25 |
| 51 | `ice_arrow` | ME | (12, 18) | Agilidad 646 | 10 y 12 | 8 | `enemy_then_listed`, 10¹. Hielo | 23 |
| 52 | `penetration` | EL | (12, 17) | Nivel 130 | 7 y 9 | 6 | `listed`, 8¹. Viento | 23 |

**La energía de las invocaciones es la del cliente.** La escribe en su código, de 30 a 300 (MuRet `e4b5ed16`, `Client/src/game/Kernel/ItemState.cpp:30, 290–296`). El GameServer tiene otra, de 300 a 3.000, y no la compara al usar el orbe ([F88](evidencia/etapa-4.md#habilidades)).

### Dark Lord

| Nº | Clave | Clases | La enseña u otorga | Pide | Costo | Alcance | Blanco | Tarea |
|---:|---|---|---|---|---|---:|---|---|
| 60 | `force` | DL | Nadie | | 10 | 4 | `enemy` | Falta |
| 61 | `fire_burst` | DL | (12, 21) | Energía 79 | 25 | 6 | `enemy` | Falta |
| 62 | `earthshake` | DL | Dark Horse (13, 4) | | 0 y 50 | 10 | Con su regla. Rayo | Falta |
| 63 | `summon_party` | DL | (12, 22) | Energía 153 y mando 400 | 70 y 30 | 0 | El grupo | Falta |
| 64 | `increase_critical_damage` | DL | (12, 23) | Energía 102 y mando 300 | 50 y 50 | 0 | `self` | 24 |
| 65 | `electric_spike` | DL | (12, 24) | Energía 126 y mando 340 | 0 y 100 | 10 | `around`, 4 | 23 |
| 66 | `force_wave` | DL | Siete cetros | | 10 | 4 | Con su regla | Falta |

**Quedan fuera** la 44, 45, 46, 57, 73, 74 y 76. Están en la tabla del cliente y ningún ítem las da. También la 50 y las que van de la 67 a la 72 y de la 200 a la 204, que no son de un personaje jugador o no tienen quién las enseñe.

### Qué ítem otorga cada una

Según la tabla del cliente, por grupo y número. Es el dato de `grants_skill`.

| Habilidad | Ítems |
|---|---|
| `defense` | Escudos (6, 4) a (6, 13) |
| `falling_slash` | (0, 12), (1, 2), (1, 3), (1, 5) a (1, 8), (2, 1), (2, 3), (2, 4) |
| `lunge` | (0, 3), (0, 6), (0, 9), (0, 11), (3, 4) |
| `uppercut` | (0, 4), (0, 7), (0, 8) |
| `cyclone` | (0, 5), (0, 10), (0, 13), (0, 14), (0, 16), (0, 19), (0, 20), (0, 22), (3, 0), (3, 7) a (3, 10) |
| `slash` | (0, 15), (0, 17), (0, 18), (2, 5), (2, 6) |
| `power_slash` | (0, 21), (0, 23), (0, 31) |
| `triple_shot` | Arcos (4, 0) a (4, 6), (4, 17), (4, 20) y (4, 21). Ballestas (4, 8) a (4, 14), (4, 16), (4, 18) y (4, 19) |
| `force_wave` | Cetros (2, 8) a (2, 14) |
| `fire_breath` | Horn of Dinorant (13, 3) |
| `earthshake` | Dark Horse (13, 4) |

El escudo se reconoce por su `grants_skill = "defense"` y la opción de habilidad, sin mirar su número. El cliente se la da a los escudos 4 a 13 y no a los 14 a 16. Ninguno de esos diez está todavía en el catálogo, así que hoy nadie la recibe.

### El Dark Lord

**No tiene la 18 ni las 19 a 23.** Es la única excepción a «manda la tabla del cliente», y la decidió el dueño el 2026-12-24. La tabla del cliente lo marca en las seis. El servidor original no se las da por ningún camino: no las aprende, el equipo no se las otorga, no las lanza y no las carga si estaban guardadas.

- **MyDll** le da a esa clase la 2 a la 7, la 60 a la 74 y la 76. Para las demás deja que decida el GameServer (`MyDLL-Research` `56a39acd`, `static/original/asm/0x100291dc.asm:7–42`).
- **El GameServer** guarda cuatro clases por habilidad. Para la quinta lee el primer byte de la habilidad siguiente, que en estas seis es 0, y contesta que no (`mu-server-repack-research-102i` `7253ea15`, `gameserver/ghidra/out/all/0043b4a0.c:11–43`).
- **Eso se consulta** al aprender y al cargar la lista (`00479050.c:15–31`, `004794b0.c:26–35`, `live/0045c370.c:251–286`), al equiparse (`004797b0.c:11–20, 34`) y al lanzar (`00425f60.c:31–53`).

En el juego, un Dark Lord puede llevar un escudo o un arma con habilidad. La pieza funciona, y su habilidad no aparece en la lista.

**Fire Ball es el caso contrario.** MyDll le permite al Dark Lord tenerla y el cliente no lo marca. La rama de la tarea 20 lo incluye y se conserva, con ese motivo escrito. Hoy no cambia nada en el juego, porque el pergamino es de Dark Wizard y Magic Gladiator y nadie más puede aprenderla. La misma lectura de MyDll alcanza a la 2, 3, 5, 6 y 7, y ahí las ramas no lo suman. No hace falta: tampoco podría aprenderlas.

### Lo que trae la tarea 24

El jugador elige una habilidad de su lista y señala a un personaje con el [pedido `19`](../protocols/custom-1.02.09/game/skill-attack.md). Para usarla sobre sí mismo señala su propio número. La sesión identifica al destinatario al poner el pedido en cola y vuelve a comprobarlo en el turno. Ambos tienen que seguir vivos y conectados. El otro jugador tiene que estar a la vista, en el mismo mapa y dentro del alcance de la habilidad. Si cualquiera de los dos muere, se desconecta o cambia de mapa, el pedido queda sin efecto aunque regrese antes del turno. Un pedido anterior a la confirmación del ingreso o la reaparición se descarta sin gastar maná ni AG.

Al volver durante la gracia, el jugador usa el número de su nueva conexión para curarse. Los demás siguen usando el número que ven en el mundo. El [aviso de éxito](../protocols/custom-1.02.09/game/skill-shown.md) de una habilidad de apoyo llega a quien la lanza, a quienes ven al lanzador y al destinatario, una vez por persona. El paquete usa el número de sesión para el personaje propio y el número de objeto del mundo para los demás. Avisar al destinatario aunque no vea al lanzador es una [diferencia deliberada respecto del 1.02i](../differences.md), aprobada por el dueño el 26 de diciembre de 2026. Falta comprobar si el cliente original muestra la animación cuando el lanzador está fuera de su vista.

| Habilidad | Quién la recibe ahora | Qué ve el jugador |
|---|---|---|
| `heal` | La elfa u otro jugador a seis celdas o menos | La vida actual, incluso si ya estaba al máximo. Con 200 de energía y habilidad de nivel 0 recupera hasta 45 puntos. |
| `greater_defense`, `greater_damage` | La elfa u otro jugador a seis celdas o menos | La mejora dura 60 segundos. Otro lanzamiento reemplaza el aporte y renueva el plazo. |
| `soul_barrier` | Quien la lanza | El golpe muestra el daño reducido y se actualiza el maná gastado al absorberlo. |
| `greater_fortitude` | Quien la lanza | Sube el máximo de vida. Al vencer, baja el máximo y se recorta la vida que lo exceda. |
| `defense` | Quien tiene el escudo con la opción de habilidad en la mano izquierda | El cliente propio hace el gesto. Los demás reciben la [acción de guardia](../protocols/custom-1.02.09/game/action-shown.md). |
| `increase_critical_damage` | Quien la lanza | Aumenta el máximo de daño de la mano izquierda durante 60 segundos. La probabilidad de crítico sigue igual. |

La sesión cobra el maná y el AG de una sola vez. El jugador sin recursos pierde el turno de ataque, conserva ambos saldos y no produce el efecto. Las mejoras se calculan sobre el equipo actual. Al subir de nivel se recupera la vida hasta el máximo base y sigue vigente el máximo temporal ([F52 y F103](evidencia/etapa-4.md)). Morir o salir del mundo borra las mejoras. Durante la gracia de desconexión el reloj sigue corriendo.

Quien entra en vista recibe las marcas de los efectos activos en [`12`](../protocols/custom-1.02.09/game/players-appear.md). El vencimiento se avisa al jugador y a quienes lo ven mediante [`1B`](../protocols/custom-1.02.09/game/skill-cancelled.md). La guardia del escudo termina en el cliente sin ese aviso.

**Cómo probarlas.** Las [pruebas de sesión](../../apps/mu-world/tests/behavior/aid.rs) usan personajes con habilidades aprendidas y una copia de la generación para probar el escudo. El catálogo inicial aún no trae los ítems de estas siete habilidades. Los escudos, pergaminos y orbes corresponden a [E9](planes/2026-12-24-catalogo-de-datos.md#e9-los-datos).

- **Un efecto por habilidad.** La curación y los aumentos de defensa y daño de la elfa piden `target = ally`. La guardia del escudo protege a quien lo lleva. Barrera, fortaleza y aumento de crítico usan `self` hasta que haya grupos.
- **Un nivel de habilidad de más de 7 cuenta como 0** (F101).
- **Al cargar se mira lo máximo que pueden dar las duraciones y el porcentaje de `reduce_damage`,** por clase: nivel de habilidad 7 y cada atributo en 65.535. Una duración que aun así da 0 es un error. Si la habilidad no tiene clases, se miran los términos comunes.
- **El porcentaje de `reduce_damage` no puede pasar de 100** con esos mismos máximos, aunque crezca con el nivel o un atributo.

### Las trece que todavía no tienen rama

| Habilidades | Qué falta | Con qué llega |
|---|---|---|
| `poison`, `lightning`, `ice` | Los [efectos que duran sobre un monstruo](#los-efectos). También les faltan a `decay`, `ice_storm`, `ice_arrow`, `fire_slash` y las cinco de arma, que por ahora solo hacen el daño | Lo que queda de la tarea 22 |
| `meteorite`, `power_wave` | Solo sus datos | Lo que queda de la tarea 22 |
| `fire_burst` | Su porcentaje, 346 % más energía / 5 (F106) | Lo que queda de la tarea 22 |
| `impale` | El cliente solo la usa montado y con una lanza (MuRet `e4b5ed16`, `Client/src/game/Skills/HeroSkills.cpp:275–283`). El porcentaje depende de la montura (F104) | Las mascotas y las armas de dos manos (E11) |
| `fire_breath` | El Horn of Dinorant, que la otorga | Las mascotas (E11) |
| `teleport_ally`, `summon_party` | El grupo | Las tareas 26 a 28 |
| `force_wave` | Su porcentaje tiene dos lecturas: F106 y los [coeficientes de MyDll](evidencia/etapa-4.md#coeficientes-de-mydll) | Sin tarea. Hace falta decidir la lectura, y que estén los cetros (E9) |
| `earthshake` | El Dark Horse | El plan propio de las mascotas del Dark Lord |
| `force` | Quién la da. Al entrar, el GameServer intenta agregársela a la clase 4 y la comparación no se cumple (F86) | Nada previsto |

## El adaptador de cada cliente

El perfil de cliente traduce la clave al número. Hoy hay uno, `custom-1.02.09`.

- **Un número repetido o fuera de 1 a 255 es un error al publicar.**
- **Una habilidad sin número en un perfil** no se le puede mostrar a ese cliente. Para `custom-1.02.09` es un error al publicar, porque es el único.
- **La lista del personaje** lleva por cada habilidad el lugar, el número y el nivel. El nivel va en cinco bits, así que llega hasta 31.
- **Los 20 lugares de la lista** son una regla del original ([F86](evidencia/etapa-4.md#habilidades)) y no un dato de una habilidad. La rama de la tarea 20 los escribe en `skills.toml`. Con P2 pasan al perfil de juego del mundo, que sigue siendo un archivo del servidor.

## Habilidades aprendidas

Integrado a `main` con #190 (E1). Publicar el catálogo en la base es de P1 y P2. `character_skills` guarda una fila por habilidad aprendida. La trae la migración 0011 de la tarea 20, que se corrige en el lugar porque todavía no se publicó.

| Columna | Qué guarda |
|---|---|
| `character_id` | De quién es. Se borra con el personaje |
| `skill_key` | La clave. Junto con el personaje es la clave primaria: nadie la aprende dos veces |
| `position` | El lugar en la lista, desde 0. No se repite en un personaje |
| `level` | De 0 a 31 |

- **No lleva clave ajena al catálogo.** Cada revisión tiene su copia de la habilidad, y dos mundos pueden estar en revisiones distintas. La clave se comprueba en Rust.
- **Lo que da el equipo no se guarda.** Aparece en la lista mientras la pieza está puesta, en el primer lugar libre.
- **La habilidad inicial de la clase se guarda** en la misma transacción que crea el personaje.

| Qué cambia en el catálogo | Qué le pasa a quien la aprendió |
|---|---|
| El número del cliente | Nada. La lista se arma con el número nuevo |
| Los requisitos | Nada. Solo cuentan al aprender |
| Se le quita la clase del personaje | La fila se conserva en su lugar y no se muestra. Si la clase vuelve, la habilidad vuelve |
| Ningún ítem la enseña más | La conserva y la usa |
| Se retira | Nadie más la aprende. Quien la tiene la conserva y la usa |

**Borrar una clave pide que nadie la tenga.** Se comprueba en la transacción que publica. Si hay una sola fila, no se borra: se retira. Si alguien la aprende entre esa publicación y el reinicio, el mundo no arranca y nombra la clave.

**Al arrancar** el mundo comprueba dos cosas de lo guardado: que la clave exista y que el lugar entre en la lista. Si algo falla, se detiene y dice qué fila es, como la rama de la tarea 20. Esa rama también se detiene ante una habilidad «solo de equipo», y eso se quita: con el dato deducido, retirar un pergamino dejaría a los mundos sin arrancar.

**Una clave desconocida que aparece después de arrancar** no deja afuera a nadie. Pasa cuando otro mundo, con una revisión más nueva, enseñó algo que este no conoce. La fila se conserva y no se muestra ([la misma regla que los ítems](items.md#nadie-queda-afuera)). La rama de la tarea 20 ya lo hace.

### Aprender

La trae la tarea 21. El orden de los controles no cambia con el formato.

1. El ítem está en la mochila, enseña una habilidad del catálogo y el ejemplar es válido.
2. Alcanzan la fuerza y la agilidad. Van antes que la clase, como en el original.
3. El ítem y la habilidad admiten la clase.
4. Alcanzan el nivel, la energía y el mando, en ese orden.
5. El personaje no la tiene.
6. Hay un lugar libre.

Después el ítem se destruye y la habilidad se guarda en la misma transacción. Un corte no deja las dos cosas ni ninguna.

**Para aprender cuentan el nivel y los atributos ya guardados.** Antes de enseñar o equipar, el mundo intenta guardar los cambios pendientes. Si la escritura falla, vence el plazo o el cobro de Zen por una muerte retiene la subida de nivel, se comprueba cada requisito con los valores ya confirmados. Si ni siquiera se pueden leer esos valores dentro del plazo, se rechaza el uso. Una lección rechazada responde `26 FD` y el personaje conserva el ítem.

Fire Ball pide 40 de energía. Si el mago tenía 39 y el guardado del punto que lo llevaba a 40 falló, conserva el pergamino y puede volver a intentarlo. Si ya tenía 40 guardados y solo queda pendiente un punto en vitalidad, aprende igual.

El guardado de progreso o de desgaste puede detectar que la sesión perdió la selección del personaje o que otro escritor cambió su revisión (`Stale`). En ambos casos se cierra la conexión sin gastar el ítem. Si la sesión sigue a nombre del mismo token y perdió la selección, o si cambió la revisión por una escritura ajena, se descarta el estado en memoria. Volver dentro de la gracia carga lo guardado. Si otra conexión tomó la sesión, se cierra la anterior y el personaje queda para la nueva.

El gasto de un ítem, incluida una poción, también puede detectar la pérdida de selección. En ese caso se aplica la misma regla. Un conflicto de identificador, una respuesta desconocida o un recibo faltante requieren reconciliar la operación y por sí solos no demuestran que se perdió la selección.

Si hay dudas sobre la selección o quedan puntos sin confirmar, antes de recuperar al personaje durante la gracia se comprueba que el token nuevo siga teniendo al personaje en la revisión conocida o en la de una escritura propia sin respuesta. El recibo de un desgaste permite reconocer su revisión sin descontarlo dos veces. Si otra conexión toma la sesión durante la comprobación, se rechaza ese regreso y la memoria queda para la nueva.

**`teaches_skill` y `grants_skill` son dos campos del ítem** (E2). Un pergamino con `grants_skill` o un arma con `teaches_skill` son un error al cargar. El Orb of Summoning son siete ítems con [nivel fijo](items.md#tres-cosas-separadas), uno por habilidad.

### Usar

La traen las tareas 22 a 25. Cambian de dónde leen los números, no lo que hacen: quién puede lanzarla, qué se cobra, cuándo y qué recibe cada blanco siguen siendo reglas de Rust. Sin maná o sin AG no hay efecto ni cobro. Un arma sin durabilidad conserva su habilidad y aporta 0 de daño, como en el original. Un arco sin flechas también sigue al original: el uso se cobra y no hace daño (`mu-server-repack-research-102i` `7253ea15`, `gameserver/ghidra/out/all/00456687.c:56–88`, `00457b30.c:13–32`). El modelo de combate de la tarea 23 cobra el uso con el carcaj vacío y rechaza sin costo el intento de disparar sin arco ni ballesta. La sesión comprueba el arma y la munición equipadas. Un disparo aceptado gasta una sola flecha o un solo virote aunque después lleguen varias listas. Las listas que se pagaron con la última unidad siguen siendo válidas si el personaje mantiene la habilidad y un arma compatible.

El mundo espera a que el inventario confirme el gasto antes de aplicar el disparo. Si el blanco deja de ser válido o el lanzador entra en una zona segura mientras se guarda la flecha, la flecha ya se gastó. En ese caso no se cobra maná ni AG, no se aplica daño y no se abre otra ventana.

## En la base

A implementar (P1). Las habilidades se publican [en la misma revisión que los ítems](items.md#la-revisión-publicada), porque un pergamino nombra su habilidad. Todas las tablas llevan además la revisión.

| Tabla | Una fila por | Columnas |
|---|---|---|
| `skill_definitions` | Habilidad | `skill_key`, `position`, `is_retired`, `classes`, `required_level`, `required_strength`, `required_agility`, `required_energy`, `required_command`, `mana_cost`, `ag_cost`, `cast_range`, `target_kind`, `target_radius`, `damage_school`, `base_damage`, `damage_percent`, `element`, `summoned_monster_key` |
| `skill_effects` | Efecto de una habilidad | `skill_key`, `position`, `kind`, `amount`, `seconds`, `receiver_percents`, `mana_percent`, `reach` |
| `skill_client_representations` | Habilidad y perfil de cliente | `client_profile`, `skill_key`, `client_number` |

- **`damage_percent`, `amount` y `seconds` son `jsonb`,** porque son [cantidades](#cantidades). `receiver_percents` también. Lo demás son columnas comunes. En un efecto que da un porcentaje, `amount` lo guarda.
- **La base cuida lo que un editor puede romper:** clave y número repetidos, rangos, `target_radius` presente solo cuando alcanza a varios, y `base_damage` solo con magia. Las reglas del juego siguen en Rust.
- **`summoned_monster_key` no lleva clave ajena.** Los monstruos se publican aparte. Que la especie exista se comprueba al publicar cualquiera de las dos revisiones y otra vez al arrancar.
- **`item_definitions` nombra a la habilidad** con `teaches_skill_key` y `grants_skill_key`. Esas dos sí llevan clave ajena, dentro de la misma revisión.

**La exportación** es `skills.toml`, con el formato de [arriba](#una-habilidad). Desde P2 el servidor deja de leerlo y avisa si lo encuentra, igual que con [`items.toml`](items.md#los-archivos-toml-son-una-exportación).

## Qué puede cambiar el panel

A implementar (P5). Son los mismos cuatro grupos que [en los ítems](items.md#qué-puede-cambiar-el-panel).

| Grupo | Campos | Por qué |
|---|---|---|
| **Trabado al cliente** | Clases, requisitos, maná, AG, alcance, espera, tipo de blanco, elemento y número | El cliente los usa para frenar antes de mandar el pedido |
| **Editable con aviso** | Daño base, porcentajes, cantidades y duraciones | El cliente muestra algunos y no usa ninguno para decidir |
| **Libre** | Radios, y retirar una habilidad | El cliente no los trae |
| **De solo lectura** | Qué tipos de efecto lleva y qué especie invoca | Son reglas, no números. Los cambia una entrega nuestra |

- **El cartel de la habilidad muestra el daño y los costos de la tabla del cliente** (MuRet `e4b5ed16`, `Client/src/game/Tooltips/SkillTooltip.cpp:363, 415–430`). El aviso compara contra eso.
- **Soul Barrier ya muestra un número y aplica otro,** también en el 1.02i ([ejemplo](items.md#cómo-avisa)). Rigen los del servidor original.
- **Las excepciones de clase** se conservan y no se cambian desde el panel: el Dark Lord fuera de seis habilidades y dentro de Fire Ball.

## Decisiones con motivo

Estos son los valores que no salen directo de la tabla del cliente, o que las ramas tienen distintos. Cada uno queda en `content_catalog_decisions` con su motivo.

| Habilidad | Campo | Rama | Acá | Motivo |
|---|---|---|---|---|
| Las seis del [Dark Lord](#el-dark-lord) | Clases | Sin DL | Sin DL | Decisión del dueño, contra la tabla del cliente |
| `fire_ball` | Clases | Con DL en la 20, 21 y 22 | Con DL | MyDll lo permite. Sin efecto en el juego |
| `energy_ball` | Clases | DW | DW, MG | Lo marca el cliente |
| `nova` | Daño | 250 | 250 | El cliente trae 0. Las dos tablas del repack no coinciden: 250 y [350](evidencia/etapa-4.md#carga-de-nova). [A decidir](planes/2026-12-24-catalogo-de-datos.md#lo-que-queda-por-decidir-fila-por-fila) |
| `nova` | Alcance | 10 | 6 | El del cliente. El radio sí es 10 (F91) |
| `twisting_slash` | Alcance y daño | 4 y 50 | 2 y ninguno | El alcance es del cliente. El 4 es el radio. Es de arma, así que no lleva daño base |
| `power_slash` | Costo, alcance y daño | 25 y 8, 10, 90 | 15 y 0, 5, ninguno | Los del cliente |
| `electric_spike` | Costo y mando | 100 y 50, sin mando | 0 y 100, mando 340 | Los del cliente |
| `fire_slash` | Fuerza | Sin requisito | 596 | La que pide el orbe en el cliente y en una de las tablas del repack. Con la otra serían 1.091 |
| `increase_critical_damage` | Clave y mando | `critical_damage_increase`, sin mando | Con mando 300 | La clave sigue al nombre del cliente |
| `soul_barrier` | Requisito | Sin requisito | Energía 408 | La del pergamino |
| Las siete invocaciones | Maná y energía | 50 a 400, sin energía | 40 a 350, y 30 a 300 | Los del cliente |
| `teleport` | Requisito | Nivel 17 | Energía 88, sin nivel | El 17 es la columna de nivel de la tabla, no un requisito |
| Las seis marcadas con ¹ | Radio | Alcance más 2 | Igual | Ninguna fuente lo dice. El panel lo puede cambiar |

## Cómo se prueba

- **Cambiar el formato no cambia una cuenta.** Las pruebas de daño, de área y de mejoras de las ramas dan lo mismo con el archivo nuevo, salvo en los valores de la tabla de arriba.
- **Una habilidad con todos los campos** se publica, se lee y se compara.
- **Los números de la lista** salen de las capturas `F3 11` que ya están en [`tests/fixtures`](../../tests/fixtures/gameserver/).
- **Lo aprendido sobrevive** a un número cambiado, a una clase quitada, a un pergamino retirado y a una clave desconocida. Cada fila de [esa tabla](#habilidades-aprendidas) es una prueba.
- **Las clases** del pergamino están entre las de su habilidad, y las seis del Dark Lord no aparecen en su lista aunque lleve el escudo o el arma.

## Qué no se construye todavía

Subir el nivel de una habilidad, combos, árboles de habilidades, las del maestro y las que pertenecen a un monstruo. Cada una llega con el primer contenido que la use.
