# Ítems: respuesta de GPT-6.3 Astra, en «max»

2026-12-16. Contestó la [misma pregunta](items-pregunta.md) que el otro, sin ver su respuesta ni saber qué usa el borrador. Es su recomendación, no lo decidido: eso está en [`items.md`](../items.md). Leyó el código de OpenMU, no lo corrió.

---

Haría **un catálogo de definiciones en TOML, validado y convertido a tipos de Rust al cargar, con identificadores semánticos estables, perfiles de cálculo por familia e instancias compuestas por estado tipado**. PostgreSQL guardaría las pertenencias de los jugadores. Lua permitiría cambiar políticas del juego.

Tomaría bastante de OpenMU, especialmente la separación entre definición, instancia, opciones, atributos y fórmulas. Simplificaría su implementación para el tamaño de este proyecto.

La decisión más importante es separar tres cosas que en MU suelen quedar mezcladas:

- **Qué es el ítem.** Una Kris, unas Wings of Dragon, una Box of Kundun +1.
- **Qué tiene este ejemplar.** Mejora +7, suerte, durabilidad restante, opciones.
- **Cómo lo representa determinado cliente.** Grupo, número, significado de sus bits y datos que muestra.

Esta separación permite evolucionar las tres independientemente.

## 1. Qué comprobé y qué falta comprobar

Leí el clon de OpenMU en el commit `7dd03ea96445b0c61c6d31d4c61dc289f01cc067`. No ejecuté el servidor ni las pruebas.

Encontré algunas precisiones importantes.

| Tema | Comprobación |
|---|---|
| Tamaño de los paquetes | OpenMU declara 3, 4 y 12 bytes en `ItemSerializer075.cs:33`, `ItemSerializer095.cs:50` e `ItemSerializer.cs:53`. El extendido reserva 15, pero escribe entre 5 y 15 según las opciones, en `ItemSerializerExtended.cs:65,444-475`. Todos están en `src/GameServer/RemoteView/`. |
| Versiones | `ItemDefinition.IntroducedIn` es informativo. `IsActive` permite desactivar contenido conservando su definición. `src/DataModel/Configuration/Items/ItemDefinition.cs:138-156`. |
| Reutilización entre versiones | Hay algo de reutilización. La 0.95d usa las pociones de la 0.75 y las joyas de la 0.97d heredan las de la 0.95d. `src/Persistence/Initialization/Version095d/GameConfigurationInitializer.cs:53-58` y `Version097d/Items/Jewels.cs:15-31`. Season 6 tiene su propia inicialización extensa. |
| Opción 380 | Exigir nivel 380 y admitir la opción Guardian son propiedades diferentes. La Flamberge exige 380 y no aparece entre las armas habilitadas para Guardian. `src/Persistence/Initialization/VersionSeasonSix/Items/Weapons.cs:160-166,524-543`. |
| Complejidad | Confirmé los 282 archivos de actualizaciones y los 65 de consumo. Entre estos últimos hay interfaces, clases base y configuraciones. No son 65 comportamientos independientes. |

**No pude comprobar** los 7 bytes de la 1.02i, sus fórmulas exactas, los archivos del servidor viejo ni las mediciones de Lua. Los tomo como datos aportados por ustedes. Tampoco usaría los valores de Season 6 como autoridad sobre el cliente 1.02i.

El resto es mi recomendación de diseño.

---

## 2. Las siete decisiones

