# Decisiones abiertas

2026-12-15, segunda versión. Hechos y opciones. El orden de las opciones no significa nada.

La primera versión la respondieron por separado [Fable](consultas/decisiones-fable.md) y [Astra](consultas/decisiones-astra.md), sin saber qué usa el borrador del diseño. Los dos marcaron frases inclinadas y opciones que faltaban: están corregidas acá. **Que coincidan no lo demuestra:** leyeron el mismo texto, con esas inclinaciones.

**El proyecto:** un servidor nuevo de MU Online en Rust, hecho a partir de lo recuperado del 1.02i. Lo mantiene una persona con ayuda de agentes. Cliente 1.02i original, PostgreSQL, reglas en Lua que se recargan sin reiniciar, y dos programas: `mu-login` (lista de mundos) y `mu-world` (el juego). Tiene que poder avanzar a seasons posteriores.

## Lo que solo sabe el usuario
1. **Cuántos jugadores a la vez se esperan.** Fable dice que sin ese dato no se cierran los puntos 1 a 4; Astra también lo pide.
2. **Si hay otra copia de la base con jugadores que se quieran conservar.** Decide el punto 3.
3. **Si alguien juega hoy en el servidor viejo.** Pesa en el punto 4.

## 1. Subservidores: decidido
**El usuario (2026-12-16):** se reinicia uno sin desconectar a los de los otros. Cada subservidor es el mismo `mu-world` abierto aparte, sobre la misma base. Queda en [`subservidores.md`](subservidores.md), con lo que falta.

**Entrada y VIP, decididos por el usuario** (2026-12-16): como OpenMU por ahora. En [`entrada-y-vip.md`](entrada-y-vip.md).

## 2. Cómo se reparte el trabajo: falta confirmar
**Fable y Astra, a ciegas y con los datos de WoW (2026-12-16): un hilo dueño del juego en cada `mu-world`.** Los dos descartan atender a cada jugador por separado con candados. Los dos dicen que, si el asedio lo llena, lo primero es que otros hilos hagan los cálculos (quién ve a quién, armar y cifrar paquetes), porque repartir mapas no alivia un mapa solo. Difieren en qué hacer si se llenan varios mapas: Astra, un hilo por grupo de mapas; Fable, los mapas en paralelo dentro de cada vuelta, como AzerothCore. Respuestas: [Fable](consultas/hilos-y-reconexion-fable.md), [Astra](consultas/hilos-y-reconexion-astra.md).

**Los de WoW:** AzerothCore y TrinityCore, una vuelta con los mapas en paralelo y 1 hilo de fábrica; CMaNGOS, igual con 3; VMaNGOS reparte también adentro de un mapa, con 4.

**Hechos**
- Prueba propia, descartable: **solo caminar**, sin monstruos, combate, Lua, cifrado ni base; una corrida por caso; servidor y clientes en la misma máquina de 8 núcleos.
- 3000 jugadores en 20 mapas. Con un hilo: 99% de las respuestas en 3,9 ms, hilo al 30%. Con cuatro: 4,5 ms, cada hilo al 11%, 44% entre todos.
- 3000 en un solo mapa, con un hilo: 20 ms, entre 73 y 96% ocupado. Repartir por mapas no cambia este caso.
- AzerothCore y TrinityCore saben repartir mapas en varios hilos; vienen configurados con uno. OpenMU atiende a cada jugador por separado, con candados.

| Opción | Se gana | Cuesta |
|---|---|---|
| A. Un hilo para todo el mundo | Sin candados. Si se controlan el reloj, el azar y el orden de llegada, una partida se puede repetir igual | El techo es un núcleo. Un cálculo lento frena a todos los mapas |
| B. Un hilo por grupo de mapas | Cada hilo carga menos. Un mapa lento frena solo a su grupo | Más trabajo en total. Lo que cruza mapas va por mensajes entre hilos |
| C. Cada jugador por separado, con candados | Usa todos los núcleos, también en un mapa lleno | Trabas y carreras, difíciles de repetir en una prueba |
| D. Un hilo que cambia el mundo, y otros que calculan | Alivia también un mapa lleno: armar paquetes, ver quién ve a quién | Separar qué se puede calcular afuera, y trabajar sobre una copia de los datos |

**Fable:** A, con el estado guardado por mapa para poder pasar a B. **Astra:** A, como punto de partida. Los dos cambiarían si una prueba con monstruos y combate no cumple el tiempo buscado, que **todavía no está fijado**.

## 3. Los datos del servidor de hoy
**Hechos**
- La copia del 2026-10-16 tiene 1 cuenta, 2 personajes, 1 baúl, 2 baúles extra y ningún gremio.
- También tiene 1720 filas de estado de conexión y 543 de amigos, sin sus cuentas.

| Opción | Se gana | Cuesta |
|---|---|---|
| A. Empezar vacío | No hay importador que escribir ni probar | No se conserva nada. El esquema no se prueba con datos reales |
| B. Importar una vez, al final | Se conservan | Los datos raros aparecen al final |
| C. Importar una copia en cada etapa | El esquema se prueba temprano con datos reales | Mantener el importador en cada etapa |
| D. Un ensayo temprano y la importación definitiva al final | Se prueba temprano, sin mantenerlo en cada etapa | Lo que cambie entre los dos puede traer sorpresas |
| E. Usar la copia solo para probar el esquema | Se prueba temprano, sin comprometerse a conservar | Escribir una parte del importador |

**Fable y Astra:** no eligen; falta el dato del usuario.

## 4. El GameServer viejo: decidido
**El usuario (2026-12-16): no se usa, se reemplaza.** No comparte la base nueva ni se usa en la etapa 1.

## 5. Cortes y doble ingreso
El usuario quiere un sistema de reintentos, sólido en el servidor. Propuesta en [`reconexion.md`](reconexion.md).

## 6. Los errores del 1.02i
La lista completa, para decidir, en [`errores-del-1.02i.md`](errores-del-1.02i.md).
