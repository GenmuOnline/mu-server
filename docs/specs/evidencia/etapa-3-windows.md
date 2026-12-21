# Etapa 3 · Verificación con clientes originales en Windows

**Estado: pendiente con dos clientes originales en Windows.** Esta guía está preparada para que el operador ejecute la verificación con dos clientes originales en Windows. No se ha ejecutado este procedimiento completo. El 2026-12-21 el operador hizo un [ensayo parcial del baúl](etapa-3.md#zen-del-baúl-81) con un cliente original y se cotejaron siete recibos; el recorrido de esta guía sigue pendiente. Las observaciones de MuRet, las capturas y reconstrucciones de protocolo, y las observaciones de los clientes originales se anotan en columnas separadas.

La guía cubre la [tarea 19](../planes/2026-12-17-etapa-3-items-y-guardado.md#19-comprobar-con-dos-clientes-originales). Consultá la [guía de etapa 2 para Windows](etapa-2-windows.md) para preparar el entorno, cuentas descartables, red privada y respaldo/restauración de `ConnectIp`. Reutilizá ese procedimiento solo después de adaptarlo a una copia aislada de esta revisión; no repitas ni publiques datos de cuentas reales.

## Disponibilidad previa

Las dependencias se anotan por capacidad, según la [planificación de etapa 3](../planes/2026-12-17-etapa-3-items-y-guardado.md): tareas 11–12 para equipo inicial, movimiento y apariencia; tarea 13 para tirar/levantar objetos del piso; tarea 14 para NPC, apertura y alcance de tienda/baúl; tarea 15 para compra/venta; tarea 16 para transferencias del baúl; tarea 17 para comercio entre jugadores; tarea 18 para medición y recuperación/carga. Antes de probar, anotá para cada tarea si hay un binario y configuración de laboratorio utilizables y, para tienda/baúl, si sus NPC están configurados y accesibles en el mapa elegido. Si una capacidad falta, marcá sus casos como **bloqueados por disponibilidad**; no los conviertas en aprobados basándote en lectura de código o pruebas automáticas.

Usá un laboratorio privado y descartable con base de datos aislada y cuentas/personajes de prueba. Conservá intactos las bases, configuración, activos y cuentas de producción. No cambies la configuración de un cliente instalado: trabajá en copias de laboratorio. Antes de redirigirlas, guardá su configuración completa y el valor de `ConnectIp` para restaurarlo con certeza. Si no podés verificar la restauración, no inicies la prueba. Para el procedimiento de red y Docker, seguí la [guía de etapa 2](etapa-2-windows.md) y sustituí su nombre de proyecto por uno exclusivo de esta corrida.

### Datos de prueba y consulta de solo lectura

En el mundo de prueba, usá `[world].generation` para indicar una copia descartable de `generations/season-1`, y `[world].content_settings` para indicar el archivo TOML de ajustes. Ambas rutas son relativas al archivo de configuración de `mu-world`. En el catálogo de ejemplo, Lorencia es el mapa 0: tienda en `(116, 141)` y baúl en `(147, 145)`. Noria es el mapa 3: tienda en `(173, 125)` y baúl en `(172, 96)`. El alcance de interacción configurado es un cuadrado inclusivo de 5 celdas por eje; ubicá el personaje dentro de ese límite y en el mismo mapa. Confirmá que la generación y el binario del laboratorio cargaron ese catálogo antes de depender de esos NPC. La generación de ejemplo da al Dark Knight 28 de fuerza y 20 de agilidad. La Kris normal requiere 26 de cada atributo; la Excelente requiere 56 de cada uno. Por eso el Dark Knight predeterminado no puede equipar ninguna de las dos. En la copia de la generación, cambiá únicamente `strength` y `agility` del bloque `dark_knight` en `content/classes.toml` a 56. No edites la generación compartida ni los archivos del operador. El ajuste de fuerza/agilidad pertenece a la generación; `starter_grant` solo entrega objetos y no cambia atributos.

En el archivo de ajustes indicado por `content_settings`, agregá el bloque siguiente y, después de que el mundo cargue ambos archivos, creá dos cuentas nuevas y un Dark Knight en cada una. Cada personaje recibe su Small Axe inicial, seis Kris normales para vender, otra Kris normal para conservar y una Kris Excelente.

```toml
[[starter_grant]]
enabled = true
classes = ["dark_knight"]
items = [
    { item = "kris", count = 6 },
    { item = "kris" },
    { item = "kris", options = { excellent = 1 } },
]
```

Cada Kris recibe su máxima durabilidad al omitir `durability`. Vendé seis Kris normales a 81 Zen cada una para obtener 486 Zen por personaje. Podés comprar la Kris de 240 Zen de la tienda de ejemplo y usar el saldo para transferencias chicas. Reservá una Kris normal y la Excelente para comparar. Para observar la Excelente equipada, usá un personaje que cumpla sus requisitos y registrá cómo lo preparaste. [Precios del servidor en la tarea 15](https://github.com/GenmuOnline/mu-server/pull/132)

Con los atributos de prueba 56/56, ambas Kris cumplen los requisitos del personaje. El cálculo documentado de la generación usa nivel base 6: para la normal, `39 * 6 / 100 * 3 + 20 = 26`; para la Excelente, el nivel efectivo suma 25 y `39 * 31 / 100 * 3 + 20 = 56`. Conservá esa preparación al registrar la observación visual y anotá que solo se aplica a la copia descartable.

El personaje empieza con cero Zen y recibe las Kris en espacios libres de la mochila. La venta genera el saldo de prueba. Si falta creación de personaje, entrega inicial o venta en el binario del laboratorio, marcá los casos dependientes como **bloqueados por datos o capacidad** y anotá qué faltó.

Anotá la revisión del servidor, generación y ajustes TOML usados, alias de cuentas/personajes e identificadores de los objetos. Con un rol de solo lectura, confirmá que cada DK recibió siete Kris normales, una Kris con opción `excellent` y una Small Axe normal. Cotejá personaje y Zen en `characters`, ubicación, definición, nivel y durabilidad en `items`, opciones en `item_options`, historial en `item_history_entries` y recibos en `applied_operations`. Para comercio, cotejá ambos personajes y todas las entradas de la operación. Para el baúl, registrá la tabla de la migración instalada y el saldo de cada posición. Si falta el acceso de lectura o una tabla requerida, registrá qué verificación sigue pendiente.

## Registro de corrida

Completá estos datos antes de entrar y repetilos si cambia algún componente. No incluyas contraseñas, códigos personales, IP públicas, nombres de personajes reales ni capturas con información privada.

El ensayo parcial del 2026-12-21 se registra aparte, en [Zen del baúl](etapa-3.md#zen-del-baúl-81). Completá esta tabla al ejecutar el recorrido con ambos clientes.

| Dato | Registro |
|---|---|
| Fecha y zona horaria | Pendiente |
| Commit exacto del servidor (`git rev-parse HEAD`) | Pendiente |
| Generación/catálogo cargado | Pendiente |
| Sistema operativo y compilación de Windows de cada estación | Pendiente |
| Cliente A: versión, idioma y SHA-256 de la copia | Pendiente |
| Cliente B: versión, idioma y SHA-256 de la copia | Pendiente |
| MuRet: versión/commit y configuración de protocolo, si se usa | Pendiente |
| Versión de PostgreSQL, Docker y Compose | Pendiente |
| Identificadores alias de cuentas/personajes de prueba | Pendiente |
| Estado/commit disponible de tareas 11, 12, 13, 14, 15, 16, 17 y 18 | Pendiente |
| Configuración original restaurada al terminar | Pendiente |

## Método de observación

Para cada caso, anotá la acción exacta, el orden, los tiempos aproximados y el resultado en cada cliente. Registrá por separado: **MuRet**, **captura o reconstrucción** y **cliente original A/B**. Una reconstrucción de paquete sirve para describir el protocolo; no demuestra lo que presenta o acepta el cliente original. Si una pantalla no permite continuar, anotá el punto en que se detuvo. No deduzcas una regla del juego cuando el cliente o servidor solo mostró un rechazo sin explicación.

Antes de cada caso prepará un estado conocido: dos cuentas distintas, personajes identificados con alias, objetos y Zen de prueba anotados y sin otros jugadores. Tomá el estado persistido de ambas cuentas antes y después mediante el mecanismo de inspección de solo lectura aprobado para el laboratorio. Guardá historial/registro correspondiente. No edites filas para producir un resultado. Tras interrupciones, esperá el mecanismo normal de expiración/reconexión y registrá el tiempo; no fuerces cambios de propiedad.

## Recorrido visual y persistencia

| Caso | Preparación y acción | Observación A | Observación B / vecinos | MuRet | Captura/reconstrucción | Estado |
|---|---|---|---|---|---|---|
| Apariencia y equipo | Con personaje y equipo de prueba disponibles por la tarea 11, registrar el aspecto inicial y equipar/retirar piezas admitidas por tarea 12. Comparar una pieza normal con su variante Excelente identificada: primero al aparecer A ante B y luego al cambiar esa pieza ya equipada mientras B observa. Registrar la pieza exacta, estado antes/después y lo que cada cliente muestra; una lectura de bits/captura no reemplaza el original. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Posición al volver | Caminar a un punto reconocible, salir normalmente, volver a entrar con el mismo personaje y comparar mapa/posición con el registro previo. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Visibilidad de cambios | Con A y B juntos, A realiza cada operación disponible de equipo, inventario, Zen o estado. B registra lo que ve antes/después; luego invertir los papeles. No asumir que todo cambio debe ser visible en pantalla. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Tienda | En Lorencia (mapa 0), acercate al NPC de tienda en `(116, 141)`; también está la tienda de Noria (mapa 3) en `(173, 125)`. Con espacio de mochila, vendé seis Kris normales de durabilidad plena y verificá +486 Zen. Comprá una Kris de 240 Zen en la tienda de ejemplo. Anotá precio, resultado visual, saldo y objeto persistido. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Baúl | Requisito: NPC y alcance de tarea 14, transferencia disponible (16), y objeto y Zen de prueba. Con A y sin una ventana de NPC abierta, seleccioná el baúl con `/vault 0` (o el alias `/wh 1` para otra posición); con `extra_count = 3`, las posiciones configurables son 0–3, donde 0 es el principal. Después acercate al NPC de baúl de Lorencia (mapa 0, `(147, 145)`) o Noria (mapa 3, `(172, 96)`) y abrilo. Usá el saldo legítimo de 486 Zen: tras comprar el artículo de 240 Zen quedan 246; depositá, por ejemplo, 100 Zen en una posición y 50 en otra, dejando cantidades distintas para comprobar que los saldos no se mezclan. Mové también un objeto de prueba. Retirá parte del Zen depositado y después un objeto. Anotá el nivel, si el baúl tiene PIN y la comisión esperada. Compará los saldos que muestra el cliente al abrir, después de cada depósito y retiro, y después de pagar la comisión por retirar el objeto; cotejalos con el estado persistido y los recibos. Con el baúl bloqueado, comprobá que se puede depositar y que los retiros exigen desbloquearlo. Registrá por separado establecer, desbloquear y quitar el PIN, sin anotar el PIN ni el código personal. Cerrá y reabrí el NPC; re-seleccioná cada posición y confirmá contenido y saldo. Desconectá y reconectá A, repetí la lectura de las posiciones seleccionadas y comprobá que la selección y los contenidos persisten. Con B, seleccioná la misma posición de baúl y verificá que la cuenta no comparte ni ve los objetos o saldos de A. Para el readback persistido, usá solo las consultas `SELECT` descritas arriba; no edites filas. | Pendiente | Pendiente | Pendiente | [Lectura estática y bytes deducidos de `81`](etapa-3.md#zen-del-baúl-81); sin captura | [ ] |
| Piso | Requisito: tirar/levantar disponible (tarea 13) y objeto descartable. A deja el objeto en el piso; B observa, intenta recogerlo y registra el resultado. Repetir con posiciones intercambiadas si el flujo lo permite. Verificar propietario y estado persistido tras cada paso. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Comercio normal | A y B ofrecen objetos y Zen de prueba, cada uno revisa la oferta y confirma. Anotar ofertas finales vistas por cada lado y comprobar después propiedad, saldos e historial de ambos. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Comercio durante una caminata | Mientras A camina hacia una celda a varios pasos, B lo invita a comerciar desde cerca. Cuando aparezca la invitación, compará la posición que ve A con la que ve B. Rechazá la invitación y comprobá que ambos siguen viendo a A en la celda donde se detuvo. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Cambio/cancelación de oferta | Iniciar comercio, modificar o retirar una oferta después de la primera aceptación y observar si las confirmaciones se invalidan. Si la interfaz no permite el caso, documentar el bloqueo. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |

## Interrupciones de persistencia y comercio

Realizá cada caso solo en el servidor y la base desechables, sin otros operadores conectados. Usá acciones controladas del laboratorio para pausar y recuperar sus contenedores: `docker compose -p <proyecto-descartable> stop mu-world` / `docker compose -p <proyecto-descartable> start mu-world` solicitan una parada SIGTERM del proceso del mundo, y las mismas órdenes con `postgres` lo hacen temporalmente inaccesible. Compose concede al mundo hasta 90 segundos de gracia; esto registra una parada controlada y permite su ruta normal de apagado, no una caída abrupta. Sustituí `<proyecto-descartable>` por el nombre exclusivo real. No uses `kill`, no toques archivos de datos y no interrumpas procesos o bases compartidas. Reiniciá solo después de registrar el estado. Si un componente o flujo no está disponible, bloqueá la fila. La evidencia de caídas abruptas corresponde por separado a la [matriz de fallas de etapa 3](../caidas-y-respaldos.md#10-pruebas-que-tiene-que-pasar), que incluye SIGKILL.

Para cada uno de tienda, baúl y comercio prepará un caso aislado con objeto/Zen aprobado y estado de ambos lados consultable. Para el punto **antes**, iniciá la operación y, mientras el cliente aún espera respuesta, detené el componente indicado. Para **después**, esperá la respuesta visible de éxito y detené el componente inmediatamente después. El operador ve la respuesta del cliente, no el instante interno del commit: son categorías observables, no afirmaciones sobre cuándo ocurrió el commit. Si no se alcanzó a registrar el punto o la respuesta fue ambigua, registrá la fila como **ambigua**. Tras recuperar el componente, reingresá normalmente y usá únicamente las consultas `SELECT` descritas arriba para comparar estado, identidad/propiedad, Zen e historial de todas las partes.

| Operación y componente interrumpido | Momento observable | Qué registrar tras recuperar y reingresar | Estado |
|---|---|---|---|
| Tienda — proceso `mu-world` | Solicitud pendiente, antes de respuesta visible | Mensaje A; saldo/artículo e historial; estado y mensaje de B. | [ ] Pendiente |
| Tienda — proceso `mu-world` | Inmediatamente después de respuesta visible de éxito | Si artículo y cobro constan juntos, identidad, historial y mensajes. | [ ] Pendiente |
| Tienda — PostgreSQL | Solicitud pendiente, antes de respuesta visible | Mensaje A; saldo/artículo e historial; recuperación/reintento. | [ ] Pendiente |
| Tienda — PostgreSQL | Inmediatamente después de respuesta visible de éxito | Artículo, Zen, historial y duplicación/ausencia tras reingreso. | [ ] Pendiente |
| Baúl — proceso `mu-world` | Transferencia pendiente, antes de respuesta visible | Ubicación/identidad del objeto, saldos de mochila y baúl, historial. | [ ] Pendiente |
| Baúl — proceso `mu-world` | Inmediatamente después de respuesta visible de éxito | Ubicación/identidad, ambos saldos, historial y reingreso. | [ ] Pendiente |
| Baúl — PostgreSQL | Transferencia pendiente, antes de respuesta visible | Mismos campos y resultado de recuperación/reintento. | [ ] Pendiente |
| Baúl — PostgreSQL | Inmediatamente después de respuesta visible de éxito | Mismos campos, indicando si respuesta y estado persistido coinciden. | [ ] Pendiente |
| Comercio — proceso `mu-world` | Oferta y aceptaciones preparadas; pendiente antes de respuesta final | Estado/avisos A y B; propiedad, identidad de objetos, Zen e historial de ambos. | [ ] Pendiente |
| Comercio — proceso `mu-world` | Inmediatamente después de respuesta final visible para ambos | Mismos datos de A y B y resultado del reingreso. | [ ] Pendiente |
| Comercio — PostgreSQL | Oferta y aceptaciones preparadas; pendiente antes de respuesta final | Estado/avisos A y B; propiedad, objetos, Zen, historial y recuperación/reintento. | [ ] Pendiente |
| Comercio — PostgreSQL | Inmediatamente después de respuesta final visible para ambos | Mismos datos de A y B; qué muestra cada cliente tras reingreso. | [ ] Pendiente |
| Comercio — cliente A desconectado antes de confirmar | Cerrar solo A mientras B sigue conectado y antes de confirmación de A | Cancelación/aviso, propiedad, identidades, Zen e historial de ambos. | [ ] Pendiente |
| Comercio — cliente B desconectado antes de confirmar | Repetir cerrando solo B antes de su confirmación | Mismos datos, identificando B como lado cortado. | [ ] Pendiente |
| Comercio — cliente A desconectado después de confirmar | Ambas partes recibieron éxito visible; cerrar solo A | Estado/aviso de B; propiedad, identidades, Zen e historial de ambos. | [ ] Pendiente |
| Comercio — cliente B desconectado después de confirmar | Repetir cerrando solo B tras el éxito visible de ambas partes | Mismos datos, identificando B como lado cortado. | [ ] Pendiente |

Para estos casos de cliente, interrumpí únicamente la conexión/proceso cliente del lado nombrado y mantené el otro cliente y los servicios levantados. Anotá el mecanismo usado y si fue cierre del proceso o corte de red; si solo pudiste salir normalmente desde el juego, regístralo como salida normal, no como caída del cliente. Los cortes de cliente son independientes de detener `mu-world` o PostgreSQL: no los agrupes bajo una categoría genérica de “corte”. La parada SIGTERM de `mu-world` es controlada; la fila de PostgreSQL comprueba indisponibilidad de la base. Compará siempre los estados de ambos participantes. No declares recuperación o atomicidad desde una lectura de código; clasificá el resultado observado.

## Cierre y entrega

1. Cerrá ambos clientes y los servicios de laboratorio de forma normal. Restaurá en cada copia de cliente su configuración original, incluido `ConnectIp`, y verificá contra el respaldo (hash si se guardó el archivo completo).
2. Adjuntá al informe solo capturas recortadas sin datos privados, commit exacto, generación, versiones, resultados y estados previos/posteriores anonimizados. Conservá aparte los registros del laboratorio con acceso restringido.
3. Dejá cada caso como **pasó**, **falló**, **bloqueado** o **ambiguo**, con evidencia y repetición si aplica. Hasta que el operador complete esta tabla, la verificación Windows sigue pendiente.

| Entrega | Registro |
|---|---|
| Commit, generación y versiones exactas | Pendiente |
| Resultados visuales separados por MuRet, reconstrucción y A/B | Pendiente |
| Apariencia, posición al volver, tienda, baúl y piso | Pendiente |
| Cambios visibles para vecinos | Pendiente |
| Comercio y corte de cada lado antes/después de confirmar | Pendiente |
| Propiedad/identidad de objetos, Zen e historial de ambas cuentas | Pendiente |
| Incidentes, casos ambiguos y disponibilidad faltante de tareas 13–18 | Pendiente |
| Configuración de clientes restaurada | Pendiente |
