# Respuesta de Fable a las decisiones abiertas

2026-12-15. Consulta a ciegas: recibió solo [`decisiones-abiertas.md`](../decisiones-abiertas.md), sin saber qué opción usa el borrador del diseño. Avisó que en su contexto vio títulos de memorias del proyecto, sin abrirlas, y que uno pudo inclinarlo en los puntos 4 y 6.

| Decisión | Elige | El argumento más fuerte en contra | Cambiaría con |
|---|---|---|---|
| 1. Mundos | A, uno | Pasar después a varios obliga a tocar todo lo del personaje, o a sincronizar gremios y castillo | Una meta de jugadores que no entre en un proceso, o reglas distintas por mundo |
| 2. Trabajo del mundo | A, un hilo, con el estado por mapa para poder pasar a B | Solo se midió caminar, y con 3000 en un mapa ya está casi lleno | Una medición con monstruos y combate |
| 3. Datos de hoy | **No elige: falta saber si hay otra copia.** Sin ella, A; con ella, C | Sin datos reales, el esquema nunca ve casos raros | |
| 4. GameServer viejo | A, sin compartir | El esquema se prueba con partidas reales recién al final | Jugadores activos durante el desarrollo |
| 5. Doble ingreso | A, rechazar al que llega, con un plazo corto para la conexión muerta | Si el ladrón entró primero, el dueño queda afuera | Que el plazo no se pueda acortar |
| 6. Errores | B, los que pierden datos o permiten trampas | La comparación deja de ser total | Una lista tan larga que impida comparar |
| 7. Dark Lord | **No elige: faltan datos** | | |
| 7. Borrar con gremio | A, rechazar a cualquiera | Molesta al miembro común | Que el cliente no tenga cómo explicarlo |
| 7. Se va el líder | B, se disuelve | Uno solo destruye la alianza de los demás | Que el asedio dependa de la alianza |

## Qué marcó como inclinado
- Punto 2: «más margen» omitía que la respuesta empeoró (4,5 ms contra 3,9) y que el uso total subió del 30 al 44%.
- Punto 3: «en algún momento tuvo muchos más» es una deducción puesta entre los hechos.
- Punto 4: «que después se tira», repetido, empuja a la A; «plan del usuario» y «ya probado», a la B.
- Punto 5: parecerse a hoy figuraba como ganancia.
- Punto 6, el más inclinado: la B ganaba las dos cosas, y la C recibía una opinión.
- Encabezado: «no se construye nada hasta que haga falta» favorece a la A en los puntos 1 a 4.

## Qué dijo que falta
- **Cuántos jugadores a la vez se esperan, y si hoy juega alguien.** Sin eso no se cierran los puntos 1 a 4.
- 1: varios mundos en la lista, dentro de un solo proceso.
- 2: un hilo para la simulación, y otros para armar paquetes y calcular quién ve a quién.
- 3: usar la copia solo para probar el esquema, sin comprometerse a conservarla.
- 4: grabar el tráfico del servidor viejo y repetirlo contra el nuevo.
- 5: rechazar al que llega, pero preguntarle a la conexión vieja si sigue viva.
- 6: un interruptor por error, fiel o corregido.
- 7: no dejar ir al gremio líder mientras la alianza tenga otros.
