# Ítems

2026-12-16. **Aprobado por el usuario.** Pidió el mejor modelado posible, lo más semántico posible, fácil de sumar ítems y atributos de otra season, con OpenMU de ejemplo, y saber qué va en Lua y qué en Rust.

Contestaron por separado [Fable](consultas/items-fable.md) y [Astra](consultas/items-astra.md), con la [misma pregunta](consultas/items-pregunta.md).

## En qué coinciden los dos
1. **Tres cosas separadas:** qué es el ítem (una Kris), qué tiene este ejemplar (+7, suerte) y cómo lo ve el cliente (grupo 0, número 0).
2. **Cada ítem tiene un nombre propio y estable:** `kris`, `wings_of_dragon`. El grupo y el número quedan solo para hablar con el cliente. El código nunca pregunta por un número.
3. **Si el nivel cambia qué es, son ítems distintos.** Box of Luck y Box of Kundun +1 comparten número en el cliente; acá son dos.
4. **Las definiciones van en TOML,** no en la base como OpenMU ni en Lua. OpenMU ya lleva 282 actualizaciones de base para corregirlas.
5. **Las seasons se suman como paquetes.** Uno base, y otro con lo que agrega o reemplaza. Repetir un ítem sin querer es un error al cargar.
6. **Efectos: atributo, operación y valor,** como OpenMU. La lista de atributos está en Rust, para que un nombre mal escrito falle al cargar. Un atributo con un significado nuevo necesita Rust, porque alguien tiene que usarlo en el combate.
7. **Lo especial son partes que tiene quien las necesita:** mascota, engarces, vencimiento. No columnas vacías en todos.
8. **Usar un ítem elige una acción de Rust y le da sus números.** Una poción chica y una grande son la misma acción.
9. **Nunca se guarda lo calculado:** daño, defensa y requisitos salen de la definición.
10. **Si el cliente no puede mostrar algo, no se carga.** El 1.02i no tiene dónde llevar engarces.

## En qué no coinciden

| | Fable | Astra | Decidido |
|---|---|---|---|
| **Guardar las opciones** | Un JSON por ítem: una fila, sin migraciones | Una fila por opción, y una tabla por sistema | **Astra.** La base puede impedir una opción repetida y contestar quién tiene tal ítem. Cuesta una migración por cada sistema nuevo |
| **Daño y defensa base** | Con nombre propio: `damage = [6, 11]` | Como cualquier otro atributo | **Fable.** Se lee mejor, y el daño tiene reglas propias |
| **Recargar un cambio de tamaño, o un ítem borrado** | Con confirmación; lo que no entra va a un lugar aparte | Se rechaza: pide una migración | **Astra.** Es lo que menos puede perder |
| **Cargar varios paquetes** | Desde el principio | Cuando llegue el segundo | **Astra.** Nada se crea hasta que haga falta |
| **Lua** | Casi nada por ahora | Tasas, recetas, premios y restricciones | **Astra,** y cada gancho se hace con su sistema |

## Cómo se escribe
Los valores son de muestra: salen de la season 6 de OpenMU, no del 1.02i.

```toml
[items.kris]
client = { group = 0, number = 0 }
size = [1, 2]
durability = 20
classes = "all"
requires = { strength = 40, agility = 40 }
equip = "one_hand"
weapon = { damage = [6, 11], attack_speed = 50 }
upgrade = { profile = "weapon", max = 13 }
options = ["luck", "additional_damage", "excellent_weapon"]

[items.wings_of_dragon]
client = { group = 12, number = 5 }
size = [3, 3]
durability = 200
classes = ["blade_knight"]
requires = { level = 215 }
equip = "wings"
armor = { defense = 45 }
wings = { damage_increase_percent = 32, damage_absorb_percent = 25 }
upgrade = { profile = "second_wings", max = 13 }
options = ["luck", "second_wings"]

[items.box_of_kundun_1]
client = { group = 14, number = 11, level = 8 }
size = [1, 1]
on_drop = { action = "open", table = "box_of_kundun_1" }

[items.dark_raven]
client = { group = 13, number = 5 }
size = [1, 1]
durability = 255
classes = ["dark_lord"]
equip = "one_hand"
pet = { species = "dark_raven", max_level = 50, experience = "dark_lord_pet" }
```

