# Servidor de MU en Rust: diseño

Versión 5. **Aprobado por el usuario el 2026-12-16.** Se programa por etapas, con un PR por tarea.
Une lo investigado de los ocho programas viejos, el plan de octubre y la arquitectura elegida. Fable y Astra revisaron la versión 1. Esta no la revisó nadie entera; sobre las decisiones abiertas opinaron los dos, a ciegas.

## Para qué
Un servidor de MU Online **nuevo**, hecho en Rust a partir de lo que se pudo recuperar del 1.02i. Se juega como el 1.02i, por dentro usa técnicas actuales, y está ordenado para avanzar de generación (season) más adelante.

| Del 1.02i se toma | No se toma |
|---|---|
| Lo que el jugador ve: mensajes, números, reglas, eventos | Cómo está hecho |
| Las reglas escondidas en la base y en programas auxiliares | Comandos ocultos. Errores que pierden datos o permiten trampas |

Las dos listas están en [`que-se-rescata.md`](que-se-rescata.md). Cada diferencia queda anotada, con la prueba que la muestra.

**Afuera:** interfaz gráfica, protocolo nuevo, microservicios y cualquier otra season. MuRet no es parte del servidor: se usa de referencia y para probar.

## Quién decidió qué

| | |
|---|---|
| **El usuario** | Rust, sin etapa en C++ moderno. Consola. Dos programas, `mu-login` y `mu-world`. PostgreSQL con nombres nuevos. Lua y recarga en caliente. Cliente 1.02i original. La ofuscación del cliente, opcional y con ese nombre. Arquitectura D. Nada se crea hasta que se necesite. Es una recreación, y el comando oculto que borra tablas no existe. Subservidores sin duplicar programas ni datos, y se reinicia uno sin desconectar a los otros. `mu-login` administra los servidores. Entrada y VIP como OpenMU por ahora; a futuro, un canal con tiempo a la vista, como el Gold Channel. Mensajes privados y de gremio entre subservidores. El asedio, en uno fijo. Los demás eventos, configurables como en OpenMU |
| **El usuario, 2026-12-16** | Un solo hilo del juego por `mu-world`. La base empieza vacía. Con esto no queda ninguna decisión abierta: [`decisiones-abiertas.md`](decisiones-abiertas.md) |
| **El usuario, en su documento** | [Subservidores](subservidores.md), [entrada y VIP](entrada-y-vip.md), [resets](resets.md), [reconexión](reconexion.md), [administradores](administradores.md), [nombres](reglas-de-nombres-de-jugadores.md), [ítems](items.md) y los [errores del 1.02i](errores-del-1.02i.md) |
| **Propuesto por Claude,** aprobado con el resto, sin discutirlo punto por punto | Todo lo demás: las crates, los límites de conexión, cómo se guarda, el esquema, los cuatro tipos de script y el orden de las etapas |

La arquitectura se comparó en [`arquitecturas.md`](arquitecturas.md): un servidor por generación, un núcleo con datos por versión, una línea de tiempo, y la D, que eligió el usuario.

## Programas

```
 cliente 1.02 ──44405──► mu-login ──┐
              ──55901──► mu-world ──┴──► PostgreSQL
```

- **`mu-login`** da la lista de mundos y administra cuentas por consola.
- **`mu-world`** es el juego. La contraseña llega acá: así funciona el cliente original.
- **`mu-login` administra los servidores** (pedido por el usuario): lista, reparto de carga y, más adelante, cola. La entrada y el VIP siguen a OpenMU: un permiso con vencimiento en la cuenta, que el mundo comprueba después de la contraseña. Detalle en [`entrada-y-vip.md`](entrada-y-vip.md).
- **Entre ellos no se hablan directo: usan la base** (propuesto por Claude). El mundo renueva su fila; si deja de hacerlo, sale de la lista.
- Son dos para poder reiniciar el mundo sin cortar la entrada.

**Subservidores** (decidido por el usuario): con y sin PvP, VIP y otros, y reiniciar uno no desconecta a los demás. Cada uno es el mismo `mu-world` abierto con su archivo, sobre la misma base. Los cambios de gremio se avisan por la base. Detalle en [`subservidores.md`](subservidores.md).

