# Cómo lo resolvieron otros: OpenMU y los emuladores de WoW

Estudio del 2026-12-15, leído en el código. Versiones: OpenMU `7dd03ea` (C#, MIT), AzerothCore `557c5d4` y TrinityCore `e9ad13b` (C++, GPL-2.0),
Eluna (Lua para esos emuladores, GPL-3.0). De los GPL se toman ideas, nunca código. `ac/` es AzerothCore, `tc/` TrinityCore, `om/` OpenMU.

## 1. Concurrencia

**Nuestro problema.** Los paquetes se procesan en los hilos de red: `giocp.cpp:488,554,604` llama a `ProtocolCore` desde los trabajadores de IOCP. A la vez, el
hilo de la ventana mueve monstruos y eventos con `WM_TIMER`, la agenda de MyDll tiene su hilo, y el receptor de CustomDB otro. Todos leen y escriben la misma
tabla global `gObj`, casi sin candados. No es teórico: el registro de la ventana lo escribían varios hilos a la vez y un byte fuera de lugar la dejó en blanco.

**WoW: un ciclo del mundo, y mapas en paralelo.**
- Un solo hilo avanza el mundo: `WorldUpdateLoop` mide cuánto pasó y llama a `sWorld->Update(diff)` (`ac/src/server/apps/worldserver/Main.cpp:586`).
- La red no toca el juego. Cada sesión encola sus paquetes (`WorldSession::QueuePacket`) y el mundo los saca en su turno (`WorldSession::Update`), con un tope
  de 150 por vuelta y protección contra abuso.
- Cada paquete declara en una tabla en qué estado vale y quién puede procesarlo: `PROCESS_THREADUNSAFE` en el ciclo del mundo, `PROCESS_THREADSAFE` dentro del
  mapa (`ac/.../Protocol/Opcodes.h:1366`, `Opcodes.cpp:132`).
- Los mapas se reparten entre hilos y **al final de cada vuelta se espera a todos** (`ac/.../Maps/MapUpdater.cpp`, `MapMgr::Update`). Dos mapas nunca comparten un jugador.
- Un vigilante corta el proceso si el ciclo se queda pegado más de `MaxCoreStuckTime` (60 s): mejor reiniciar que quedar colgado.

**OpenMU: tareas asíncronas y candados finos.** Cada monstruo tiene su propio temporizador (`om/src/GameLogic/NPC/BasicMonsterIntelligence.cs:17`) y cada conexión su
tarea. Los datos compartidos se protegen con candados y colecciones concurrentes. Es más natural en C#, pero obliga a reglas escritas para no trabarse: no tomar el
candado de otro jugador (`PlayerPersistence.cs:24`) y, en un comercio, tomar los dos siempre en el mismo orden (`TradeSession.cs:551`).

**Qué aprendemos.** El modelo de WoW es el que se puede razonar y probar: dentro de un mapa todo pasa en orden. En Rust encaja mejor todavía: cada mapa es **dueño** de sus
objetos y los demás le mandan mensajes. El compilador impide tocarlos desde otro hilo.

## 2. Red y paquetes

| | Cómo lo hace | Referencia |
|---|---|---|
| Nosotros | `struct` leído directo del búfer; un `switch` con más de 70 casos | `protocol.cpp`, `ProtocolCoreBody` |
| WoW | Tabla de opcodes con estado, lugar y manejador; envío por cola sin candados, y se corta al cliente que no la vacía | `Opcodes.cpp`, `WorldSocket.cpp:569` |
| OpenMU | Los paquetes se definen en XML y de ahí se **generan** el código, la documentación y las pruebas | `om/src/Network/Packets/*.xml`, `*.xslt` |
| OpenMU | La lógica llama a una interfaz («mostrar ítem»); qué bytes salen depende de la versión del cliente | `IViewPlugIn`, `om/src/GameServer/RemoteView` |

La última idea nos sirve mucho: separa las reglas del protocolo 1.02 y deja lugar a otros clientes.

## 3. Arquitectura del juego

- **El mapa avisa solo a quien puede ver.** El original compara todos contra todos. OpenMU divide el mapa de 256×256 en celdas de 8×8 y cada jugador se suscribe a las
  cercanas (`om/docs/GameMap.md`); su autor lo hizo por el lag del asedio con mil jugadores. WoW usa la misma idea con grillas.
- **No hay que crear otro `gObj`.** La clase `Player` de OpenMU llegó a 3.098 líneas y la están partiendo (`om/docs/PlayerRefactoringPlan.md`). Su regla sirve tal cual:
  *política → plugin, mecanismo → componente, función pura → función suelta*.
- **Un comercio es un objeto con fases**, no dos jugadores con banderas (`TradeSession.cs`). Evita los duplicados de ítems.

## 4. Configuración y scripts en caliente

| Nivel | WoW | OpenMU |
|---|---|---|
| Datos | Tablas en la base y comandos `.reload` | Configuración en la base, editable desde un panel web |
| Scripts | Lua con **Eluna** y `.reload eluna` | Plugins en C# que se compilan al arrancar |
| Código | TrinityCore vigila los fuentes, recompila y cambia la biblioteca (`ScriptReloadMgr`) | — |

Detalles de Eluna que hay que copiar como idea:
- **Un intérprete de Lua por mapa** (`LuaEngine.h:187`, `boundMap`), porque Lua no admite dos hilos a la vez. Los scripts se compilan una sola vez y se reparten (`ElunaLoader.cpp`).
- Un script no puede guardar un jugador: la referencia se anula al terminar el gancho. Guarda su identificador y lo vuelve a pedir.
- Su propia documentación limita `.reload` al desarrollo: los jugadores ya conectados no vuelven a pasar por el gancho de entrada. **Recargar es fácil; lo difícil es decidir qué pasa con lo que ya está en marcha.**

En Rust la opción natural es `mlua`: admite Luau con entorno de solo lectura, límite de memoria e interrupción de scripts lentos. Compartir un intérprete entre hilos cuesta entre 10 y 20 %,
según su documentación; uno por mapa lo evita.

## 5. Datos

- WoW separa **cuentas, personajes y mundo** en tres bases, y el ciclo del juego nunca espera a la base: consultas asíncronas y transacciones (`DatabaseWorkerPool.h`). Si alguien consulta de
  forma bloqueante desde el ciclo, el servidor avisa (`WarnAboutSyncQueries`).
- Guardar un personaje es **una transacción** con confirmación (`WorldSession.cpp:1861`). El nuestro manda un bloque de 760 bytes sin confirmar: así se guardaron los ítems rotos.
- OpenMU serializa por jugador el guardado con los cambios (`PlayerPersistence.cs`), para no guardar algo a medias.

## 6. Infraestructura

- Los dos se levantan con Docker Compose: base, migraciones y servidores, con comprobaciones de salud y orden de arranque (`ac/docker-compose.yml`, `om/deploy/`).
- AzerothCore usa pocos procesos: autenticación y mundo. OpenMU recomienda **todo en un proceso** y deja la versión distribuida (Dapr, Kubernetes) como experimental. La lección es clara: separar en
  módulos desde el principio, y en procesos solo cuando haga falta.
- Los dos miden: cuánto tarda cada vuelta, cada mapa y cada paquete (`METRIC_TIMER`, `ConnectionMeter`).
