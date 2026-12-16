# Hilos y reconexión: respuesta de Fable

2026-12-16, a ciegas, con [la misma consulta que Astra](hilos-y-reconexion-astra.md). Es una opinión, no una decisión.

---

Leí solo `consulta.md`. No hice búsquedas ni consulté documentación de bibliotecas: todo sale de la consulta y de lo que ya sabía, y no afirmo nada específico de tokio ni de ninguna biblioteca de Lua. Marco **[C]** lo que tomo como comprobado (de la consulta o conocimiento firme) e **[I]** lo que infiero.

# Pregunta 1

**1. Enfoque.** Empezaría con **A**, pero escrita por dentro con los límites de B: cada mapa es una pieza cerrada y lo que cruza mapas va por mensajes. El primer escalón sería **D**, y recién después **E**.

- **Por qué A:** tu tabla dice que un hilo aguanta 3000 repartidos al 30% y 5000 al 49% [C, pero solo caminando]. Además ya repartís por programa: cada subservidor es otro `mu-world`.
- **Por qué D antes que E o B:** el único caso que se satura es 3000 en un solo mapa (73 a 96%), y repartir mapas entre hilos no lo toca [I]. El peor caso real es el asedio, que es justamente un solo mapa.
- **Parte de D que sale gratis desde el día uno:** armar y cifrar paquetes en la tarea de cada conexión, porque el cifrado ya es por conexión [I].
- **B contra E:** si hay que paralelizar mapas, prefiero E. La vuelta única con barrera mantiene el orden determinista, y lo que cruza mapas se aplica en la fase en serie. B suelta los relojes de cada grupo y complica el orden.
- **Descarto C:** candados por objeto dan interbloqueos y duplicaciones, no se pueden reproducir en pruebas y chocan con una sola VM de Lua. La falla del servidor de origen es de esa familia [C por la consulta]. Es lo peor para una persona con agentes.
- **Descarto zonas en paralelo dentro de un mapa:** con mapas de 256 × 256 no hay dónde cortar.

**Dato que falta:** el servidor original limita cuántos objetos ve cada jugador (unos 75) y cuántos jugadores entran por servidor (unos 1000) [de memoria, sin verificar ahora]. Ese tope de vista acota el costo cuadrático del mapa lleno mucho más que cualquier hilo. Con ese tope, 3000 en un mapa es un problema de diseño del asedio antes que de hilos.

**Reparo a la medición:** los dos casos con "avisos juntados" dan 17 a 20 ms con usos muy distintos (49% y 73 a 96%). Sospecho que ese número es la ventana de juntado y no la CPU [I]. Los 4 hilos dieron peor respuesta y más CPU total, pero es una corrida, con clientes en la misma máquina y sin carga real. No alcanza para decidir nada entre hilos.

**2. Qué respetar desde el día uno.**

- **Dueño único:** el estado del juego no se comparte entre hilos ni lleva candados. Red y base hablan solo por mensajes con tipo.
- **Sin esperas en la lógica:** el juego nunca espera a la base. La respuesta de la base vuelve como un mensaje más a la cola.
- **Mapa cerrado:** un tipo `Mapa` con sus entidades adentro, y referencias por identificador (con generación), nunca por puntero a otro mapa.
- **Alcance en la firma:** el manejador de mapa recibe solo su mapa; el global recibe el mundo. Es el "seguro / no seguro" de TrinityCore, pero forzado por el compilador.
- **Lo que cruza mapas** (grupo, gremio, privados): estado aparte. El mapa lo lee como copia y lo cambia con órdenes que se aplican en la fase en serie.
- **Salidas como datos:** la lógica no escribe en conexiones; deja eventos en una bandeja. Visibilidad, armado y cifrado van después, y eso es lo que habilita D.
- **Orden de mensajes:** cola por conexión en orden de llegada. Se vacían al empezar la vuelta en orden fijo (por identificador y secuencia), no por orden de llegada entre hilos.
- **Azar:** un generador por mapa y uno global, con semilla derivada. Nunca el generador del hilo.
- **Reloj:** la lógica recibe el tiempo de la vuelta y no pregunta la hora. Paso fijo.
- **Lua:** una VM por hilo dueño (hoy una). Los scripts no guardan estado en globales: el estado vive en Rust. La interfaz expone solo el mapa actual más órdenes para lo demás. La recarga ocurre en el borde de la vuelta.
- **Ítems:** número de serie único. Cada traspaso (comercio, baúl, suelo) lo hace un solo dueño en una sola transacción.
- **Prueba:** grabar entradas, semilla y reloj, y poder reproducir. Así sabés si un cambio de reparto alteró el juego.