| # | Elegiría | Motivo y costo |
|---|---|---|
| **1. Identidad** | Nombre propio estable | `kris` permanece aunque cambien el protocolo, la traducción o los atributos. Facilita leer TOML, Lua, pruebas y registros. Renombrarlo requiere migrar referencias. |
| **2. Definiciones** | TOML | Versionable, declarativo, revisable y sin dependencia de la base para arrancar el catálogo. Hay que desarrollar un buen cargador y validador. |
| **3. Seasons** | Base y paquetes de cambios explícitos | Permite incorporar contenido selectivamente y armar repacks. Hay que detectar conflictos y definir qué reemplaza cada paquete. |
| **4. Efectos** | Modificadores sobre atributos enumerados en Rust, con perfiles de cálculo | Permite reutilizar los mismos efectos en equipos, opciones y sets. Agregar un atributo con significado nuevo exige recompilar. |
| **5. Particularidades** | Composición de partes tipadas y enumeraciones pequeñas | Una mascota puede tener vencimiento y un arma puede tener engarces. Evita multiplicar clases por combinación. Exige validar qué combinaciones son legales. |
| **6. Persistencia** | Columnas comunes, filas por opción y tablas específicas donde haya estado propio | Permite consultar y restringir datos importantes. Cuesta más que guardar un documento JSONB y requiere migraciones cuando se incorporan sistemas. |
| **7. Uso y mejora** | Acciones programadas en Rust, parametrizadas con datos y políticas excepcionales en Lua | Reutiliza comportamientos y mantiene las mutaciones bajo control. Una mecánica genuinamente nueva puede requerir Rust. |

### 1. Identidad

Distinguiría dos identificadores persistentes:

- `ItemKey("kris")` identifica la definición.
- `ItemId(847291)` identifica un ejemplar concreto.

El nombre mostrado al jugador es independiente de ambos.

Grupo y número pertenecen a la representación del cliente. Dentro del servidor, una receta debería pedir `jewel_of_bless`, nunca `(14, 13)`.

Hay una excepción importante al interpretar el protocolo. El nivel puede ser parte de la identidad. En el catálogo de OpenMU, `(14, 11, 0)` representa Box of Luck y `(14, 11, 8)` representa Box of Kundun +1.

Les daría claves distintas. Una Box of Luck no se transforma en Box of Kundun al aplicarle una joya de mejora.

### 2. Definiciones

El TOML sería la fuente de verdad. Al cargarlo, Rust resolvería referencias, validaría restricciones y construiría el catálogo que utiliza el juego.

Evitaría dos cosas:

- Interpretar TOML o buscar atributos por texto durante el combate.
- Mantener una copia editable de las mismas definiciones en PostgreSQL.

El segundo punto elimina el problema de sincronizar archivos, inicializadores y contenido existente en la base.

### 3. Seasons y repacks

Separaría **contenido habilitado** y **compatibilidad del cliente**.

Un ejemplo de configuración futura:

```toml
client = "original_102i"

content = [
    "base_102i",
    "custom_event_boxes",
    "custom_balance"
]
```

Cada paquete puede agregar definiciones o reemplazar explícitamente definiciones existentes. Rechazaría las colisiones accidentales. Al principio reemplazaría registros completos, sin inventar un lenguaje de parches recursivos.

El resultado siempre sería un catálogo único, resuelto antes de jugar.

**Un repack tiene un límite real.** Incorporar la Flamberge al servidor no hace que el cliente 1.02i conozca su dibujo, sus engarces o su descripción. Cada perfil de cliente necesita declarar qué representaciones admite. Rechazaría contenido incompatible antes de activarlo.

Empezaría únicamente con `base_102i`. El cargador de paquetes adicionales puede esperar al primer paquete real.

### 4. Atributos y fórmulas

Usaría tres niveles:

1. **Datos base.** Daño mínimo, máximo, velocidad, defensa, requisitos.
2. **Perfil de cálculo.** Cómo cambian esos valores con la mejora, excelente, ancient y opciones.
3. **Modificadores.** Qué aportan las opciones, los sets y otros efectos al personaje.

Los atributos conocidos serían enumeraciones de Rust. Los nombres en TOML se resolverían al cargar.

Registrar dinámicamente `fire_damage` permite que exista un nombre nuevo, pero todavía hace falta definir cómo interviene en el combate. Para un proyecto mantenido por una persona prefiero que el compilador ayude con eso.

Las fórmulas serían funciones puras de Rust con tablas y coeficientes configurables. Conservaría explícitamente el orden de operaciones, las divisiones enteras y los redondeos del cliente.

