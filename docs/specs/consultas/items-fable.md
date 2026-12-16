# Ítems: respuesta de Fable 5.2

2026-12-16. Contestó la [misma pregunta](items-pregunta.md) que el otro, sin ver su respuesta ni saber qué usa el borrador. Es su recomendación, no lo decidido: eso está en [`items.md`](../items.md). Leyó el código de OpenMU, no lo corrió.

---

**Cómo leer esto.** «Comprobado» es lo que leí en el clon de OpenMU (commit `7dd03ea`), con ruta relativa a `src/` y línea. «Deduzco» es razonamiento mío. No ejecuté nada. No consulté documentación de `mlua`, `serde`, `toml` ni PostgreSQL: las firmas y el SQL son orientativos.

**Correcciones a la consulta**
- OpenMU no tiene serializador de 7 bytes. Comprobado: solo hay 3, 4, 12 y 15 (`GameServer/RemoteView/ItemSerializer075.cs:33`, `ItemSerializer095.cs:50`, `ItemSerializer.cs:53`, `ItemSerializerExtended.cs:65`). El formato de la 1.02i hay que escribirlo desde el servidor viejo.
- «La season 6 se define entera» es cierto para armas (`Persistence/Initialization/VersionSeasonSix/Items/Weapons.cs:19` hereda de `InitializerBase`). Pero la 0.95d sí hereda de la 0.75 en joyas, orbes y pergaminos (`Version095d/Items/Jewels.cs:15`), y la 0.97d de la 0.95d (`Version097d/Items/Jewels.cs:15`). OpenMU mezcla las dos formas.
- `IntroducedIn` es solo informativo, según su propio comentario (`DataModel/Configuration/Items/ItemDefinition.cs:149-156`). Lo que apaga un ítem es `IsActive` (`:139-147`).

---

## 1. Recomendación para cada decisión

### 1.1 Identidad: nombre propio estable
Recomiendo `kris`, `wings_of_spirits`, con grupo y número como dato del protocolo.

- **Motivo.** El problema del servidor viejo es que 14 archivos nombran ítems por número. OpenMU lo repite: encontré 41 comparaciones contra `Definition.Number` o `Definition.Group` en 22 archivos de `GameLogic` (búsqueda por patrón, cifra aproximada), por ejemplo `const byte darkHorseNumber = 4` en `GameLogic/ItemPowerUpFactory.cs:490-499`. Con nombre, los datos, Lua y la base se leen solos. En un repack, un ítem propio puede ocupar un número que otra season usa sin romper lo guardado.
- **Nivel que cambia qué es.** La clave de protocolo es `(grupo, número, nivel opcional)`. «Box of Kundun +1» es una definición propia con `level = 8` fijo, no una caja de nivel 8. Si entre niveles solo cambia un número (el grado de una entrada), queda una sola definición y el nivel es parámetro.
- **Costo.** Hay que inventar y mantener unos 500 nombres. Renombrar uno exige migrar la base. El cargador tiene que validar que la clave de protocolo sea única.
- **Descarto.** Un UUID no aporta nada sobre el nombre y es ilegible. Grupo y número como identidad atan todo al cliente.

### 1.2 Dónde viven: archivos TOML en el repositorio
Se cargan y validan a estructuras Rust inmutables.

- **Motivo.** Se versionan con git, se revisan en un diff y se recargan en caliente. Con los datos en la base, OpenMU necesita programas de actualización: comprobado, 282 archivos en `Initialization/Updates`, 65 de ellos con item, wing, jewel, socket u option en el nombre.
- **Por qué no Lua.** Una tabla de Lua es código: puede fallar a medias y no tiene esquema. El proyecto ya eligió TOML para configuración.
- **Por qué no Rust.** El dueño tendría que recompilar para cambiar un número. Y termina en llamadas con 20 argumentos posicionales, como `CreateWeapon(0, 0, 0, 0, 1, 2, true, …, 6, 6, 11, 50, 20, 0, 0, 40, 40, 0, 0, …)` (`VersionSeasonSix/Items/Weapons.cs:138`, firma en `:299-319`).
- **Costo.** TOML es incómodo con anidamiento profundo, así que el esquema debe ser chato. Serán unos miles de renglones repartidos por familia. Hace falta un conversor de una sola vez desde el archivo de texto viejo, fuera del servidor.