**3. Qué medir.** El porcentaje de uso no sirve; mediría esto:

- **Duración de la vuelta** (99% y máximo), total, por mapa y por fase (entradas, lógica, monstruos, visibilidad, armado, envío).
- **Espera en cola**, de que llega un mensaje a que se atiende.
- **Umbral que propongo:** con una vuelta de 50 ms, planificar el cambio cuando el 99% pase de 25 ms sostenido en el pico real, y hacerlo antes de 40 ms. El jugador no debería esperar más de unos 100 ms en el 99% [I: el cliente da un paso cada 400 ms].
- **Qué cambio toca según el desglose:**
  - Un solo mapa se lleva más de la mitad de la vuelta: D, o un tope al mapa.
  - La carga está repartida: E.
  - Todo el subservidor está lleno: abrir otro subservidor.
- **Antes de decidir:** repetir con monstruos, combate, Lua y base, con los clientes en otra máquina, varias corridas, y un caso de asedio.

**4. Qué enseñan los valores de fábrica.** Todo esto es [I]; no conozco los motivos de cada proyecto.

- El valor de fábrica refleja cuánto confía cada proyecto en su código y a quién apunta, no cuánto hace falta.
- AzerothCore y TrinityCore dejan 1 hilo porque la mayoría de las instalaciones son chicas. Con 656 mensajes "no seguros" contra 109, gran parte del trabajo sigue en serie y el paralelismo rinde poco.
- VMaNGOS apunta a servidores con miles en un continente, y por eso pagó el paralelismo dentro del mapa. Las esperas de 100 ms y las opciones apagadas muestran lo que cuesta.
- Los cuatro conservan la vuelta única con barrera, y ninguno usa C.
- El corte por mapa es el límite probado; adentro del mapa solo entra quien ya midió que lo necesita.

# Pregunta 2

**Antes de todo, falta un dato: por qué se corta.** "El cliente es endeble" es una hipótesis. Si quien cierra es el servidor (tiempos, contadores de cifrado, antitrampas) o la DLL de terceros, un sistema de reintentos tapa el problema en vez de resolverlo. Registraría en cada corte quién cerró, cómo y cuál fue el último mensaje.

**1. Formas de resolverlo.**

Del lado del servidor:

- **a. Detectar rápido la conexión muerta.** Cuando llega un segundo ingreso, sondear la vieja con `0x71` y esperar 2 a 3 s; si no contesta, se la cierra y entra la nueva.
  - Gana: se va el "no puedo volver por 60 s".
  - Cuesta: poco.
  - Riesgo: casi nulo. Hay que verificar que la DLL antitrampas deje pasar el `0x71` [I].
- **b. Separar sesión de conexión.** El personaje queda en el mundo y, si la cuenta vuelve, lo retoma de memoria (como AzerothCore [C]).
  - Gana: no se pierde lugar ni posición, y desaparece el "desenchufo para no morir".
  - Cuesta: un estado nuevo, "sesión sin conexión".
  - Riesgo de duplicar: baja, porque no se recarga de la base mientras se guarda.
  - Condición: la unicidad de la cuenta tiene que valer entre todos los `mu-world`. Hace falta un registro común con dueño y número de época, para que un programa viejo no pueda guardar encima [I].
- **c. Reservas:** lugar en el grupo y en el evento. Barato y sin riesgo.
- **d. Código de reanudación:** de un solo uso, vida corta, atado a cuenta y personaje, válido solo si la sesión está "sin conexión". Solo sirve si del lado del cliente hay algo que lo presente.

Del lado del cliente:

- **e. Cliente original sin nada.** El jugador cierra, reabre y vuelve a entrar. Con a y b ya vuelve a su personaje. Costo cero.
- **f. Lanzador.** Puede relanzar el juego y poco más: no puede ingresar por el jugador sin tocar el cliente [I]. Gana poco y arriesga poco.
- **g. Programa local intermedio.** El cliente se conecta a una dirección local que no sea `127.0.0.1` [C por la consulta]. El programa sostiene esa conexión y rehace la del servidor con el código.
  - Gana: el cliente no se entera del corte.
  - Cuesta bastante:
    - El servidor tiene que retomar los contadores de cifrado en vez de reiniciarlos.
    - Hay que acordar qué mensajes se perdieron en el corte.
    - Hay que reenviar el estado (vista, vida, inventario).
  - Límite: solo cubre cortes de red, no los que cierra el propio cliente.
  - Riesgos: robo del código en la máquina, falsos positivos de antivirus, convivencia con la DLL de terceros. No agrega trampas que hoy no se puedan hacer [I].