**Un efecto** es igual en una opción, un set o un engarce:

```toml
[options.excellent_weapon.attack_speed]
effect = { attribute = "attack_speed", operation = "add", value = 7 }
```

**Agregar algo de otra season:**

| Qué | Qué se toca |
|---|---|
| Una espada | Un bloque en TOML y `reload` |
| Una opción con atributos que ya existen | TOML |
| Un atributo con significado nuevo | Rust: la lista y dónde actúa |
| Un sistema nuevo, como los engarces | Rust, su tabla, y el cliente que los muestre |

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
En el [esquema](sql/schema_draft.sql), `items` guarda el nombre de la definición, el nivel, la durabilidad y dónde está. `item_options` guarda una fila por opción, con su nombre y su grado. Las mascotas y los engarces traen su tabla cuando se construyan.

### Procedencia del ejemplar

El [historial persistente](../../crates/storage/migrations/0004_items.sql) ya vincula el UUID del ejemplar a la operación que lo creó o modificó. El diseño amplía ese registro para que cada ejemplar persistente nuevo conserve su procedencia inicial. El servidor registra cómo se obtuvo, por ejemplo botín, equipo inicial, compra, mezcla, premio o canje, junto con el mundo, la fecha y la referencia de la operación. Si viene de una campaña, identifica la edición y la oferta que dio lugar a la entrega. La procedencia queda consultable después de archivar la campaña.

El registro se confirma junto con la entrega y permanece asociado al mismo UUID al moverlo, guardarlo, venderlo o aplicarle mejoras que conservan el ejemplar. El historial registra los movimientos y cambios posteriores. En los ejemplares anteriores se puede recuperar la procedencia si el historial la acredita. Cuando falta ese dato, se muestra como desconocida.