### 1.3 Seasons: capas, pero al principio solo aditivas
La configuración lista paquetes en orden: `packs = ["s1"]`, más adelante `["s1", "s2", "mi_repack"]`.

- **Qué se construye hoy.** Cargar una lista de directorios, con error si un nombre o una clave de protocolo se repite. El mecanismo de «parche» que cambia campos de un ítem ya definido no se construye todavía.
- **Motivo.** Un repack es una composición, y un paquete es la unidad que se compone. El directorio ya dice de qué season vino cada cosa.
- **Por qué no desde/hasta.** Sirve para decir si existe, no para decir que cambió un valor. En OpenMU es informativo.
- **Por qué no catálogo completo por season.** Duplica los 500 ítems base y cada arreglo. OpenMU lo paga: los `Items` de season 6 suman 9388 líneas aparte.
- **Deduzco un segundo eje.** El contenido y el protocolo son cosas distintas. El formato de 7 bytes no puede transportar engarces. El cargador debe rechazar un catálogo con partes que el cliente configurado no puede mostrar.
- **Costo.** El orden de los paquetes pasa a importar cuando existan parches. Para saber cómo quedó un ítem habrá que mirar más de un archivo.

### 1.4 Efectos: híbrido
Campos con tipo para lo propio del ítem, y lista de modificadores sobre atributos para lo que afecta al personaje. Los atributos son una enumeración de Rust.

- **Estadísticas propias** (daño, defensa, velocidad, requisitos): campos fijos dentro de su parte (`[item.weapon] damage = [6, 11]`). Las calcula una función pura de Rust con los parámetros de un perfil.
- **Opciones, bonus de set, alas, engarces:** `{ attribute, op, value }`.
- **Motivo del híbrido.** OpenMU pone todo como atributo y aun así necesitó casos especiales:
  - `ItemStatTerms` aclara que la parte excelente del daño mínimo también va al máximo (`DataModel/Configuration/Items/ItemStatTerms.cs:27-31`).
  - La fábrica compara atributos concretos para el arma de mano derecha (`GameLogic/ItemPowerUpFactory.cs:67-91`), el bastón (`:281-287`) y el pendiente (`:315-328`).
  - Usa atributos como banderas, por ejemplo `Stats.IsHorseEquipped` (`VersionSeasonSix/Items/Pets.cs:113`).
- **Motivo de la enumeración.** Un atributo que el combate en Rust no lee no hace nada. La enumeración da errores de tipeo al cargar y guardado en arreglo.
- **Costo.** Un atributo nuevo exige recompilar. Hay dos caminos de cálculo en vez de uno.
- **Por qué no una función por ítem.** Es `CItem::Convert` otra vez.

### 1.5 Lo distinto: partes opcionales con tipo
`ItemKind` tiene campos comunes y `weapon: Option<Weapon>`, `wings: Option<Wings>`, `pet: Option<Pet>`, y así. En TOML son subtablas. No es un ECS ni un registro dinámico.

- **Motivo.** Un ítem es varias cosas a la vez: el Dark Raven se equipa en una mano y es mascota; un arma posterior tiene engarces y puede vencer. Una enumeración con una variante por clase obliga a elegir una sola.
- **Por qué no campos opcionales sueltos.** Es lo que hace OpenMU: `PetExperienceFormula` y `MaximumSockets` en toda definición (`ItemDefinition.cs:201`, `:212`), y `SocketCount`, `PetExperience` y `ExpiresAt` en toda instancia (`DataModel/Entities/Item.cs:59`, `:82`, `:91`).
- **Regla.** Una parte se agrega cuando existe el sistema que la usa.
- **Costo.** El cargador valida combinaciones inválidas a mano. El struct crece con cada sistema.

### 1.6 Guardado: columnas comunes y un JSONB con tipo
- **Columnas:** lo que todo ítem tiene o por lo que se filtra: serial, `kind` (el nombre), contenedor, casilla, nivel, durabilidad.
- **`state` JSONB:** opciones, mascota, engarces, vencimiento. Se nombran por nombre estable y se decodifican a un struct de Rust con versión; no es un tipo «cualquiera» en el código.
- **Motivo.**
  - Una fila por ítem: se carga con una consulta y se mueve o comercia de forma atómica.
  - Un sistema nuevo es una clave nueva, sin migración.
  - Los engarces son literalmente una lista ordenada con vacíos (`[{…}, null, null]`). OpenMU necesita `SocketCount` más un `Index` por fila (`DataModel/Entities/ItemOptionLink.cs:26-31`).