## Organización del código
Este repositorio.

```
mu-server/
  apps/mu-login   apps/mu-world
  crates/
    protocol     cabeceras, cifrado, cortar el flujo, y los mensajes en la forma original de Webzen
    obfuscation  lo que el cliente de hoy le agrega al protocolo; se puede borrar y todo lo demás compila
    runtime      conexiones, consola, registro y apagado
    storage      todo el SQL, en operaciones con nombre
    game         el núcleo: mapas, personajes, ítems, combate, grupos
    systems/     guild, alliance, blood_castle…  una carpeta completa por sistema
    content      lee, valida y publica datos y scripts
  generations/season-1/   datos, reglas en Lua y pruebas
```

**Cada pieza nace en la etapa que la usa:** `protocol`, `obfuscation` y `runtime` en la 1; `storage`, `game` y `content` en la 2; el primer sistema, cuando haga falta.

Tres reglas desde el principio, que después serían caras:
1. **`game` no nombra versiones, ni conoce la red, la base o el reloj.** Recibe acciones y tiempo, y devuelve hechos («se movió», «recibió daño»). Así se prueba una partida entera en memoria.
2. **Un sistema vive entero en su carpeta:** lógica, mensajes, tablas, datos y pruebas. El núcleo no sabe que existe.
3. **Los datos están en archivos.** [Lo que trajo cada season](historia-de-las-versiones.md) muestra por qué: los eventos suman niveles y los topes cambian.

Una prueba automática controla que nadie use lo que no debe.

## Conexiones
Comparación con OpenMU, TrinityCore y AzerothCore en [`conexiones.md`](conexiones.md).

- **Una tarea asíncrona por conexión** (tokio), en lugar de lugares fijos y un candado para todas.
- **Se filtra antes de leer:** tope total y por dirección, y lista de direcciones bloqueadas.
- **Todo tiene tope:** largo del paquete, pedidos por segundo, tiempo para presentarse, tiempo callado y tiempo por escritura. El que se pasa, se va, sin afectar a nadie.
- **Una tabla dice qué mensaje se atiende y en qué estado** de la conexión.
- **En el mundo, además:** cola de salida por jugador con tope de bytes, avisos juntados cuando hay espera, y tope de mensajes por jugador en cada vuelta.
- **Administración, solo por la consola.** Nunca por un puerto.
- **Apagado ordenado:** no entra nadie, se guarda lo pendiente, se cierra. El orden y el tiempo límite, en [`caidas-y-respaldos.md`](caidas-y-respaldos.md).

## Entrar
- **Primero la contraseña; después, si ya está conectada.**
- **Si la cuenta ya está adentro,** se comprueba si esa conexión responde: si responde, gana; si no, el nuevo retoma el personaje. Detalle en [`reconexion.md`](reconexion.md).
- **Los fallos se cuentan por cuenta y por dirección,** no solo por conexión.
- **Si la base no contesta, lo dice.** No contesta «no existe».
- La sesión se borra junto con el último guardado, así que reingresar rápido nunca carga datos viejos.

## Concurrencia
1. **Un hilo común, sin `async`, es dueño del mundo.** Red y base son tareas aparte que le mandan mensajes. El paso del tiempo también es un mensaje.
2. **El mundo nunca espera a nadie.** Pide y sigue; la respuesta llega después.
3. **Cada mapa es dueño de lo suyo desde el principio**, aunque corran en un hilo. Repartirlos después no obliga a rediseñar.
4. **Los identificadores llevan número de uso:** una respuesta atrasada no le llega a quien ocupó el mismo lugar.
5. **Una grilla por mapa** dice quién ve a quién, en lugar de recorrer a todos.

**Medido** con una prueba descartable que **solo camina**, una corrida por caso ([detalle y límites](evidencia/prueba-de-carga/LEEME.md)):

