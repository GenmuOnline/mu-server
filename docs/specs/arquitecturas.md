# Arquitecturas posibles, pensadas para avanzar de generación

Pedido del 2026-12-15: arquitecturas bien organizadas que permitan pasar de una season a la siguiente.

> **Elegida por el usuario (2026-12-15): la D.** Con una condición: **es la forma de ordenar, no una lista de cosas para construir.** Nada se crea hasta que se necesite: ni crates, ni carpetas de sistemas, ni manifiesto, ni fases, ni escalón.

## Qué es «avanzar bien»
1. Los jugadores pasan **con sus personajes**, sin empezar de cero.
2. La generación vieja sigue funcionando igual, y se puede comprobar.
3. Un error se arregla una vez, no una por generación.
4. Un sistema nuevo (engarces, árbol maestro) no ensucia los que ya están.
5. Se puede abrir contenido de a poco, sin cambiar de generación.

## Dónde se queda OpenMU (comprobado en `7dd03ea`)

| | Lo que hace bien | Dónde se corta |
|---|---|---|
| Reglas | La lógica no pregunta la versión: 3 archivos de 1.430 la nombran | — |
| Paquetes | Elige cada respuesta según el cliente | Ordena las versiones en una sola línea (`CompareTo`). Su propio cliente tuvo que llamarse **«season 106»** (`DataInitialization.cs:66`). Un repack no entra en esa línea |
| Datos | Una carpeta por versión | Están escritos en C# (la season 6, 39.445 líneas). Casi no heredan: hay **282 actualizaciones, muchas repetidas por versión** |
| Cambiar de versión | `-version:` al instalar | **Solo con la base vacía.** No encontré ningún camino para pasar personajes de una versión a otra |
| Sistemas | Son plugins que se prenden | La season no dice qué sistemas trae: se configura a mano |

Los de WoW resuelven otra parte. AzerothCore es una sola expansión. CMaNGOS tiene un servidor completo por expansión. **VMaNGOS** abre contenido por fases dentro de una misma versión: una criatura existe desde y hasta cierta fase, y un ítem usa la última definición disponible.

## Qué cambia de verdad entre generaciones
Medido en el caso real que tenemos: el repack sobre el 1.02. De las 8.230 líneas de reglas de MyDll:

| Parte | Cuánto |
|---|---|
| Sistemas nuevos enteros: asedio, duelo, bodas, alianzas, stronghold | **57%** |
| Reglas y contenido | 20% |
| Traducir paquetes | 17% |
| Comandos y avisos | 7% |

Una arquitectura que solo separa «datos por versión» deja afuera más de la mitad.

## Las opciones

### A. Un servidor por generación
Copias o ramas. Como CMaNGOS y TrinityCore.
- **A favor:** lo más simple de entender. Cada generación es exacta y no molesta a las otras.
- **En contra:** cada arreglo se hace varias veces. Para una persona, la segunda generación ya duplica el trabajo.

### B. Un núcleo y una carpeta de datos por generación
Como OpenMU.
- **A favor:** un solo código. Agregar ítems y mapas es fácil.
- **En contra:** los sistemas nuevos terminan en el núcleo, con condiciones. Y no dice cómo pasan los personajes.

### C. Una sola línea de tiempo
Todo el contenido junto, marcado «desde» y «hasta». Como VMaNGOS.
- **A favor:** ideal para un servidor progresivo, que abre contenido mes a mes.
- **En contra:** sirve dentro de una misma versión del cliente. Si cambian los paquetes o los sistemas, no alcanza. Y un repack no está en la línea.

### D. Núcleo, sistemas enchufables y generaciones con escalón
Toma el núcleo sin versiones de OpenMU y las fases de VMaNGOS, y agrega lo que a los dos les falta: los sistemas como piezas enteras y el paso de los personajes.

```
                     generación = una combinación con nombre
        ┌───────────┬───────────┬──────────┬───────────┬──────────────┐
        │ protocolo │ contenido │  reglas  │ sistemas  │   escalón    │
        │  cliente  │  archivos │   Lua    │ que prende│ cómo se llega│
        └─────┬─────┴─────┬─────┴────┬─────┴─────┬─────┴──────┬───────┘
              ▼           ▼          ▼           ▼            ▼
        ┌──────────────────────────────────────────────┐  personajes
        │ núcleo: mapas, movimiento, ítems, combate    │  de la anterior
        └──────────────────────────────────────────────┘
```

- **A favor:** cumple las cinco condiciones de arriba.
- **En contra:** pide más disciplina desde el principio, y hay que elegir bien los puntos donde se enchufa un sistema. Si se eligen mal, hay que rehacerlos.