- **Costo.** La base no garantiza integridad. Los reportes por opción necesitan operadores JSON. La forma hay que versionarla. Las filas pesan más que un campo de bits.
- **Descarto.** Filas por opción multiplican filas y joins en cada ingreso. Una tabla por sistema suma migraciones y consultas a un solo mantenedor.

### 1.7 Usar y mejorar: datos que eligen un efecto de Rust
`on_use = { effect = "restore_health", percent = 10 }` se decodifica a una variante de `enum UseEffect`.

- **Motivo.** El ítem apunta al efecto; el código nunca nombra al ítem. OpenMU despacha por `(número, grupo)` (`GameLogic/PlayerActions/ItemConsumeActions/ItemConsumeAction.cs:34-35`). De sus 65 archivos, varios son subclases que solo cambian un número, como `SmallHealthPotionConsumeHandlerPlugIn` con `Multiplier => 1` (`SmallHealthPotionConsumeHandlerPlugIn.cs:18-24`). Deduzco que unos diez efectos con parámetros cubren la season 1.
- **Costo.** Un efecto nuevo exige Rust. Los efectos tienden a llenarse de parámetros; cuando uno tiene demasiados, se parte.
- **Lua.** Solo como gancho en puntos de decisión, y recién cuando el dueño pida la primera regla que no sea un número. Los números ya se recargan en caliente desde TOML.

---

## 2. Qué va en Lua, en datos y en Rust

| Tema | Datos (TOML) | Rust | Lua |
|---|---|---|---|
| Tamaño y requisitos base | Todo | Validar | No |
| Fórmula por nivel | Parámetros y tablas del perfil | La forma, en enteros, igual al cliente | No: si difiere, el jugador ve otro número |
| Daño en cada golpe | No | Todo | No |
| Opciones y probabilidad | Definición, modificadores, probabilidad, máximo | El sorteo | No |
| Bonus de set | Piezas, umbrales, modificadores | Contar y aplicar | No |
| Uso de poción | Efecto y números | El efecto | No |
| Joyas | Efecto, rango de niveles, éxito, qué pasa al fallar | El efecto | Gancho, si piden una regla propia |
| Frutas | Tabla de límites | El efecto | No |
| Mezclas | Recetas y tasa base | Ejecutar; fórmulas de tasa con nombre | Primer candidato real: mezclas propias |
| Caída de monstruos | Tablas | El sorteo | Gancho para eventos, más adelante |
| Precio | Precio fijo, si lo hay | La fórmula, igual al cliente | No |
| Quién lo puede usar | Clases y requisitos | La comprobación | Gancho de veto, más adelante |
| Mascotas | Curva de experiencia, bonus por nivel | Lógica y estado | No |
| Engarces | Elementos, tabla de cantidad, semillas | Lógica | No |

**Sobre el golpe (deduzco).** Con 7 a 9 µs por llamada, 5000 golpes por segundo con una sola llamada ya gastan cerca del 4 % del único hilo. Con varias llamadas por golpe se vuelve el costo principal.

---

## 3. El modelo

### Tipos principales (solo firmas)