- **h. DLL propia.** Engancha el corte y dispara la rutina `B1 00` / `B1 01` que el cliente ya tiene.
  - Gana: es la reconexión más limpia.
  - Cuesta: es la más cara y frágil. Pelea con la DLL antitrampas y va contra la preferencia del dueño.
  - Riesgo: el código de 16 bytes pasa a ser una credencial sin contraseña.
- **i. `B1` disparado por el servidor.** Sirve para pasar de subservidor o al asedio con la conexión viva, no para cortes [C por la consulta].

**2. Orden.**

- Primero: registrar las causas de los cortes; luego a, b con unicidad entre programas, y c. Todo eso es del servidor y funciona con el cliente original.
- Después, solo si los registros muestran cortes de red frecuentes: g con d.
- Al final, o nunca: h.

**3. Tiempo en el mundo.** Separaría el cuerpo de la reserva.

- **Cuerpo, fuera de zona segura:** 60 s configurable. Tiene que cubrir lo que tarda reabrir el cliente original y entrar, que no medí [I].
- **Cuerpo, en zona segura:** 0 a 10 s.
- **Reserva de grupo y evento:** 3 a 5 minutos.

Qué le pasa en ese rato:

| Tema | Regla |
|---|---|
| Combate | Recibe daño y muere con las penas normales; no ataca, no se mueve, no usa pociones solo |
| Comercio y duelo | Se cancelan en el acto y de forma atómica |
| Baúl, tienda, mezclas | Se cierran en el acto; lo que estaba a medias se deshace |
| Guardado | Se guarda al cortar y al salir; ningún otro programa puede cargar el personaje mientras tanto |
| Eventos | Sigue adentro hasta que vence el plazo; después sale con la regla normal y no reingresa |
| Asedio | Sigue presente y puede morir; se interrumpe cualquier acción sostenida (sello, palancas) y no puede iniciarla |

**4. Si la vieja responde, gana la vieja.** A la nueva se la rechaza con aviso, y a la vieja se le avisa del intento.

- Con el sondeo de a, el caso "fantasma" ya no existe. Lo que queda son dos personas con la misma contraseña.
- Ahí, echar a quien está jugando en medio de una pelea es peor que rechazar un ingreso, y evita que dos clientes se echen en ronda.
- Excepción: si la nueva trae el código de reanudación válido, gana la nueva, porque prueba que es la misma instalación.
- Para la cuenta robada, la salida es que cambiar la contraseña cierre todas las sesiones.
- Si se eligiera "gana la nueva", que sea como retoma del personaje en memoria, nunca como salida y recarga.

# Al final

**Frases que empujan:**

- "No crear nada hasta que se necesite" empuja hacia A.
- "Se vio al menos una falla por eso" empuja contra C.
- "Riesgo alto de caídas y datos corruptos" empuja contra paralelizar dentro del mapa.
- La fila de 4 hilos, peor que la de 1, empuja hacia A con una sola corrida.
- "Rudimentaria en el cliente y sólida en el servidor" y "prefiere el cliente original" empujan hacia resolverlo en el servidor.
- "El cliente es muy endeble" da por sabida la causa de los cortes.

**Datos que me harían cambiar:**

- Cuántos jugadores reales habrá en un solo mapa (asedio) y la duración de la vuelta con monstruos, combate y Lua. Si un mapa solo no entra en la vuelta, D pasa a ser del día uno.
- La causa medida de los cortes. Si son del servidor o de la DLL, la reconexión no es la prioridad.
- Si la DLL antitrampas bloquea el `0x71` o un intermedio local.
- Cuánto tarda de verdad reabrir el cliente y entrar, porque fija el plazo del cuerpo.

**Lo que vi del proyecto y pudo inclinarme:** en mi contexto apareció el índice de memorias (no abrí ninguna). Una línea dice "Meta: servidor en Rust … arquitectura D, nada de más; subservidores sin duplicar". No sé si esa "D" es la opción D de esta consulta, pero pudo inclinarme hacia D y hacia "lo mínimo". También vi que el proyecto parte de un GameServer decompilado, con una rama integrada y compilada. Mi recomendación la armé con la tabla de la consulta, pero el sesgo no lo puedo descartar.