Por ejemplo, en OpenMU la Kris tiene `40` como parámetro base de fuerza. Aplicando el perfil predeterminado a una Kris normal +0, sin opciones, se deduce:

```text
20 + (40 × 6 × 3) / 100 = 27
```

Ese `40` no significa que el personaje necesite 40 de fuerza.

Las fuentes son `VersionSeasonSix/Items/Weapons.cs:138`, `Initialization/Items/BuiltInItemStatProfiles.cs:114-115` y `src/GameLogic/ItemExtensions.cs:586-596`.

Para las alas elegiría un perfil `second_wings` en los datos. Así desaparece la necesidad de preguntar si el número del ítem está entre dos constantes.

### 5. Particularidades

Distinguiría qué **admite** la definición de qué **posee** la instancia.

| Definición | Instancia |
|---|---|
| Admite mejoras hasta +13 | Está en +7 |
| Admite opciones excelentes físicas | Tiene dos opciones excelentes concretas |
| Admite Guardian | Tiene Guardian aplicado |
| Es una mascota entrenable | Tiene nivel y experiencia |
| Admite hasta cinco engarces | Tiene tres, uno vacío |
| Puede pertenecer a un set ancient | Pertenece a determinado set |
| Puede vencer | Vence en una fecha concreta |

Para los engarces usaría una secuencia ordenada de posiciones opcionales:

```rust
vec![Some(fire), None, Some(ice)]
```

Eso representa tres posiciones existentes, con la segunda vacía. Una cuarta posición inexistente tiene otro significado.

No construiría un ECS para esto. La composición de estructuras de Rust alcanza.

### 6. Persistencia

Mi esquema inicial sería aproximadamente:

```text
items
    id
    definition_key
    storage_id
    slot
    upgrade_level
    durability
    quantity

item_options
    item_id
    option_key
    rank

item_pets
    item_id
    level
    experience
```

Cuando entren los sistemas correspondientes:

```text
item_sockets
    item_id
    position
    seed_sphere_key    nullable
    sphere_level       nullable

item_ancient_sets
    item_id
    set_key
```

Para vencimiento y vínculo con personaje agregaría `expires_at` y `bound_character_id` opcionales a `items`. Una tabla adicional para una sola fecha me parece innecesaria.

En `item_sockets` guardaría también las posiciones vacías. La clave primaria sería `(item_id, position)`.

No guardaría el daño calculado, los requisitos derivados, los bits del protocolo ni los modificadores resultantes. Guardaría las decisiones que individualizan al ejemplar.

Las operaciones que afectan varios ítems, como una mezcla, se guardarían en una misma transacción mediante el trabajador de persistencia, sin bloquear el hilo del juego.

### 7. Uso y mejora

Definiría un vocabulario pequeño de acciones reutilizables:

- Recuperar vida o maná.
- Aplicar un efecto.
- Mejorar otro ítem.
- Modificar atributos.
- Aprender una habilidad.
- Teletransportar.
- Abrir una tabla de recompensas.

Una poción chica y una grande eligen la misma acción con parámetros diferentes.

Una joya tiene condiciones de aplicación, probabilidad, consecuencia del éxito y consecuencia del fracaso. Separaría expresamente **acción rechazada**, **intento fallido** e **intento exitoso**. Un intento fallido puede consumir la joya.

---

## 3. Qué va en datos, Lua y Rust

