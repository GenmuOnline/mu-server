# Hilos y reconexión: respuesta de Astra

2026-12-16, GPT-6.3 Astra en «max», a ciegas. Es una opinión, no una decisión. La consulta completa está al final.

---

## 1. Reparto del trabajo

**Elegiría A, preparando el código para incorporar D o B según lo que indiquen las mediciones.**

Un hilo modifica el estado del juego de cada `mu-world`. Red y base trabajan aparte. Mantendría la grilla y los avisos agrupados desde el principio.

| Opción | Mi criterio |
|---|---|
| A | La más sencilla para mantener, depurar y reproducir errores. |
| B | Útil cuando varios mapas cargados saturan juntos un hilo. No resuelve el asedio. |
| C | La descartaría. Complica garantizar operaciones que involucran varios jugadores e ítems. |
| D | Mi primera candidata si se satura un único mapa. Es compatible con A y B. |
| E | Agrega coordinación y hace esperar a todos por el mapa más lento. Poco atractiva para MU. |

Con 3000 jugadores distribuidos, cuatro hilos consumieron más CPU total sin mejorar la respuesta. Con 3000 juntos, un hilo llegó al 96% **solamente caminando**. Esto último merece más atención.

### Qué respetar desde el primer día

- **Tipos.** `MapId`, `PlayerId`, `ItemId`, `SessionId` distintos. Referencias entre mapas mediante identificadores.
- **Propiedad.** Cada mapa administra su estado. Grupo, gremio y comunicación privada tienen un responsable definido. Nada de tablas globales modificables desde cualquier parte.
- **Interfaz.** Algo como `map.step(tiempo, comandos) -> eventos`. Hoy puede ser una llamada directa. Mañana puede cruzar una cola.
- **Orden.** Secuencia por conexión, orden definido de aplicación dentro del mapa y transferencias donde nunca dos mapas controlen al mismo personaje.
- **Azar y reloj.** Generador independiente por mapa, semilla registrable y reloj monotónico suministrado por el motor. Hora civil aparte para eventos programados.
- **Lua.** Reglas versionadas, sin estado mutable compartido entre mapas. Recarga entre vueltas, sin cambiar las reglas a mitad de una operación.
- **Red y base.** Colas acotadas, sin esperas dentro de la simulación. Conservar el orden de salida y cifrado por conexión.

No implementaría todavía los trabajadores paralelos ni las copias del mundo.

### Cuándo cambiar

Propongo estos valores iniciales, sujetos a definir la experiencia buscada.

| Medición | Umbral para investigar |
|---|---|
| Respuesta del servidor, p99 | Más de 50 ms |
| CPU del hilo de simulación | Más del 75% sostenido |
| Cola de comandos | Crece durante 10 segundos |
| Expulsiones por sobrecarga | Cualquiera |

Haría cinco corridas de diez minutos por escenario, con clientes en otra máquina, combate, monstruos, Lua, cifrado y persistencia reales. Mediría también tiempo por mapa y por actividad.

- Si saturan varios mapas, probaría **B**.
- Si satura uno y domina la visibilidad o preparación de mensajes, probaría **D**.
- Si domina el combate secuencial, primero optimizaría sus algoritmos.

**Los valores de fábrica de otros servidores demuestran que hay varias soluciones practicables.** No permiten comparar rendimiento. Tampoco contar tipos de mensajes seguros indica cuánto trabajo representan.

## 2. Reconexión y doble ingreso

**Primero resolvería la recuperación del personaje en el servidor. Después decidiría si vale la pena automatizar el reingreso.**

Según el ejecutable que describís, el cliente original no puede iniciar por sí mismo la reconexión después del corte. `B1` sirve para una transferencia iniciada mientras todavía hay comunicación. Falta comprobarlo jugando con la DLL real.

### Alternativas

| Alternativa | Ganancia | Costo y riesgo |
|---|---|---|
| Servidor y reingreso manual | Recupera el personaje sin modificar el cliente | Bajo. Hay que volver a entrar. |
| Lanzador | Facilita cerrar y relanzar | Bajo. Por sí solo no recupera la conexión. Evitar guardar contraseñas. |
| Intermediario local y extremo remoto | Podría ocultar cortes breves conservando las conexiones de ambos extremos | Alto. Hay que controlar retrasos, mensajes pendientes y compatibilidad con el antitrampas. |
| DLL propia o colaboración con el proveedor | Podría automatizar la recuperación | Alto mantenimiento y riesgo de manipulación o incompatibilidad. |
| Cliente propio | Control completo | Costo enorme y contradice la preferencia del proyecto. |

Las posibilidades del intermediario y la DLL son **hipótesis técnicas pendientes de prueba**.

### Cómo lo implementaría

1. Ante un cierre confirmado, separar inmediatamente la conexión del personaje.
2. Ante otro ingreso autenticado y una conexión aparentemente viva, probaría `0x71` dos veces, con tres segundos por intento. Ajustaría esos tiempos midiendo falsos positivos.
3. Si la anterior no responde, permitiría recuperar el personaje existente, reenviando su estado actual.
4. Si responde, **gana la anterior**. Avisaría del intento y rechazaría la nueva. Una contraseña correcta no justifica expulsar a quien está jugando. Dejaría una vía independiente de recuperación de cuenta.