```rust
pub struct Slug(Box<str>);                 // "kris": lo que se guarda y lo que nombran datos y Lua
pub struct KindId(u16);                    // índice en el catálogo cargado; nunca se guarda
pub struct WireCode { pub group: u8, pub number: u16, pub level: Option<u8> }

pub struct ItemKind {
    pub slug: Slug,
    pub name: String,
    pub wire: WireCode,
    pub size: Size,
    pub max_level: u8,
    pub durability: u8,
    pub drop_level: u8,
    pub classes: ClassSet,
    pub requires: Requirements,
    pub profile: ProfileId,
    pub option_pools: Vec<OptionPoolId>,
    pub trade: TradeRules,
    pub retired: bool,
    pub equip: Option<Equip>,
    pub weapon: Option<Weapon>,
    pub armor: Option<Armor>,
    pub wings: Option<Wings>,
    pub pet: Option<Pet>,
    pub on_use: Option<UseEffect>,
    pub on_drop: Option<UseEffect>,
}

pub enum Attribute { /* solo los que la season 1 lee */ }
pub enum Op { Add, Multiply, AddFinal, Max }
pub struct Modifier { pub attribute: Attribute, pub op: Op, pub value: i32 }

pub enum UseEffect {
    RestoreHealth { percent: u8 },
    UpgradeLevel { from: u8, to: u8, success_percent: u8, on_fail: FailRule },
    LearnSkill { skill: SkillId },
    OpenBox { table: DropTableId },
    // una variante por efecto, cuando haga falta
}

pub struct ItemInstance {
    pub serial: i64,
    pub kind: KindId,
    pub level: u8,
    pub durability: u8,
    pub options: Vec<OptionState>,
    pub pet: Option<PetState>,
}

impl Catalog {
    pub fn load(packs: &[PathBuf]) -> Result<Catalog, Vec<LoadError>>;
    pub fn kind(&self, id: KindId) -> &ItemKind;
    pub fn by_slug(&self, slug: &str) -> Option<KindId>;
    pub fn diff(&self, next: &Catalog) -> CatalogDiff;
}

pub fn item_stats(kind: &ItemKind, item: &ItemInstance, profile: &StatProfile) -> ItemStats;
pub fn item_modifiers(catalog: &Catalog, item: &ItemInstance, out: &mut Vec<Modifier>);
pub fn apply_use(effect: &UseEffect, ctx: &mut UseContext) -> Result<UseOutcome, UseError>;

pub trait ItemCodec {
    fn encoded_len(&self) -> usize;
    fn encode(&self, catalog: &Catalog, item: &ItemInstance, out: &mut [u8]);
}
```

La instancia no guarda nada derivado (daño, defensa): se recalcula. Eso es lo que hace posible recargar.

### Archivos de definición

Los valores salen de los datos de season 6 de OpenMU. Hay que contrastarlos con el archivo de la 1.02i.

**Kris** (`packs/s1/weapons.toml`; valores de `VersionSeasonSix/Items/Weapons.cs:138`)
```toml
[[item]]
id = "kris"
name = "Kris"
wire = { group = 0, number = 0 }
size = [1, 2]
drop_level = 6
durability = 20
classes = "all"
requires = { strength = 40, agility = 40 }
profile = "weapon"
option_pools = ["luck", "additional_damage", "excellent_weapon"]

[item.equip]
slot = "one_hand"

[item.weapon]
damage = [6, 11]
attack_speed = 50
```

**Alas 2** (`packs/s1/wings.toml`; valores de `VersionSeasonSix/Items/Wings.cs:81`)
```toml
[[item]]
id = "wings_of_spirits"
name = "Wings of Spirits"
wire = { group = 12, number = 3 }
size = [5, 3]
drop_level = 150
durability = 200
classes = ["muse_elf"]
requires = { level = 215 }
profile = "wings_2"
option_pools = ["luck", "wings_of_spirits_option", "wings_2_extra"]

[item.equip]
slot = "wings"

[item.armor]
defense = 30

[item.wings]
damage_increase_percent = 32
damage_absorb_percent = 25
```
La excepción `type >= 0x183 && type <= 0x186` desaparece: es el perfil `wings_2` en `profiles.toml`. Deduzco que 0x183 = 12·32 + 3, o sea grupo 12, números 3 a 6; coincide con los números de OpenMU (`Wings.cs:81-84`). Los valores del perfil no los tengo: salen de `CItem::Convert`. OpenMU tiene pendiente esa fórmula de requisito (`Wings.cs:299`, «TODO: each level increases the requirement by 5 Levels»).

**Caja según nivel** (`packs/s1/boxes.toml`; `VersionSeasonSix/Items/BoxOfLuck.cs:48-63`, `:75`)
```toml
[[item]]
id = "box_of_luck"
name = "Box of Luck"
wire = { group = 14, number = 11, level = 0 }
size = [1, 1]
on_drop = { effect = "open_box", table = "box_of_luck" }

[[item]]
id = "box_of_kundun_1"
name = "Box of Kundun +1"
wire = { group = 14, number = 11, level = 8 }
size = [1, 1]
on_drop = { effect = "open_box", table = "box_of_kundun_1" }
```