| Mecánica | Datos | Rust | Lua |
|---|---|---|---|
| Tamaño y requisitos base | Dimensiones, clases y parámetros | Validación y ocupación | — |
| Fórmula por nivel | Perfil, tablas, coeficientes | Cálculo y redondeo | — |
| Daño en cada golpe | Parámetros de balance | Cálculo completo | — |
| Opciones y probabilidades | Opciones permitidas, pesos, límites | Sorteo y compatibilidad | Modificación excepcional por evento |
| Bonus de set | Piezas, umbrales y efectos | Contar piezas y aplicar efectos | — |
| Pociones | Cantidad, porcentaje, demora | Recuperación, límites y consumo | — |
| Joyas | Destinos, tasas, consecuencias | Validación, sorteo y mutación | Tasas especiales del servidor |
| Frutas | Límites y distribuciones | Modificar atributos y validar | Política personalizada |
| Mezclas | Ingredientes, resultados, costos | Reservar, validar, sortear y transformar | Reglas especiales de una receta |
| Caída de monstruos | Tablas, pesos y condiciones | Selección y creación | Eventos y condiciones especiales |
| Precio | Valores y perfil de precio | Cálculo y redondeo | Descuentos o economía personalizada |
| Quién puede usarlo | Clase, nivel y requisitos | Comprobar condiciones | Restricciones adicionales del dueño |
| Mascotas | Especie, curva de experiencia, límites | Progresión, estado y combate | Multiplicador de experiencia |
| Engarces | Capacidad, elementos y combinaciones | Posiciones, montaje y efectos | Reglas especiales de fabricación |

**Lua decide políticas. Rust conserva la autoridad sobre el estado.**

Por ejemplo, una regla de Lua puede devolver la probabilidad de éxito de una mezcla. Rust valida el resultado, realiza el sorteo, consume los ingredientes y crea el resultado.

Evitaría entregar al script referencias mutables al inventario. También evitaría que un error del script deje una operación a medio hacer.

Con las mediciones que aportaron, 1.000 consultas a Lua dentro de un mismo tick costarían aproximadamente **7 a 9 ms**. No conozco el presupuesto de tiempo del tick, pero ya es suficiente para evitar consultas por golpe y por atributo.

Mantendría el motor y los scripts cargados. Los atributos derivados del equipamiento se recalcularían cuando cambie algo que los afecte.

---

## 4. Modelo concreto

Estas son firmas ilustrativas del modelo de dominio. Omito implementaciones, constructores y tipos auxiliares sencillos. Incluyo engarces y vencimiento para mostrar cómo crecería el modelo.

```rust
struct ItemKey(Box<str>);
struct ItemId(u64);
struct OptionKey(Box<str>);
struct ProfileKey(Box<str>);
struct SetKey(Box<str>);

struct Size {
    width: u8,
    height: u8,
}

struct ClientItemCode {
    group: u8,
    number: u16,
    variant_level: Option<u8>,
}

struct ItemDefinition {
    key: ItemKey,
    size: Size,
    drop_level: u16,
    base_durability: Option<Durability>,
    progression: ProgressionRule,
    equipment: Option<EquipmentDefinition>,
    on_use: Option<ItemAction>,
    on_drop: Option<ItemAction>,
}

enum ProgressionRule {
    None,
    Upgrade {
        max: UpgradeLevel,
        profile: ProfileKey,
    },
    Pet {
        species: PetSpecies,
        max: PetLevel,
        curve: ExperienceCurveKey,
    },
}

struct EquipmentDefinition {
    slot: SlotRule,
    classes: ClassSet,
    requirements: BaseRequirements,
    modifiers: Vec<Modifier>,
    option_groups: Vec<OptionGroupKey>,
    possible_sets: Vec<SetKey>,
    sockets: Option<SocketRules>,
}

struct BaseRequirements {
    level: u16,
    strength: u16,
    agility: u16,
    vitality: u16,
    energy: u16,
    leadership: u16,
}

enum Stat {
    PhysicalDamageMin,
    PhysicalDamageMax,
    AttackSpeed,
    Defense,
    MaxHealth,
    MaxMana,
    DamageDealt,
    DamageReceived,
}

enum Modifier {
    Add(Stat, i32),
    Multiply(Stat, BasisPoints),
}

struct OptionGroup {
    allowed: Vec<OptionKey>,
    maximum: u8,
    generation: Option<RollRules>,
}

struct SetDefinition {
    pieces: Vec<ItemKey>,
    count_distinct: bool,
    bonuses: Vec<SetBonus>,
}

struct SetBonus {
    required_pieces: u8,
    modifiers: Vec<Modifier>,
}
```

