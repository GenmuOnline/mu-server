# Consulta: cómo modelar los ítems de un servidor de MU Online

Pedimos tu recomendación propia y argumentada. Nadie más la vio todavía. Las opciones están en orden alfabético: el orden no significa nada, y podés proponer una que no esté. Si un dato te falta, decilo. Si algo de acá está mal, corregilo. Separá lo que comprobaste de lo que deducís. Contestá en español, claro y sin relleno.

## El proyecto
- Servidor nuevo de MU Online en Rust (edición 2024). Lo mantiene una persona con ayuda de agentes. Todavía no hay código de juego.
- Cliente original 1.02i (season 1, aproximadamente). **Tiene que poder sumar seasons posteriores**, y un servidor puede mezclar cosas de varias seasons («repack»).
- PostgreSQL para lo que se guarda de los jugadores. Configuración en TOML. Lua (Luau, con `mlua`) para reglas que el dueño cambia sin recompilar. Recarga en caliente, por consola.
- Un solo hilo del juego por proceso. No espera a la base ni al disco.
- Reglas de código: primero la especificación, pruebas antes del código, legible antes que ingenioso, funciones cortas y de baja complejidad, módulos separados, nada de objetos que hagan todo, nada de tipos «cualquiera» salvo necesidad, y **no crear nada hasta que haga falta**.

## Lo que pide el dueño
1. El mejor modelado posible, con las mejores prácticas, y **lo más semántico posible**.
2. Los ítems pueden cambiar de una season a otra. Tiene que ser fácil agregar ítems de otra season y atributos distintos.
3. Le gusta el modelado de OpenMU y quiere tomarlo de ejemplo, si conviene.
4. Saber qué conviene hacer en Lua y qué en Rust.

## Hechos
**El cliente.** Identifica un ítem por grupo y número. Tiene sus propios datos (nombre, dibujo, tamaño, texto con daño y requisitos) en sus archivos: si el servidor calcula distinto, el jugador ve un número y recibe otro. Un ítem viaja en 3 bytes en la 0.75, 4 en la 0.95, 7 en la 1.02i, 12 desde la season 5 y 15 en un cliente moderno.

**El servidor viejo 1.02i.** Los datos están en un archivo de texto. El resto está en código: en `CItem::Convert` hay fórmulas de daño, defensa y requisitos según nivel y excelente, con excepciones por número de ítem (por ejemplo, `type >= 0x183 && type <= 0x186` para las alas 2). Además, 14 archivos nombran ítems por número.

**Casos que no son «una espada con daño»:**
- El mismo número es otra cosa según su nivel: cajas, entradas a eventos, joyas.
- Mascotas con nivel y experiencia propios (Dark Raven, Dark Horse).
- Alas con opciones propias y requisitos que siguen otra fórmula.
- Sets antiguos: bonus por cantidad de piezas puestas.
- Ítems de nivel 380 con opción propia, agregada en la máquina del caos.
- Después: armonía, engarces (una lista ordenada, con vacíos), fenrir de colores, ítems que vencen, ítems atados al personaje.
- Al usarlos: pociones, joyas que mejoran otro ítem, frutas que suben o bajan atributos, orbes y pergaminos que enseñan, invitaciones que llevan a otro mapa.