| | A | B | C | D |
|---|---|---|---|---|
| Pasan los personajes | hay que hacerlo aparte | no | sí, misma versión | sí, con escalón |
| Lo viejo sigue igual | sí | depende | depende | sí, con sus pruebas |
| Se arregla una vez | no | sí | sí | sí |
| Sistemas nuevos sin ensuciar | sí, por copia | no | no | sí |
| Contenido por fases | no | no | sí | sí |
| Esfuerzo ahora | bajo | bajo | medio | **más alto** |

## Cómo se ve la D

```
mu-server/
  apps/        mu-login   mu-world
  crates/
    protocol   cabeceras, cifrado y mensajes; un perfil por cliente
    obfuscation  capa opcional
    game       el núcleo: mapas, personajes, ítems, combate, grupos
    systems/   guild  alliance  duel  marriage  devil_square  blood_castle  castle_siege …
    content    lee, valida y recarga archivos y scripts
    storage    PostgreSQL
    runtime    conexiones, consola, apagado
  generations/
    season-1/  generation.toml   content/   rules/   tests/
```

**Un sistema es una carpeta completa:** su lógica, sus mensajes, sus tablas, sus datos y sus pruebas. Se prende en el manifiesto. El núcleo no sabe que existe; el sistema se anota en puntos fijos: un mensaje que llega, algo que pasó en el mundo, el reloj, o una pregunta («¿puede entrar?»).
Los 24 ganchos de MyDll son la primera lista de esos puntos, sacada de un caso real.

**Una generación es un manifiesto:**

```toml
name     = "season-1"
protocol = "custom-1.02.09"
systems  = ["guild", "alliance", "duel", "marriage", "devil_square", "blood_castle", "castle_siege"]
```

No tiene número de orden. El protocolo, el contenido y los sistemas se eligen por separado, así que un repack es una generación como cualquiera.

**Dos maneras de avanzar, que no hay que mezclar:**

| | Fase de contenido | Escalón de generación |
|---|---|---|
| Ejemplo | abrir un mapa el mes que viene | pasar a la season siguiente |
| Cambia | archivos | protocolo, sistemas, contenido y personajes |
| El jugador | no nota nada | baja un cliente nuevo |
| Cómo | `reload` | se apaga, `mu-world upgrade`, se prueba, se abre |
| Vuelta atrás | se cambia la fase | con el respaldo |

**El escalón** dice cómo llega cada cosa: qué clase pasa a ser cuál, qué ítem cambió de número, qué se hace con lo que ya no existe. Trabaja sobre una copia, informa todo lo que no pudo pasar y se prueba antes del día.

**Las pruebas de cada generación viven con ella.** Al agregar la segunda, las de la primera tienen que seguir dando lo mismo.

## El núcleo no es fijo, y los ítems no están adentro
Pregunta del usuario (2026-12-15): cada season agrega ítems; si el ítem está en el núcleo, ¿queda fijo?

No. **«Núcleo» quiere decir «lo que comparten todas», no «lo que no se toca».** Es código como el resto: crece cuando una season trae algo que también le sirve a las demás. Lo que no hace es preguntar de qué season es.

Del ítem, el núcleo sabe lo mínimo: ocupa un lugar, tiene un tamaño, un nivel, una durabilidad, un dueño y una lista de opciones. **No sabe qué ítems existen ni qué opciones hay.**

**Qué agregó cada versión a los ítems** (comprobado en OpenMU): la 0.75 tenía suerte, opción adicional y alas. La 0.95d sumó excelentes. La season 6 sumó antiguos, armonía, guardián, engarces y fenrir. O sea: cada tanto llega no solo un ítem nuevo, sino **un tipo nuevo de opción**.

| Lo que trae la season | Qué se hace | Se toca el núcleo |
|---|---|---|
| Una espada nueva, con opciones que ya existen | se agrega al archivo de ítems y se recarga con `Generation::reload_items`; cambiar de catálogo con la clave `catalog` pide reiniciar | no |
| Cambian daño, precio o requisitos | se edita el archivo | no |
| Suben o bajan los topes: nivel, mejora, gremios por alianza | son datos de la generación | no |
| Un tipo nuevo de opción: engarces | un sistema `sockets`: qué hace, cómo se pone y cómo se saca. Se guarda como filas en `item_options` | no |
| El ítem viaja con más bytes: 7 en el 1.02, 12 en la season 6 | el perfil de protocolo de ese cliente | no |
| Algo que todas las seasons van a usar | se agrega al núcleo, y las pruebas de las anteriores tienen que seguir dando lo mismo | sí |