La instancia:

```rust
struct Item {
    id: ItemId,
    definition: ItemKey,
    progression: Progression,
    durability: Option<Durability>,
    quantity: Quantity,
    options: Vec<AppliedOption>,
    ancient_set: Option<SetKey>,
    sockets: Vec<Option<SeedSphere>>,
    expires_at: Option<Timestamp>,
    bound_to: Option<CharacterId>,
}

enum Progression {
    None,
    Upgrade(UpgradeLevel),
    Pet(PetProgress),
}

struct PetProgress {
    level: PetLevel,
    experience_in_level: u64,
}

struct AppliedOption {
    key: OptionKey,
    rank: OptionRank,
}

enum ItemAction {
    Recover(Recovery),
    ApplyEffect(EffectKey),
    UpgradeItem(UpgradeRuleKey),
    ChangeStat(StatChangeRuleKey),
    Learn(SkillKey),
    Teleport(GateKey),
    Open(LootTableKey),
}
```

Y las responsabilidades principales:

```rust
struct ItemCatalog {
    definitions: HashMap<ItemKey, ItemDefinition>,
    client_codes: HashMap<ItemKey, ClientItemCode>,
    sets: HashMap<SetKey, SetDefinition>,
}

fn calculate_stats(
    definition: &ItemDefinition,
    item: &Item,
    profiles: &StatProfiles,
) -> ItemStats;

fn calculate_set_bonuses(
    equipped: &[EquippedItem],
    catalog: &ItemCatalog,
) -> Vec<Modifier>;

fn plan_item_use(
    context: &UseContext,
    action: &ItemAction,
    rules: &GameRules,
) -> Result<ItemChanges, UseError>;

trait ItemCodec {
    fn encode(
        &self,
        item: &Item,
        catalog: &ItemCatalog,
        output: &mut [u8],
    ) -> Result<usize, EncodeError>;
}
```

`UpgradeLevel`, `PetLevel` y `OptionRank` serían tipos distintos aunque internamente los tres usen `u8`.

La enumeración de progresión aprovecha que, en los casos conocidos, una mascota entrenable y un equipo mejorable tienen progresiones excluyentes. Si aparece una mascota que además admite mejoras independientes, separaría esas dos partes.

Los modificadores, acciones y claves expresan el significado del juego. Las particularidades de empaquetado permanecen en el codec.

### Archivo de definiciones

Este sería mi formato de autoría. El cargador transforma estas tablas en las estructuras anteriores.

**Los siguientes valores son ejemplos basados en el catálogo de Season 6 de OpenMU.** Las claves y el formato son propuesta mía. Las referencias a perfiles, opciones y tablas de recompensas corresponden a otros archivos del catálogo. No representan una configuración verificada para 1.02i.

```toml
# items.toml

[items.kris]
client = { group = 0, number = 0 }
size = [1, 2]
drop_level = 6
durability = 20

upgrade = { profile = "weapon", max = 15 }
equip = { slot = "one_hand", classes = "all" }
requirements = { strength = 40, agility = 40 }

add = { physical_damage_min = 6, physical_damage_max = 11, attack_speed = 50 }

option_groups = [
    "luck",
    "additional_physical_damage",
    "excellent_physical",
    "harmony_physical",
]


[items.wings_of_dragon]
client = { group = 12, number = 5 }
size = [3, 3]
drop_level = 150
durability = 200

upgrade = { profile = "second_wings", max = 15 }
equip = { slot = "wings", classes = "blade_knight_and_up" }
requirements = { level = 215 }

add = { defense = 45 }
multiply_bp = { damage_dealt = 13200, damage_received = 7500 }

option_groups = [
    "luck",
    "dragon_wing_additional",
    "second_wing_special",
]


[[box_family]]
client = { group = 14, number = 11 }
size = [1, 1]

variants = [
    { level = 0, key = "box_of_luck", loot = "luck" },
    { level = 7, key = "box_of_heaven", loot = "heaven" },
    { level = 8, key = "box_of_kundun_1", loot = "kundun_1" },
    { level = 9, key = "box_of_kundun_2", loot = "kundun_2" },
]


[items.dark_raven]
client = { group = 13, number = 5 }
size = [1, 1]
durability = 255

equip = { slot = "right_hand", classes = "dark_lord_and_up" }
pet = { species = "dark_raven", max = 50, curve = "dark_lord_pet" }


[items.flamberge]
client = { group = 0, number = 26 }
size = [1, 4]
drop_level = 137
durability = 90

upgrade = { profile = "weapon", max = 15 }
equip = { slot = "one_hand", classes = "blade_knight_and_up" }
requirements = { level = 380, strength = 193, agility = 53 }

add = { physical_damage_min = 115, physical_damage_max = 126, attack_speed = 40 }

option_groups = [
    "luck",
    "additional_physical_damage",
    "excellent_physical",
    "harmony_physical",
]

[items.flamberge.sockets]
maximum = 5
elements = ["fire", "lightning", "ice"]
bonus_group = "physical_weapon"
drop_count_table = "one_handed"
```