**OpenMU** (C#, commit `7dd03ea`):
- `src/DataModel/Configuration/Items/`: `ItemDefinition` (unas 40 propiedades), `ItemOptionDefinition`, `IncreasableItemOption`, `ItemOptionType`, `ItemSetGroup`, `ItemBasePowerUpDefinition` (atributo, valor, forma de sumar y tabla por nivel), `ItemStatProfile` y `ItemStatTerms` (las fórmulas, como datos).
- Todo efecto numérico es un atributo del sistema de atributos: `src/AttributeSystem/`, `src/GameLogic/Attributes/Stats.cs`, `src/GameLogic/ItemPowerUpFactory.cs`.
- La instancia es `src/DataModel/Entities/Item.cs`. `SocketCount`, `PetExperience` y `ExpiresAt` son columnas de todos los ítems. Las opciones son filas (`ItemOptionLink`).
- Las definiciones viven en la base y las llena un programa en C#: `src/Persistence/Initialization/{Version075,Version095d,Version097d,VersionSeasonSix}/Items`. La season 6 no parte de la 0.95d: se define entera. Hay 282 archivos en `Initialization/Updates` para actualizar bases ya creadas.
- `ItemDefinition.IntroducedIn` guarda la versión en la que apareció.
- Usar un ítem es código: `src/GameLogic/PlayerActions/ItemConsumeActions/` tiene 65 archivos, parte de ellos con configuración.
- Qué bytes salen depende del cliente: `src/GameServer/RemoteView/ItemSerializer*.cs`.

**Emuladores de WoW.** AzerothCore define cada ítem en una fila de más de 130 columnas (`item_template`), con grupos numerados (`stat_type1`…`stat_type10`, `spellid_1`…`spellid_5`). Los efectos son hechizos enlazados por número. `ScriptName` enlaza un script de C++ para los pocos casos raros. Eluna (Lua) agrega avisos al usar y al vencer. En la instancia, `enchantments` es un texto con números separados por espacios.

**Medido por nosotros:** preguntarle algo a un script de Lua ya cargado, con un personaje de ejemplo y la respuesta validada, tarda unos 7 a 9 µs. Crear el motor y cargar el script de nuevo, unos 160 µs.

## Decisiones y opciones

**1. Cómo se identifica una definición**
- Grupo y número, como el cliente.
- Identificador propio sin significado (número o UUID).
- Nombre propio estable (`kris`, `wings_of_satan`), con grupo y número como dato del protocolo.

**2. Dónde viven las definiciones**
- Código Rust.
- Lua (tablas que el servidor lee y valida).
- PostgreSQL, como OpenMU.
- TOML u otro formato de datos.

**3. Cómo se expresa que una season cambia un ítem**
- Capas: un conjunto base y otro con solo las diferencias.
- Un catálogo único, donde cada ítem dice desde y hasta cuándo existe.
- Un catálogo completo por season.

**4. Cómo se expresan los efectos y atributos**
- Campos fijos por tipo de ítem (daño, defensa…).
- Lista de modificadores sobre atributos con nombre, como OpenMU. Atributos como enumeración de Rust, o como nombres que se registran al cargar.
- Una función por ítem o por familia.

**5. Cómo se expresa lo que es distinto en algunos ítems** (nivel que cambia qué es, experiencia de mascota, engarces, vencimiento)
- Campos opcionales en todos.
- Partes que se agregan al ítem que las tiene (componentes).
- Una enumeración de Rust con una variante por clase de ítem.

**6. Cómo se guarda cada ítem del jugador**
- Columnas fijas para todo.
- Columnas comunes y filas por opción.
- Columnas comunes y JSONB para lo demás.
- Columnas comunes y una tabla por sistema (mascotas, engarces, vencimiento).

**7. Dónde vive lo que pasa al usar o mejorar un ítem**
- Datos que eligen un efecto ya programado en Rust y le dan sus números.
- Lua.
- Rust, una función por caso.

## Qué necesitamos
1. **Tu recomendación para cada una de las 7,** con el motivo y qué cuesta.
2. **Qué va en Lua, qué en datos y qué en Rust.** Una tabla con: tamaño y requisitos base, fórmula por nivel, daño en cada golpe, opciones y su probabilidad, bonus de set, uso de poción, joyas, frutas, mezclas, caída de monstruos, precio, quién lo puede usar, mascotas, engarces.
3. **El modelo en concreto:** los tipos principales de Rust (solo firmas) y el archivo de definición escrito para estos cinco: Kris, unas alas 2, una caja que cambia según su nivel, Dark Raven, y un arma con engarces de una season posterior.
4. **Qué pasa al recargar** si un ítem que ya tienen los jugadores cambió de tamaño, perdió una opción o dejó de existir.
5. **Qué copiarías de OpenMU y qué no,** con archivo y línea.
6. **Qué no construirías todavía,** y qué señal te haría construirlo.
7. **Qué dato o prueba te haría cambiar de opinión.**

Solo lectura: no ejecutes ni modifiques nada. Podés leer el clon de OpenMU indicado. No busques otros archivos del proyecto: todo lo que hace falta está acá.