**Dark Raven** (`packs/s1/pets.toml`; `VersionSeasonSix/Items/Pets.cs:31`, `:123-127`)
```toml
[[item]]
id = "dark_raven"
name = "Dark Raven"
wire = { group = 13, number = 5 }
size = [1, 1]
classes = ["dark_lord"]

[item.equip]
slot = "left_hand"

[item.pet]
max_level = 50
experience_curve = "pet_default"   # nivel³ · 100 · (nivel + 10)
level_attribute = "raven_level"
```
Estado guardado: `{"v":1,"pet":{"level":12,"exp":345600}}`. El nivel de la mascota no reutiliza el nivel del ítem. OpenMU sí lo reutiliza y por eso lo pone en cero al serializar (`GameServer/RemoteView/ItemSerializer.cs:61`).

**Arma con engarces** (`packs/s4/weapons.toml`; Flameberge es 0/26 en `VersionSeasonSix/Items/SocketSystem.cs:214`. No leí sus estadísticas.)
```toml
[[item]]
id = "flameberge"
name = "Flameberge"
wire = { group = 0, number = 26 }
size = [2, 4]                       # sin verificar
profile = "weapon"
option_pools = ["luck", "additional_damage", "excellent_weapon"]

[item.equip]
slot = "two_hands"                  # sin verificar

[item.weapon]
damage = [0, 0]                     # completar
attack_speed = 0                    # completar

[item.sockets]
max = 5
count_table = "two_handed"
elements = ["fire", "lightning"]    # confirmé estos dos (:301-302); puede haber más
```
Estado guardado: `{"v":1,"sockets":[{"seed":"fire_attack","level":2},null,null]}`. El máximo de 5 lo tomo del comentario del formato de 12 bytes (`ItemSerializer.cs:22`). Este paquete no carga con el cliente 1.02i: el formato de 7 bytes no tiene dónde llevar los engarces.

### Tabla (orientativa)
```sql
create table item (
  serial     bigint generated always as identity primary key,
  kind       text     not null,
  container  smallint not null,
  owner_id   bigint   not null,
  slot       smallint not null,
  level      smallint not null default 0,
  durability smallint not null,
  state      jsonb    not null default '{}'
);
```

---

## 4. Qué pasa al recargar

**Regla general.** Se arma un catálogo nuevo completo y se valida. Si falla, sigue el viejo. Si pasa, `diff` clasifica los cambios en seguros (números, probabilidades, nombres) y rompedores (tamaño, clave de protocolo, definición quitada). Los rompedores piden confirmación explícita en la consola. Tras el cambio se recalculan las estadísticas de los personajes conectados. Nunca se borra un dato de jugador de forma automática.

- **Cambió de tamaño.** Es rompedor. Al cargar cada personaje se valida la grilla. El ítem que ahora se superpone va al primer hueco libre. Si no hay hueco, pasa a un contenedor de «sin ubicar» y se registra. Los conectados se revalidan en el momento.
- **Perdió una opción.** Hay dos casos:
  - El ítem ya no la ofrece pero la opción sigue definida: la instancia la conserva y sigue valiendo. La lista del ítem gobierna qué se genera, no qué es válido.
  - La opción dejó de existir: queda guardada tal cual, sin efecto, no se envía al cliente, y se cuenta en el informe de recarga. Si vuelve, vuelve a funcionar.
- **Dejó de existir.** El camino correcto es `retired = true`: la definición queda con su tamaño y su clave, pero no cae, no se crea y no se vende. Es la idea de `IsActive` de OpenMU (`ItemDefinition.cs:139-147`). Si igual se borra, la fila queda intacta, el ítem no entra a la grilla y pasa a «sin ubicar».

**Costo.** El contenedor «sin ubicar» y el `diff` son código que hay que escribir antes de la primera recarga en producción. El informe de recarga solo ve a los conectados; el resto se descubre cuando ingresan.

---

## 5. Qué copiaría de OpenMU y qué no

**Copiaría**
- Definición separada de instancia, y la instancia solo con estado (`DataModel/Entities/Item.cs:28-49`).
- El modificador como atributo, valor y forma de sumar, con cuatro formas (`DataModel/Configuration/Items/ItemBasePowerUpDefinition.cs:23-49`; `AttributeSystem/AggregateType.cs:10-31`).
- Perfiles de fórmulas con nombre: uno «default» y los demás escriben solo la diferencia, con parámetros enteros (`ItemStatProfile.cs:9-17`; `ItemRequirementFormula.cs:11-14`).
- El modelo de opciones: probabilidad y máximo por ítem (`ItemOptionDefinition.cs:24-37`), y si el valor crece con el nivel del ítem o con el de la opción (`IncreasableItemOption.cs:13-30`).
- Reglas de comercio como banderas con nombre (`ItemDefinition.cs:92-112`).
- `IsActive` como retiro sin borrar (`ItemDefinition.cs:139-147`).
- Un serializador por cliente detrás de una interfaz con su largo (`GameServer/RemoteView/IItemSerializer.cs:15-20`).
- La dirección de `ConsumeEffect`: con el efecto en datos no hace falta un manejador (`ItemDefinition.cs:204-207`). Lo llevaría a todos los usos.
- Tablas de contenido atadas al nivel de la caja (`DataModel/Configuration/ItemDropItemGroup.cs:50`).

