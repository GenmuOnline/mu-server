# Respuesta de Astra a las decisiones abiertas

2026-12-15. Consulta a ciegas: recibió solo la primera versión de [`decisiones-abiertas.md`](../decisiones-abiertas.md), sin acceso a nada más y sin saber qué opción usa el borrador del diseño. Texto completo.

## 1. Qué elegiría

### 1. Cuántos mundos

**A. Un mundo.** Hoy alcanza con uno y lo mantiene una sola persona. Poder avanzar de season tampoco exige tener varias funcionando al mismo tiempo.

- **En contra:** si después hacen falta mundos con personajes separados, adaptar los datos existentes puede ser caro.
- **Cambiaría si** se confirma que van a convivir seasons con economías independientes (B) o que los jugadores necesitan cambiar de mundo conservando sus personajes (C).

### 2. Cómo se reparte el trabajo

**A. Un hilo para la simulación del mundo**, como punto de partida. La prueba alcanza para justificar empezar así. Todavía desconocemos la capacidad real.

- **En contra:** con 3000 jugadores juntos, caminar solo ya ocupa hasta el 96% del hilo. Queda poco margen.
- **Cambiaría si** pruebas repetidas con monstruos, combate y Lua muestran que A incumple el tiempo de respuesta buscado y B lo cumple. Si el problema está en un solo mapa, investigaría cómo repartir trabajo dentro de ese mapa.

### 3. Los datos actuales

**Faltan datos para elegir.** Hay que saber qué personajes se quieren conservar y qué copias existen.

- **En contra de esperar:** se puede diseñar un esquema incompatible con datos que después resulte obligatorio conservar.
- **Qué decidiría la elección:** si se quiere empezar de cero, A. Si hay pocos datos conocidos y fáciles de convertir, B. Si aparece una base grande con años de excepciones, C.

### 4. El GameServer viejo y la base nueva

**A. Sin compartir nada.** Probaría las operaciones de la base nueva desde temprano, independientemente del servidor viejo.

- **En contra:** se pierde la oportunidad de probar el esquema con partidas completas mientras todavía es barato modificarlo.
- **Cambiaría si** hay que retirar la base vieja antes de que `mu-world` esté listo. En ese caso elegiría B.

### 5. Dos ingresos con la misma cuenta

**A. Rechazar al que llega y avisar al que está.** Priorizaría la continuidad de la partida activa. Con la contraseña sola es imposible distinguir al dueño.

- **En contra:** un corte puede dejar afuera al jugador justo cuando más necesita volver, por ejemplo durante un evento.
- **Cambiaría si** los registros muestran bloqueos frecuentes y prolongados después de cortes, incluso ajustando el plazo de desconexión. Consideraría B.

### 6. Los errores del 1.02i

**B. Corregir pérdidas y trampas, conservar las demás diferencias conocidas.** Sacaría también el comando destructivo, como ya se decidió.

- **En contra:** un error puede impedir completar una misión o perjudicar gravemente a una clase sin perder datos ni facilitar trampas.
- **Cambiaría si** aparecen casos así. Ampliaría el criterio de B para incluir errores que impiden progresar, con una prueba para cada corrección.

### 7. Los tres casos chicos

**Dark Lord — A. 28-20-25-10.** Es el comportamiento de creación que está comprobado.

- **En contra:** el GameServer podría reemplazar esos valores al entrar.
- **Cambiaría si** una prueba del original muestra que el personaje efectivamente empieza a jugar con 26-26-26-26.

**Borrar un personaje de un gremio — B. Rechazar al maestro y retirar al miembro.** Evita dejar nombres sin personaje y conserva el gremio.

- **En contra:** borrar podría permitir saltarse condiciones o consecuencias de abandonar el gremio.
- **Cambiaría a A si** existen esas condiciones y el borrado no puede respetarlas.

**Salida del gremio líder — Faltan datos.** Desconocemos qué puede seguir haciendo una alianza sin líder.

- **En contra de esperar:** se puede terminar conservando una alianza que nadie puede administrar.
- **Qué decidiría la elección:** si sigue plenamente operativa, A. Si queda bloqueada y existe una regla de sucesión aceptada, C. Elegiría B si la continuidad depende necesariamente del fundador y no hay sucesión.

## 2. Cómo está escrita la comparación

Estas frases favorecen determinadas opciones. Eso no demuestra que haya una intención de orientar la respuesta.

| Decisión | Texto que inclina la comparación |
|---|---|
| 1 | «Nada que sincronizar» favorece A mediante una afirmación absoluta. «Como en el MU original» favorece C por fidelidad. |
| 2 | «Mismo resultado con las mismas entradas» favorece A. Un hilo solo tampoco garantiza controlar el reloj, el azar y el orden de llegada. |
| 2 | «11% por hilo en lugar de 30%» favorece B. Omite en esa comparación que cuatro hilos suman aproximadamente 44% de un núcleo y que la demora medida aumentó. |
| 3 | «Se pierden los personajes de hoy» perjudica A. La copia de octubre no demuestra qué personajes existen hoy. |
| 4 | «Cuatro protocolos que después se tiran» perjudica B. Da por hecho que todo ese trabajo será descartable. |
| 5 | «El dueño recupera su cuenta» favorece B. También podría entrar quien consiguió la contraseña. |
| 6 | «Seguro desde el principio, y se juega como hoy» favorece mucho a B. Promete dos resultados que todavía hay que comprobar. |
| 6 | «El comportamiento que se quiso tener» favorece C. Desconocemos la intención de los autores originales. |

## 3. Qué falta entre los hechos y las opciones

| Decisión | Lo que agregaría |
|---|---|
| 1 | La población simultánea esperada y una opción intermedia de varios canales que comparten personajes dentro de un mismo reino. |
| 2 | Un objetivo de demora aceptable, pruebas completas y la opción de mantener un hilo que modifica el mundo mientras otros hacen cálculos independientes. |
| 3 | Una importación de ensayo temprana y otra definitiva al final, sin mantener el importador en cada etapa. |
| 4 | Probar la base reproduciendo operaciones obtenidas de partidas viejas, sin imitar los cuatro servicios completos. |
| 5 | Comprobar si la conexión anterior sigue respondiendo antes de resolver el segundo ingreso. |
| 6 | Una lista de diferencias deliberadas respecto del original, cada una con su motivo y su prueba. |
| Dark Lord | Los valores observados al crear, entrar por primera vez y volver a entrar. |
| Borrado | Qué ocurre con las obligaciones del miembro y si se puede reutilizar inmediatamente su nombre. |
| Alianza | Impedir la salida voluntaria del líder hasta que transfiera el liderazgo o confirme la disolución. |