El cargador expande `box_family` en definiciones independientes, cada una con su nivel de representación fijo y su acción `on_drop = Open(...)`. Para abreviar incluí cuatro variantes.

Los multiplicadores están expresados en puntos básicos, donde `10000` equivale a ×1. La forma de aplicar cada operación y su redondeo debe coincidir con la especificación del cliente.

Un fragmento complementario de configuración:

```toml
[profiles.weapon]
calculation = "weapon"
damage_bonus = [
    0, 3, 6, 9, 12, 15, 18, 21,
    24, 27, 31, 36, 42, 49, 57, 66
]

[profiles.second_wings]
calculation = "second_wings"
defense_bonus = [
    0, 3, 6, 9, 12, 15, 18, 21,
    24, 27, 31, 36, 42, 49, 57, 66
]
damage_dealt_step_bp = 100
damage_received_step_bp = -200

[option_groups.second_wing_special]
maximum = 1
chance_bp = 1000
allowed = ["wing_health", "wing_mana", "wing_ignore_defense"]

[socket_count_tables.one_handed]
weights = [840, 155, 5, 0, 0]
```

La última tabla ilustra otra separación útil. Una definición admite cinco engarces, pero la generación ordinaria de ese ejemplar puede limitarse a uno, dos o tres.

**Fuentes de los ejemplos**, relativas a `src/Persistence/Initialization/`:

| Ejemplo | Archivo y líneas |
|---|---|
| Kris y Flamberge | `VersionSeasonSix/Items/Weapons.cs:34,138,164,299-319,367-405` |
| Alas | `VersionSeasonSix/Items/Wings.cs:80-84,214-228,342-355` y `WingsInitializerBase.cs:19,109-119,141-151` |
| Cajas | `VersionSeasonSix/Items/BoxOfLuck.cs:47-80,350-367,409-415` |
| Dark Raven | `VersionSeasonSix/Items/Pets.cs:31,123-127,326-339` |
| Engarces | `VersionSeasonSix/Items/SocketSystem.cs:210-222,290-313` y `SocketCountTables.cs:17-35` |

El propio comentario de `SocketCountTables.cs:17-20` advierte que los pesos provienen de datos de emuladores. No los consideraría valores oficiales.

---

## 5. Qué pasa al recargar

Mi política inicial sería **permitir cambios compatibles en caliente y exigir migración explícita para cambios estructurales**.

La recarga se prepara fuera del hilo del juego. Se lee, valida y construye el catálogo candidato, se compara con el vigente y se preparan las reglas. En un límite entre ticks se publica la nueva versión completa.

Si falla algo, sigue funcionando la anterior.