| Caso | Un hilo | Cuatro hilos, por grupo de mapas |
|---|---|---|
| 800 en un mapa | 2,7 ms, hilo al 20% | no ayuda: es un solo mapa |
| 3000 en 20 mapas | 3,9 ms, hilo al 30% | 4,5 ms, cada hilo al 11% |
| 3000 en un mapa | unos 20 ms, hilo del 73 al 96%, con grilla y avisos juntados | no ayuda: es un solo mapa |

No dice cuántos jugadores aguanta el juego completo: faltan monstruos, combate, cifrado y base. Se repite en las etapas 2 y 4.

## Guardado
- **Un ítem es una fila con su identificador, y cambia de dueño.** Nunca se borra y se crea de nuevo. El identificador lo pone el servidor, sin esperar a la base.
- **Mezcla, comercio, compra y baúl:** los ítems quedan trabados, la base confirma, y recién entonces el jugador ve el resultado. Si la base falla, la operación no pasó.
- **Tirar y levantar también se guardan.** Lo tirado se puede levantar cuando la base confirmó que se tiró.
- **Experiencia, posición, vida y maná** se guardan al salir y en [plazos configurables por mundo](evidencia/etapa-3.md#calendario-elegido-para-cada-mu-world). Por defecto, cada personaje tiene su primer vencimiento entre 30 y 90 s del ingreso, por sorteo. Los siguientes vencen cada 60 s. Se escriben los cambios y la confirmación puede demorarse. La primera entrega cubre la posición.
- **Cada personaje tiene una sola fila de guardados, en orden.** Un comercio guarda primero lo pendiente de los dos.
- **«No hay» y «falló» son respuestas distintas.** Lo que no se cargó bien no se puede guardar. En 1.02i esa confusión puede vaciar un baúl.
- **Cada operación tiene un identificador.** Si la conexión se corta justo al confirmar, se pregunta si entró; no se repite a ciegas.
- **Si la base no responde,** se sigue jugando, pero no se aceptan operaciones que muevan ítems o zen.
- **El guardado de una sesión reemplazada no entra.** Probado con dos conexiones a la vez.
- **Caídas, base caída y respaldos:** en [`caidas-y-respaldos.md`](caidas-y-respaldos.md).

## Paquetes
- **Se manda lo que espera el cliente de hoy:** el GameServer más los 32 mensajes que reescribe MyDll.
- **El servidor habla siempre el protocolo original de Webzen. La ofuscación es una capa aparte**, entre ese protocolo y el cable, que se elige por configuración:

| Modo | Cliente | Con qué se comprueba |
|---|---|---|
| con ofuscación | el `main.exe` 1.02i de hoy, que no arranca sin su DLL | el cliente original y las capturas |
| sin ofuscación | un cliente sin esa DLL | MuRet compilado sin la capa, y el `main.exe` decompilado |

  MuRet está incompleto: sirve para probar rápido, pero ninguna etapa se cierra solo con él.
- **Se lee y escribe por posición.** Los de la etapa 1, a mano. Desde la etapa 2, cada paquete se describe en un archivo de su perfil, y de ahí salen el código, la documentación y las pruebas (decidido por el usuario el 2026-12-16): [`protocolos-por-version.md`](protocolos-por-version.md).

## Datos y reglas en caliente

| | Qué va | Se cambia con |
|---|---|---|
| Archivos | números: porcentajes, horarios, premios, tiendas, niveles de un evento | `reload` |
| Lua | decisiones | `reload` |
| Rust | lo que puede duplicar o perder algo | recompilar |

**Un script puede ser de cuatro tipos,** tomados de tu investigación de los emuladores de WoW:

| Tipo | Hace | Ejemplo |
|---|---|---|
| Fórmula | recibe números y devuelve un número | experiencia, tasa de una mezcla |
| Permiso | contesta sí o no | quién entra a un evento |
| Aviso | se entera de algo que ya pasó | anunciar un premio |
| Pedido | pide algo; Rust lo valida y lo hace | dar un ítem, empezar una invasión |

Se lee aparte, se valida, se corren las pruebas y se cambia de una vez. Si algo falla, sigue lo anterior y la consola dice archivo, línea y motivo. Lo que ya empezó termina con las reglas con las que empezó. Un script no toca archivos, red ni base, y tiene tope de tiempo y de memoria.

## Generaciones
Una generación es una combinación con nombre: protocolo, datos, reglas y sistemas prendidos. No lleva número de orden, porque un repack mezcla cosas de varias. **`game` pregunta qué está prendido, nunca qué season es.**

Hoy hay una sola. El manifiesto, las fases y la forma de pasar personajes a otra generación se hacen cuando exista la segunda.

## Base de datos
Esquema en [`schema_draft.sql`](sql/schema_draft.sql), probado en PostgreSQL 18, y explicación en [`base-de-datos.md`](base-de-datos.md).

- **Un ítem se guarda con su nombre propio,** como `kris`; el grupo y el número son del cliente. En [`items.md`](items.md).
- La base cuida la coherencia: un ítem en un solo lugar, un gremio por personaje, un maestro por gremio.
- Sin reglas de juego en procedimientos. Los datos del juego viven en archivos.
- Contraseñas con Argon2id, comprobadas fuera del hilo del mundo.
- Cada sistema trae sus tablas cuando se construye.

**La base nueva empieza vacía** y no hay importador (decidido por el usuario).

**El GameServer viejo no se usa** (decidido por el usuario).

## Etapas

| | Qué se hace | Termina cuando |
|---|---|---|
| **0. Referencia** | Cerrar las pruebas del C++ y congelarlo. Guardar casos y bytes como archivos | Las pruebas corren sin la máquina virtual |
| **1. La lista** | `mu-login`: consola, registro, `reload`, límites de conexión | El cliente ve la lista, elige y se conecta a la dirección que le dimos |
| **2. Entrar y caminar** | `mu-world`, cuentas y personajes en PostgreSQL | Dos clientes se ven caminar en Lorencia. Prueba de carga con cifrado |
| **3. Ítems** | Inventario, tiendas, baúl, comercio, guardado | Cortar la conexión o la base en cualquier paso no crea ni pierde nada |
| **4. Combate** | Monstruos, habilidades, grupos y [tasas de XP y botín](planes/stage-4-monster-rewards.md). El daño en Rust, la fórmula base de XP en Lua. Rust valida las contribuciones y aplica una vez la tasa fija resuelta en TOML. | Paridad con el 1.02i de referencia y prueba de carga con monstruos |
| **5. Sistemas y eventos** | Mezclas, misiones, gremios, Blood Castle, Devil Square y lo propio de MyDll, de a uno. La entrega de eventos incluye [ventanas de tasas en TOML y condiciones en MUna](planes/stage-4-monster-rewards.md#eventos-de-tasas-y-muna-en-etapa-5). | Cada uno, completo, de la entrada al premio |
| **6. Abrir** | Respaldos, administración y prueba larga con gente | Se puede dejar prendido, y un respaldo se restauró en una máquina limpia |

Cada etapa tiene su propio plan, que se escribe al llegar. El de la primera ya está: [La lista de mundos](planes/2026-12-15-etapa-1-lista-de-mundos.md). El de la segunda también: [Entrar y caminar](planes/2026-12-16-etapa-2-entrar-y-caminar.md).

## Cómo se sabe que juega igual
Funciones sueltas contra el C++ (solo la durabilidad son 32.768 casos), paquetes contra los capturados, la misma conversación contra los dos servidores, y jugando al cerrar cada etapa.

- Si la reconstrucción y el ejecutable original no coinciden, manda el ejecutable.
- **Si lo que hace el ejecutable es un error** (pierde datos, permite trampa, o contradice lo que le dice al jugador), se hace lo que quiso hacer y se anota.

## Riesgos

| Riesgo | Control |
|---|---|
| Es mucho: unas 80.000 líneas entre GameServer y MyDll | Cada etapa se puede usar; los eventos, de a uno |
| La referencia en C++ tiene errores | Comparar con el ejecutable y llevar una lista |
| El azar no se repite igual | Comparar función por función, anotando cada sorteo |
| Elegir mal dónde se enchufa un sistema | El punto se crea cuando un sistema real lo pide |
| Diseñar de más para otra season | Nada se agrega hasta que se necesite |