Dos ejemplares de la misma definición pueden pertenecer a ediciones distintas. El catálogo y los permisos de cada mundo siguen definiendo dónde se puede usar o comerciar el ítem. El registro de procedencia se incorpora al entregar el ejemplar y queda disponible para una futura subasta. [Campañas y ediciones en el monedero](monedero.md#campañas-temporales-y-ediciones-de-ítems) · [Subastas a futuro](monedero.md#subastas-a-futuro)

## Cómo se prueba
- **Contra el 1.02i:** una tabla con cada ítem, en cada nivel, normal y excelente, comparada con las fórmulas recuperadas y con lo que muestra el cliente. OpenMU hace algo parecido cuando cambia sus fórmulas (`ItemFormulasEqualTodayTest.cs`), y los dos recomiendan copiarlo.
- **Para empezar:** Kris, Wings of Dragon, Box of Luck y Dark Raven. Entre los cuatro tocan casi todo.

## Qué no se construye todavía
Paquetes de otra season, engarces, armonía, vencimiento, un editor en la base y un lenguaje de fórmulas. Se hacen cuando llegue el primer contenido que los use.

## Catálogo de 1.02i y despliegue en varios mundos

Sin más datos, la generación carga [content/items.toml](../../generations/season-1/content/items.toml). Con la clave `catalog` en `generation.toml` carga `content/catalogs/<catálogo>/items.toml`, y el otro paquete no se abre. El nombre lleva letras, números, punto, guion o guion bajo y empieza por letra o número. Una carpeta que no existe corta el arranque con la línea, el valor recibido y las carpetas disponibles. Cambiar la clave o el archivo elegido pide reiniciar el mundo. Las habilidades todavía no se cargan de ningún archivo.

Season 1 no tiene la clave: la elección de los datos está pendiente. Hay dos paquetes importados de `item(Kor).txt`, que queda fuera del repositorio:

| Paquete | Origen ([evidencia](evidencia/etapa-4.md#ítems-y-zen-de-monstruos)) | Definiciones | Filas con `Drop` = 1 e índice < 32 |
|---|---|---:|---:|
| [repack-vm](../../generations/season-1/content/catalogs/repack-vm/items.toml) | La copia de la VM | 348 | 330 |
| [repack-extracted](../../generations/season-1/content/catalogs/repack-extracted/items.toml) | El repack extraído | 363 | 349 |

Cada definición lleva `drops` cuando su fila de la tabla marca `Drop`. De las variantes de un mismo grupo y número, a lo sumo una la lleva. La marca no es toda la posibilidad de caer: el 1.02i sortea algunos ítems por listas propias aunque no la tengan, y filtra otros que sí la tienen ([evidencia](evidencia/etapa-4.md#ítems-y-zen-de-monstruos)). Figurar en el catálogo tampoco garantiza que un ítem llegue a caer: el sorteo todavía no está construido.

Las claves ya publicadas conservan en cada paquete su definición completa, incluidas clases, requisitos, durabilidad y nivel de caída. De la fuente solo sale la marca `drops`. Los ítems nuevos salen de la fuente, con las clases y los niveles de uso que impone MyDLL. Donde la tabla trae otros números para una clave publicada, `differences.txt`, junto a cada paquete, los lista. Por eso todo lo que un personaje guarda hoy sigue siendo válido al seleccionar un paquete, y lo fija [una prueba](../../crates/content/tests/season_1_items.rs). Los anillos, los colgantes, `fruit` y el anillo de transformación admiten hasta +5. Las mascotas y lo que el servidor inserta por listas propias, como la pluma, quedan en +0. `wizard_ring` queda en +0 porque comparte número con los dos anillos del guerrero.

En el repack extraído, Explosion Blade y Grand Viper Staff suman durabilidad normal y mágica por encima de lo que entra en un byte con las mejoras altas, así que su nivel máximo queda en 7 y 11.

Las claves no son las mismas en los dos paquetes, porque cada fuente marca `Drop` en filas distintas, y varios ítems nuevos cambian clases, durabilidad o nivel máximo. Con ejemplares guardados, pasar de un paquete al otro es una migración coordinada; [la misma prueba](../../crates/content/tests/season_1_items.rs) lista las claves afectadas en cada sentido. Conviene elegir antes del primer arranque.

Se importa lo que el sorteo del 1.02i alcanza (`Drop` activo y número menor que 32), las excepciones que el servidor sortea por listas propias, el virote y las claves ya publicadas. Todavía no tienen tipo de equipo las armaduras, las armas de dos manos, las ballestas, los virotes, los báculos, los colgantes, el anillo de transformación ni las mascotas, salvo Dark Raven: figuran en el catálogo, pero no se equipan ni llevan opciones. Ningún paquete trae alas de primera generación, porque ninguna de las dos tablas las marca. Las claves y la habilidad del arma salen de [las tablas del importador](../../crates/content/examples/import_items/) y de las reglas del GameServer.

Para volver a escribir un paquete, el importador pide el archivo, el catálogo publicado, una carpeta sin esos archivos y el SHA-256 de la fuente, sus 64 dígitos hexadecimales, que copia en la cabecera:

```sh
cargo run -p content --example import_items -- "item(Kor).txt" generations/season-1/content/items.toml SALIDA SHA256
```

La clave de definición identifica el tipo de objeto. Cada ejemplar conserva la clave, el nivel de mejora, la durabilidad actual y sus opciones. El grupo y número del cliente se consultan al traducir paquetes. En una caja con variante fija el nivel del cliente distingue la definición. Por ejemplo, el nivel 8 del grupo 14, número 11 corresponde a la primera Box of Kundun. El ejemplar se guarda con mejora 0.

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

Si suben los requisitos de nivel o atributos, el personaje conserva el ejemplar equipado en su ranura al entrar o recuperar el inventario desde la base, incluso con la mochila llena. La restauración comprueba el catálogo, la ranura, la clase, la vida del compañero y la combinación de las manos. Equipar un ítem aplica los requisitos vigentes, incluso si el mismo personaje lo llevaba puesto antes. El alta de personajes valida sus equipos iniciales con esos mismos requisitos.