| Cambio | Comportamiento |
|---|---|
| Cambió el precio o la probabilidad de caída | Se aplica a las operaciones futuras. |
| Cambió un modificador de balance | Se recalculan los atributos afectados. Se exige compatibilidad con lo que muestra el cliente. |
| Cambió de tamaño un ítem existente | Rechazo la recarga. Una migración debe comprobar inventarios, baúles y demás almacenamientos, y resolver posibles superposiciones. |
| Una opción deja de generarse | Se conserva en los ejemplares existentes. |
| Una opción deja de ser legal o desaparece su definición | Rechazo la recarga hasta mantener soporte para los ejemplares anteriores o migrarlos. |
| Un ítem deja de existir | Se retira de generación, comercios y recetas. Su definición se conserva mientras haya ejemplares. |
| Cambia el significado del nivel o código de cliente | Requiere una migración y verificación del perfil de cliente. |

Nunca eliminaría una opción silenciosamente ni volvería a sortear sus atributos durante una recarga.

Para la primera versión, rechazaría directamente los cambios estructurales de claves ya publicadas. Es conservador, pero evita tener que consultar toda la base para cada recarga y protege también a los jugadores desconectados.

Mantendría disponible la última revisión aceptada del catálogo para poder comprobar compatibilidad al reiniciar.

---

## 6. Qué copiaría de OpenMU

### Copiaría

Rutas relativas a `src/`.

| Idea | Evidencia |
|---|---|
| Separar definición e instancia | `DataModel/Configuration/Items/ItemDefinition.cs:228-269` y `DataModel/Entities/Item.cs:22-91` |
| Separar opción posible y opción obtenida | `DataModel/Configuration/Items/ItemOptionDefinition.cs:24-43` y `DataModel/Entities/ItemOptionLink.cs:21-31` |
| Atributos con operaciones de agregación explícitas | `DataModel/Configuration/Items/ItemBasePowerUpDefinition.cs:23-49` y `AttributeSystem/AggregateType.cs:10-30` |
| Perfiles de fórmulas reutilizables | `DataModel/Configuration/Items/ItemStatProfile.cs:9-57`, `ItemStatTerms.cs:10-32` e `ItemRequirementFormula.cs:10-18` |
| Calcular los sets sobre el conjunto equipado | `GameLogic/ItemPowerUpFactory.cs:111-166` |
| Separar los serializadores | `GameServer/RemoteView/IItemSerializer.cs:15-37` |
| Diferenciar engarce vacío e inexistente | `GameServer/RemoteView/ItemSerializerHelper.cs:18-30,132-145` |
| Separar validez, éxito y consumo de una joya | `GameLogic/PlayerActions/ItemConsumeActions/UpgradeItemLevelJewelConsumeHandlerPlugIn.cs:47-97` |

**Lo que más copiaría son sus pruebas diferenciales.**

En `tests/MUnique.OpenMU.Persistence.Initialization.Tests/ItemFormulas/ItemFormulasEqualTodayTest.cs:18-39,48-89` conservan implementaciones anteriores y comparan resultados para distintas versiones, niveles, opciones, durabilidades y requisitos.

Es una técnica especialmente apropiada para reproducir un cliente existente.

### No copiaría

| Decisión de OpenMU | Qué haría en su lugar |
|---|---|
| Definición extensa con numerosas responsabilidades. `ItemDefinition.cs:39-269`. | Subestructuras de equipamiento, progresión, restricciones y acciones. |
| Estado específico de mascota y sockets en la entidad general. `DataModel/Entities/Item.cs:59-91`. | Partes tipadas y persistencia específica para el estado complejo. |
| Detectar la familia de alas mediante grupo y rangos numéricos. `Persistence/Initialization/Items/ItemStatProfiles.cs:308-319`. | Perfil explícito en la definición. |
| Deducir el bonus de engarces buscando `Staff` o `Stick` en el nombre. `Persistence/Initialization/VersionSeasonSix/Items/SocketSystem.cs:305-313`. | `bonus_group` explícito. |
| Resolver consumos por número y grupo. `GameLogic/PlayerActions/ItemConsumeActions/ItemConsumeAction.cs:34-44`. | Acción declarada por la definición y claves semánticas. |
| Una clase para distinguir el multiplicador de una poción chica. `GameLogic/PlayerActions/ItemConsumeActions/SmallHealthPotionConsumeHandlerPlugIn.cs:18-24`. | Una acción parametrizada de recuperación. |
| Inicializadores persistentes y actualizaciones para modificar datos de balance. `Persistence/Initialization/Updates/AddSocketCountTablesUpdatePlugIn.cs:12-49`. | Archivos versionados y validación al cargar. |