**No copiaría**
- Definiciones en la base, con sus 282 actualizaciones.
- El despacho de uso por número y una clase por poción (`ItemConsumeAction.cs:34-35`; `SmallHealthPotionConsumeHandlerPlugIn.cs:18-24`).
- El nombre por nivel partido con `;` (`ItemDefinition.cs:282-295`).
- Columnas de sistemas opcionales en todo ítem (`Item.cs:59`, `:82`, `:91`; `ItemDefinition.cs:201`, `:212`).
- La fórmula de experiencia como texto (`ItemDefinition.cs:201`; `Pets.cs:31`).
- `Skill` con dos usos, que ellos mismos marcan como pendiente (`ItemDefinition.cs:225-228`).
- Todo como atributo, incluidas banderas, con casos especiales en la fábrica (`ItemPowerUpFactory.cs:67-91`, `:281-287`, `:315-328`, `:490-499`).
- Los 314 atributos de `GameLogic/Attributes/Stats.cs` de entrada: solo los que la season 1 lee.
- Constructores con 20 argumentos posicionales (`Weapons.cs:299-319`).

---

## 6. Qué no construiría todavía

| No construir | Señal para construirlo |
|---|---|
| Parches entre paquetes | El primer ítem que una season posterior cambia de verdad |
| Engarces, armonía, vencimiento, atado al personaje, opción 380 | Que se agregue un cliente que los muestre |
| Atributos registrados por nombre | Que una regla de Lua necesite un atributo que Rust no lee |
| Ganchos de Lua para ítems | El primer pedido del dueño que no se resuelva cambiando un número |
| Alias para renombrar | El primer renombre con ítems ya guardados |
| Índices sobre el JSONB o tablas por sistema | El primer reporte o restricción por opción que haga falta seguido |
| `since` / `until` por ítem | Que haga falta activar contenido por fecha dentro de un paquete |
| Lenguaje de fórmulas en datos | Tres fórmulas que no entren en los parámetros del perfil |
| Registro genérico de componentes | Que las partes opcionales pasen de unas diez |
| Sets antiguos | Confirmar que el cliente 1.02i los muestra (no lo sé) |

---

## 7. Qué me haría cambiar de opinión

- **Identidad.** Si no hay ítems propios que choquen con números oficiales, grupo y número alcanzarían como clave guardada. El nombre seguiría valiendo para datos y Lua.
- **TOML.** Si el dueño quiere editar ítems desde un panel con el servidor andando, las definiciones tendrían que ir a la base, con el costo de las actualizaciones.
- **Capas.** Si en la práctica se corre una sola season por servidor y nunca se mezcla, un catálogo completo por season es más simple. Si al portar la season 2 la mayoría de los ítems base cambia, las capas pierden la ventaja.
- **Híbrido.** Si al portar `CItem::Convert` las estadísticas propias resultan ser sumas simples sin orden de operaciones, usaría solo modificadores. Lo decide una prueba que compare contra el cliente los 500 ítems en todos los niveles.
- **JSONB.** Si una medición muestra que decodificar el estado en el ingreso pesa, o si aparecen reportes y controles de duplicados por opción, pasaría las opciones a columnas o filas.
- **Efectos en Rust.** Si el dueño agrega ítems usables propios cada semana, el uso iría a Lua. A 7–9 µs por llamada el costo no es problema en acciones de uso.
- **Lua en combate.** Lo reconsideraría con una medición que muestre menos de 1 µs por llamada, o con pocas decenas de golpes por segundo.
- **Dato que falta.** El archivo de ítems y el `Convert` de la 1.02i. Sin ellos no puedo confirmar cuántas excepciones por número existen ni si entran en perfiles con parámetros. Si son muchas y no entran, haría falta una función por familia en Rust, elegida por el perfil.
