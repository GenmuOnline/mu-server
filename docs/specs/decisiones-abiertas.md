# Decisiones abiertas

2026-12-15, segunda versión. Hechos y opciones. El orden de las opciones no significa nada.

La primera versión la respondieron por separado [Fable](consultas/decisiones-fable.md) y [Astra](consultas/decisiones-astra.md), sin saber qué usa el borrador del diseño. Los dos marcaron frases inclinadas y opciones que faltaban: están corregidas acá. **Que coincidan no lo demuestra:** leyeron el mismo texto, con esas inclinaciones.

**El proyecto:** un servidor nuevo de MU Online en Rust, hecho a partir de lo recuperado del 1.02i. Lo mantiene una persona con ayuda de agentes. Cliente 1.02i original, PostgreSQL, reglas en Lua que se recargan sin reiniciar, y dos programas: `mu-login` (lista de mundos) y `mu-world` (el juego). Tiene que poder avanzar a seasons posteriores.

## Lo que solo sabe el usuario
1. **Cuántos jugadores a la vez se esperan.** Fable dice que sin ese dato no se cierran los puntos 1 a 4; Astra también lo pide.
2. **Si hay otra copia de la base con jugadores que se quieran conservar.** Decide el punto 3.
3. **Si alguien juega hoy en el servidor viejo.** Pesa en el punto 4.

## 1. Subservidores
**El usuario pidió tener subservidores, con y sin PvP, sin duplicar programas ni datos** (2026-12-15). Se interpreta que eso descarta un mundo sin divisiones, y también los mundos con personajes separados.

Cómo hacerlo está abierto, con cuatro opciones en [`subservidores.md`](subservidores.md): canales en un solo programa, canales en varios programas, PvP elegido por cada jugador, o PvP según el mapa.

Fable y Astra opinaron antes de este pedido, y habían elegido un solo mundo. **Fable** mencionó como opción faltante varios mundos en la lista dentro de un solo proceso, y **Astra**, varios canales con los mismos personajes.

**Entrada, VIP y cola** (2026-12-16): el usuario quiere que `mu-login` administre los servidores, y le gusta el VIP de OpenMU. Cómo, en [`entrada-y-vip.md`](entrada-y-vip.md). Fable y Astra no lo vieron.

## 2. Cómo se reparte el trabajo del mundo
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

## 4. El GameServer viejo y la base nueva
**Hechos**
- El GameServer habla por red con cuatro programas y nunca usa SQL. Los cuatro protocolos están documentados y hay reconstrucciones en C++.
- El plan de octubre proponía un servicio que los imitara y guardara en PostgreSQL. Su esquema está probado; el servicio no se escribió.
- El GameServer manda un comercio en dos mensajes separados, y no guarda al tirar, levantar, comprar ni mezclar.

| Opción | Se gana | Cuesta |
|---|---|---|
| A. Sin compartir nada | Todo el trabajo va al servidor nuevo | No hay partidas completas sobre la base nueva hasta las últimas etapas |
| B. Un servicio que imita a los cuatro | Partidas completas sobre PostgreSQL desde temprano | Escribir y comparar cuatro protocolos. El esquema se tiene que acomodar a cómo guarda el GameServer viejo |
| C. Solo las cuentas | El ingreso nuevo se prueba con el juego viejo | Imitar al JoinServer |
| D. Grabar partidas del viejo y repetir sus operaciones contra el nuevo | Prueba la base y el juego con casos reales, sin compartir nada | Grabar y traducir esas operaciones |

**Fable:** A. **Astra:** A. Los dos proponen sumarle D.

## 5. Dos ingresos con la misma cuenta
**Hechos**
- 1.02i y OpenMU rechazan al que llega y avisan al que está. AzerothCore y TrinityCore dejan entrar al nuevo y sacan al viejo.
- En el GameServer, una conexión que quedó muerta tarda 60 segundos en cerrarse (`user.cpp:9868-9905`). Mientras tanto, la cuenta figura conectada.
- Con la contraseña sola no se puede saber quién es el dueño.

| Opción | Se gana | Cuesta |
|---|---|---|
| A. Rechazar al que llega | Nadie corta una partida en curso desde afuera | Después de un corte hay que esperar |
| B. Entra el nuevo y sale el viejo | Se vuelve enseguida después de un corte | Cualquiera con la contraseña corta la partida en curso |
| C. Rechazar, pero antes comprobar si la conexión vieja responde | La partida en curso sigue, y después de un corte se espera poco | Encontrar un mensaje que el cliente 1.02i conteste siempre |

**Fable:** A, con un plazo corto. **Astra:** A, comprobando si la vieja responde. Es decir, los dos describen la C.

## 6. Los errores del 1.02i
**Hechos**
- El usuario dijo que es una recreación nueva, y que el comando oculto que borra tablas se saca.
- Algunos errores pierden datos o permiten trampas, otros traban algo (el calendario del asedio), y otros solo cambian números.
- Cada diferencia sale de la comparación con el original y se comprueba aparte.

| Opción | Se gana | Cuesta |
|---|---|---|
| A. Copiar todo y corregir después | La comparación cubre todo | Se construyen errores conocidos, y se vuelven a tocar |
| B. Corregir solo los que pierden datos o permiten trampas | Menos diferencias que la C, sin esos dos tipos de error | Decidir caso por caso |
| C. Corregir también los que traban una misión o un evento | Nada queda trabado | Más diferencias, caso por caso |
| D. Corregir todo lo que parezca un error | Ningún error conocido | Más diferencias con lo que el jugador conoce. No siempre se sabe qué quisieron hacer |
| E. Un interruptor por error, fiel o corregido | Se compara todo y se juega corregido | Escribir y probar dos comportamientos por error |

**Fable:** B. **Astra:** B, y pasaría a C si aparece un error que impide avanzar. Ya hay uno: el calendario del asedio.

## 7. Tres casos chicos

**Con qué nace el Dark Lord.** El DataServer es de octubre de 2003, anterior a esa clase: no la reconoce, anota un error y lo crea como Dark Knight, con 28-20-25-10, un hacha y mando 0. El GameServer respeta esos números al entrar, y calcula la vida como si partiera de 26-26-26-26.
- A. Como nace hoy. B. 26-26-26-26, lo que tiene cargado el GameServer. C. Los de una versión oficial, que hay que buscar.
- **Fable:** no elige. **Astra:** A.

**Borrar un personaje que está en un gremio.** Hoy se borra y su nombre queda en el gremio. El cliente 1.02i ya trae un aviso para este caso: lo muestra cuando el servidor contesta 0 (según MuRet, `CharacterDelete.h:31`). AzerothCore y TrinityCore rechazan solo al jefe; OpenMU, a cualquiera.
- A. Rechazar a cualquiera. B. Rechazar al maestro; el miembro sale del gremio. C. Permitirlo siempre.
- **Fable:** A. **Astra:** B.

**Se va el gremio líder de una alianza.** Hoy la alianza sigue sin líder. En OpenMU se disuelve.
- A. Como hoy. B. Se disuelve. C. Asciende otro. D. El líder no puede irse mientras queden otros.
- **Fable:** B. **Astra:** no elige; propone agregar la D.