La prioridad entre sesiones es una decisión del servicio, como explica [OWASP](https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html#simultaneous-session-logons).

### La protección fundamental contra duplicaciones

- Una única sesión autorizada por cuenta entre **todos** los `mu-world`, mediante una operación atómica en PostgreSQL.
- Una generación de sesión creciente. Los comandos, desconexiones y guardados atrasados de generaciones anteriores pierden autoridad.
- Comercio, baúl y premios con identificador de operación y transacción atómica. Un reintento no debe aplicar dos veces el mismo movimiento. [Referencia sobre reintentos seguros](https://aws.amazon.com/builders-library/making-retries-safe-with-idempotent-APIs/).
- Mientras exista el personaje en memoria, recuperarlo allí. Nunca cargar una segunda copia desde la base.

### Cuánto dejarlo en el mundo

Empezaría con **60 segundos desde la detección del corte**, sin obligarlo a esperar ese plazo para volver.

| Actividad | Durante la desconexión |
|---|---|
| Combate | Vulnerable, puede morir, sin ataques nuevos. |
| Comercio | Cancelar lo pendiente, respetar lo ya confirmado. |
| Baúl y tienda | Cerrar y bloquear nuevas operaciones. |
| Grupo | Reservar lugar. |
| Eventos | El tiempo sigue corriendo. Sin reiniciar participación ni premios. |
| Asedio | Vulnerable, sin capturar ni mantener objetivos activamente. |

Mediría cuánto tarda realmente el jugador en volver. Podría convenir separar el tiempo de permanencia física del tiempo de reserva del personaje.

## Qué condiciona la consulta

- «No crear nada hasta que se necesite» favorece A, razonablemente.
- «El cliente es muy endeble» atribuye una causa todavía sin demostrar.
- «Sistema de reintentos» presupone una solución antes de conocer la naturaleza de los cortes.

**Dos datos me harían cambiar de opinión:** el costo de un asedio realista y la distribución de duración y causas de las desconexiones. Si predominan microcortes de pocos segundos, investigaría antes el intermediario. Si predominan cierres del cliente, priorizaría el reingreso rápido.

---

<details><summary>La consulta, igual para Fable y Astra</summary>

Contestá en español, claro y corto. No edites archivos. No hace falta que coincidas con nada de lo que leas: si algo está mal planteado, falta un dato o falta una opción, decilo. El orden de las opciones es al azar y nadie eligió ninguna.

# El proyecto
Servidor nuevo de MU Online en Rust (tokio), para el cliente original 1.02i (Season 1), que no se puede modificar por dentro. PostgreSQL. Reglas en Lua que se recargan sin reiniciar. Lo mantiene una persona con ayuda de agentes. Cada subservidor (PvP, sin PvP, VIP…) es el mismo programa, `mu-world`, abierto aparte, todos sobre la misma base. Un mapa no se reparte entre programas. El asedio junta a los gremios de todos en un solo programa y un solo mapa. **No se sabe cuántos jugadores va a tener**, ni en qué máquina. Regla del dueño: no crear nada hasta que se necesite, pero que crecer después no obligue a rehacer.

# Pregunta 1: cómo reparte el trabajo cada `mu-world`

## Hechos de otros servidores (leídos en el código o la configuración)
- **AzerothCore y TrinityCore:** un hilo avanza el mundo. En cada vuelta reparte los mapas en un grupo de hilos y espera a que terminen todos antes de seguir. De fábrica, 1 hilo de mapas. Los mensajes marcados como seguros se atienden dentro del hilo de su mapa; los demás, en el hilo del mundo: en TrinityCore, 109 seguros y 656 no. Red y base, aparte.
- **AzerothCore, noviembre de 2026:** se propuso partir un continente en zonas que avanzan en paralelo, con una franja entre zonas que sigue en serie. Se cerró sin integrarse; una revisión automática marcó riesgo alto de caídas y datos corruptos.
- **CMaNGOS:** también por mapas. De fábrica, 3 hilos.
- **VMaNGOS:** además reparte trabajo dentro de un mismo mapa. De fábrica, hasta 4 hilos para actualizar objetos y 4 para calcular quién ve a quién, con esperas de 100 ms. Avanzar zonas del mismo mapa en paralelo existe, apagado de fábrica.
- **ToCloud9** (para AzerothCore): reparte mapas, o copias del mismo mapa, entre varios programas.
- **OpenMU** (el servidor libre de MU más conocido): cada jugador se atiende por separado, de forma asíncrona, con candados por objeto. No hay una vuelta única del mundo.
- **El servidor de MU del que se parte:** los mensajes se atienden en los hilos de red y los monstruos en otro, sobre una tabla global casi sin candados. Se vio al menos una falla por eso.

## Hechos de MU
- En esta versión hay unos 35 mapas, chicos (256 × 256 casillas), y la gente se junta en pocos.
- Lo que cruza mapas: grupo, gremio, mensajes privados, comercio no (tienen que estar cerca).

## Medición propia
Descartable: **solo caminar** (un paso cada 400 ms), sin monstruos, combate, Lua, cifrado ni base. Una corrida por caso. Servidor y clientes en la misma máquina de 8 núcleos. Todavía no se fijó qué tiempo de respuesta se busca.

| Caso | Respuesta, 99% | Uso del hilo del mundo |
|---|---|---|
| 800 jugadores en 1 mapa, 1 hilo, con grilla | 2,7 a 3,5 ms | 20% |
| 3000 en 20 mapas, 1 hilo | 3,9 ms | 30% |
| 3000 en 20 mapas, 4 hilos por grupo de mapas | 4,5 ms | 11% cada uno (44% entre todos) |
| 3000 en 1 mapa, 1 hilo, con grilla y avisos juntados | 19,5 a 20,8 ms | 73 a 96% |
| 3000 en 1 mapa, sin alguna de esas dos cosas | echó a casi todos | — |
| 5000 en 30 mapas, 1 hilo, con grilla y avisos juntados | 17,2 ms | 49% |

## Opciones
- **A.** Un hilo es dueño de todo el juego. Red y base, aparte, por mensajes.
- **B.** Un hilo dueño de cada grupo de mapas. Lo que cruza mapas va por mensajes.
- **C.** Cada jugador por separado, con candados.
- **D.** Un hilo que cambia el juego, y otros que calculan sobre una copia o en una fase de solo lectura (quién ve a quién, armar paquetes, cifrar).
- **E.** Como AzerothCore: vuelta única, los mapas en paralelo dentro de la vuelta, y se espera a todos.

## Qué te pido
1. ¿Cuál es el enfoque correcto para este caso, y **por qué**? ¿Cuál descartarías?
2. ¿Qué hay que respetar desde el primer día para poder pasar a otro sin rehacer? Sé concreto (tipos, límites entre piezas, orden de mensajes, azar, reloj, Lua).
3. ¿Qué medirías, con qué número, para decidir que hay que cambiar?
4. ¿Qué te enseña que VMaNGOS y CMaNGOS usen varios hilos de fábrica y AzerothCore y TrinityCore uno?

# Pregunta 2: cortes de conexión y doble ingreso
El dueño cuenta que el cliente es muy endeble: pierde la conexión seguido. Vio servidores con reconexión, rudimentaria en el cliente y sólida en el servidor. Quiere trabajar en un sistema de reintentos.

## Hechos del cliente 1.02i (leídos en el ejecutable; no se probaron jugando)
- Si se corta en el juego, **no se cierra**: sigue corriendo, sin conexión, con una ventana de aviso que vuelve a abrirse. En el login y en la selección de personajes, aceptar el aviso cierra el juego.
- No reintenta solo.
- Tiene una rutina que cierra la conexión, se conecta a otra dirección y se presenta con cuenta, personaje y un código de 16 bytes que le dio antes el servidor, sin pedir contraseña (paquetes `B1 00` y `B1 01`, hechos para el asedio). La dispara un mensaje del servidor, así que con la conexión ya cortada nadie la dispara.
- Al mensaje `0x71` del servidor contesta en el acto, en cualquier momento. Además manda una señal de vida cada 20 segundos.
- Cada conexión nueva reinicia los contadores del cifrado.
- La dirección del servidor sale del registro de Windows. El cliente rechaza exactamente `127.0.0.1`, no otras direcciones locales.
- Corre con una DLL antitrampas de terceros que traduce los mensajes. El dueño puede distribuir un lanzador o una DLL propia, pero prefiere el cliente original.

## Hechos de otros
- **AzerothCore:** si se corta, el personaje queda en el mundo 60 segundos, vulnerable, y se cancela el comercio. Si la cuenta vuelve a entrar con ese personaje, lo retoma donde estaba, sin cargarlo de la base. También se saltea la cola. Entre dos conexiones vivas, gana la nueva.
- **OpenMU:** rechaza la segunda conexión. Considera perdida una conexión si el cliente deja de avisar. Reserva el lugar en el grupo. Su propio cliente (no el original) reintenta solo.
- **Hoy:** se rechaza la segunda y se avisa a la primera. Una conexión muerta tarda 60 segundos en cerrarse, y mientras tanto no se puede volver.

## Qué te pido
1. Enumerá las formas de resolverlo, del lado del servidor y del lado del cliente (lanzador, DLL propia, un programa local entre el cliente y el servidor, otras), con qué se gana, qué cuesta y qué riesgo de trampas o de duplicar ítems tiene cada una. Marcá qué sabés y qué inferís.
2. ¿Qué harías primero, y qué dejarías para después?
3. ¿Cuánto tiempo dejarías el personaje en el mundo, y qué puede y qué no puede pasarle en ese rato (combate, comercio, baúl, eventos, asedio)?
4. Si llega otra conexión con la contraseña correcta mientras la vieja **responde**, ¿quién gana, y por qué?

# Al final
¿Alguna frase de esta consulta empuja hacia una respuesta? ¿Qué dato te haría cambiar de opinión?

</details>