```toml
# content/items.toml de la generación, o content/catalogs/<catálogo>/items.toml si elige uno
[[item]]
key = "kris"
client = { group = 0, number = 0 }
size = [1, 2]
durability = 20
base_level = 6
requirements = { strength = 39, agility = 39 }
equip = "one_hand"
classes = [{ key = "dark_wizard" }, { key = "dark_knight" }, { key = "fairy_elf" }, { key = "magic_gladiator" }, { key = "dark_lord" }]
weapon = { damage = [6, 11], attack_speed = 50 }
max_level = 13
options = ["luck", "additional", "excellent"]
drops = true
```

OpenMU se quedó corto también acá: `SocketCount`, `PetExperience` y `ExpiresAt` son columnas fijas de **todos** los ítems (`DataModel/Entities/Item.cs`), también en las versiones que no los tienen. Acá, lo que es de un sistema se guarda con ese sistema.

Los datos del ejemplo son de muestra.

## Los eventos: llegan nuevos y crecen los que están
Pregunta del usuario (2026-12-15). Son dos casos distintos.

**Comprobado en OpenMU:** la 0.75 no tenía eventos de este tipo; la 0.95d, Devil Square. La season 6 sumó Blood Castle, Chaos Castle, Castle Siege, Crywolf, Doppelganger, Illusion Temple, Imperial Guardian y Kanturu.

**El caso de Blood Castle:** nació con 6 castillos (0.96, 2003), tuvo 7 desde la 0.98r (2004) y 8 desde la Season 3 (2007). Más casos en [`historia-de-las-versiones.md`](historia-de-las-versiones.md).

**En nuestro servidor, crecer es recompilar:** los 7 castillos, sus niveles de entrada, puntajes y premios están escritos en `BloodCastle.cpp:38-70`.

| Lo que trae la season | Qué se hace | Se toca el código |
|---|---|---|
| Un castillo más, otro nivel de entrada, otro horario, otros premios u oleadas | se agrega al archivo del evento | no |
| Cambia una decisión: cómo se calcula el puntaje, a quién se deja entrar | la regla en Lua de esa generación | no |
| El evento suma una etapa o un objetivo que antes no existía | se amplía su sistema, y se prende por archivo. Las seasons viejas no la tienen y sus pruebas siguen iguales | sí, solo el del evento |
| El evento es otro, aunque se llame igual | un sistema nuevo. El manifiesto elige cuál | sí, uno nuevo |
| Un evento nuevo | un sistema nuevo | sí, uno nuevo |

```toml
# generations/season-1/content/blood_castle.toml
[[castle]]
enter_level = [15, 80]
enter_level_special = [10, 60]      # Magic Gladiator and Dark Lord
[[castle]]
enter_level = [81, 130]
enter_level_special = [61, 110]
```

**Lo común entre eventos** (entrar, contar el tiempo, oleadas, premiar, sacar a la gente) se comparte. En OpenMU esa parte son 969 líneas, y Devil Square se apoya en ella con 137. **Acá no se arma por adelantado:** el primer evento se escribe entero, y lo común se saca cuando se haga el segundo, que es cuando se sabe qué es común de verdad.

## ¿Aguanta los cambios reales del repack?

| Cambio real | Dónde cae en la D |
|---|---|
| Castle Siege completo | sistema `castle_siege`, que pide `alliance` |
| Ítems de 7 bytes en lugar de 4 | protocolo |
| Códigos cambiados por FoxAnti | capa `obfuscation` |
| 29 mapas, ítems nuevos | contenido |
| Sets antiguos | sistema, con sus opciones como filas en `item_options` |
| Durabilidad de +12 y +13, puntos por nivel | reglas |
| Mando del Dark Lord escondido en las misiones | escalón: pasa a su columna |
| Baúles extra | contenedores en la base |

Todos tienen un lugar, y ninguno obliga a tocar el núcleo por ser de otra versión. Es una prueba en papel: la de verdad es construir los primeros sistemas.

## Cuándo nace cada cosa

| Pieza | Nace cuando |
|---|---|
| Una crate | hay código para ella |
| `systems/<nombre>/` | se construye ese sistema. El primero que haga falta, no antes |
| Un punto de enganche en el núcleo | un sistema real lo pide |
| `generation.toml` | hay algo que prender o apagar |
| Fases de contenido | se quiera abrir algo más adelante |
| Escalón, y elegir entre copiar o heredar | exista una segunda generación |

Desde el principio solo se cuidan tres cosas, que después serían caras: el núcleo no nombra versiones, cada sistema vive entero en su carpeta, y los datos están en archivos.