Tampoco reproduciría inicialmente todo el sistema de atributos reactivos de OpenMU. Para un servidor de un solo hilo empezaría con cálculos puros y recálculo del personaje ante cambios de equipamiento.

De AzerothCore tomaría la idea de reutilizar efectos y reservar código especial para excepciones. Evitaría las columnas numeradas y las listas de números empaquetadas en texto.

---

## 7. Qué no construiría todavía

| Pospondría | Señal para incorporarlo |
|---|---|
| Registro dinámico de atributos | El dueño necesita crear atributos nuevos con operaciones que ya existen y sin cambiar Rust. |
| Lenguaje general de fórmulas | Aparecen varias familias reales que los perfiles y tablas no pueden expresar razonablemente. |
| Sistema de capas avanzado | Dos catálogos reales muestran duplicación considerable y cambios independientes frecuentes. |
| ECS o componentes dinámicos | Las combinaciones reales de estado vuelven inmanejables las estructuras tipadas. |
| Cachés incrementales de atributos | Las mediciones muestran que recalcular el equipamiento consume una parte relevante del tick. |
| Editor de definiciones en PostgreSQL | Hay varios administradores que necesitan edición concurrente, permisos y publicación centralizada. |
| Migraciones estructurales en caliente | Existe una necesidad operativa concreta de realizarlas sin mantenimiento. |
| Engarces, Harmony y demás sistemas posteriores | Se empieza a implementar el primer contenido que los necesita. |
| Segundo codec | Se dispone del segundo cliente y de paquetes de referencia para probarlo. |

## 8. Qué pruebas me harían cambiar de opinión

Antes de implementar el catálogo completo, escribiría una especificación y pruebas para una muestra pequeña.

| Prueba | Qué demostraría |
|---|---|
| Comparar los resultados de `CItem::Convert` con los del nuevo servidor | Si los perfiles propuestos alcanzan para reproducir las fórmulas. |
| Comparar daño, defensa y requisitos visibles en el cliente real | Si la referencia del servidor viejo coincide efectivamente con el cliente. |
| Comparar dos catálogos completos de seasons diferentes | Si convienen capas o catálogos independientes. Si casi todo cambia, elegiría catálogos completos. |
| Serializar ejemplares conocidos y comparar los bytes | Si el modelo conserva toda la información necesaria para cada cliente. |
| Guardar y recuperar mascotas, sets y engarces con vacíos | Si el modelo persistente conserva exactamente el estado. |
| Simular recargas con inventarios llenos y jugadores desconectados | Si la política de compatibilidad evita pérdidas y superposiciones. |
| Medir ticks con población y actividad representativas | Si conviene mover más políticas a Lua o reducir sus intervenciones. |

Los datos que más me faltan son el catálogo real de la 1.02i, las fórmulas completas de `Convert`, una muestra de paquetes conocidos y el presupuesto de tiempo por tick. También sería útil saber si se contempla modificar el cliente o si siempre deberá mantenerse intacto.

**Por dónde empezaría:** Kris, Wings of Dragon, Box of Luck y Dark Raven. Esos cuatro casos ya obligan a resolver identidad, variantes, requisitos, perfiles, opciones, acciones y progresión. Usaría la Flamberge como caso de diseño para comprobar que la arquitectura pueda crecer, dejando su implementación para cuando haya un cliente compatible.

Ese sería mi criterio para este proyecto. **Diseñar hoy las separaciones que evitan reescrituras caras e implementar solamente las mecánicas que necesita la primera versión.**
