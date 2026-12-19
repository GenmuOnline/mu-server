# Etapa 3 · Verificación con clientes originales en Windows

**Estado: pendiente.** Esta guía está preparada para que el operador ejecute la verificación con dos clientes originales en Windows. No se ha ejecutado este procedimiento ni se afirma aquí que una operación integrada funcione. Las observaciones de MuRet, las capturas y reconstrucciones de protocolo, y las observaciones de los clientes originales se anotan en columnas separadas.

La guía cubre la [tarea 19](../planes/2026-12-17-etapa-3-items-y-guardado.md#19-comprobar-con-dos-clientes-originales). Consultá la [guía de etapa 2 para Windows](etapa-2-windows.md) para preparar el entorno, cuentas descartables, red privada y respaldo/restauración de `ConnectIp`. Reutilizá ese procedimiento solo después de adaptarlo a una copia aislada de esta revisión; no repitas ni publiques datos de cuentas reales.

## Disponibilidad previa

Las dependencias se anotan por capacidad, según la [planificación de etapa 3](../planes/2026-12-17-etapa-3-items-y-guardado.md): tareas 11–12 para equipo inicial, movimiento y apariencia; tarea 13 para tirar/levantar objetos del piso; tarea 14 para NPC, apertura y alcance de tienda/baúl; tarea 15 para compra/venta; tarea 16 para transferencias del baúl; tarea 17 para comercio entre jugadores; tarea 18 para medición y recuperación/carga. Antes de probar, anotá para cada tarea si hay un binario y configuración de laboratorio utilizables y, para tienda/baúl, si sus NPC están configurados y accesibles en el mapa elegido. Si una capacidad falta, marcá sus casos como **bloqueados por disponibilidad**; no los conviertas en aprobados basándote en lectura de código o pruebas automáticas.

Usá un laboratorio privado y descartable con base de datos aislada y cuentas/personajes de prueba. Conservá intactos las bases, configuración, activos y cuentas de producción. No cambies la configuración de un cliente instalado: trabajá en copias de laboratorio. Antes de redirigirlas, guardá su configuración completa y el valor de `ConnectIp` para restaurarlo con certeza. Si no podés verificar la restauración, no inicies la prueba. Para el procedimiento de red y Docker, seguí la [guía de etapa 2](etapa-2-windows.md) y sustituí su nombre de proyecto por uno exclusivo de esta corrida.

### Datos de prueba y consulta de solo lectura

Prepará dos cuentas nuevas y un Dark Knight nuevo en cada una. En el archivo TOML de ajustes de contenido del mundo descartable, agregá este `starter_grant` (o incorporalo al bloque ya existente, sin duplicar cabeceras). Se aplica solo a personajes creados después de cargar estos ajustes. El DK conserva su Small Axe normal del catálogo; recibe además seis Kris normales para vender, una Kris normal para conservar y una Kris Excelente separada:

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

`kris` existe en `season-1`; al omitir `durability`, cada ejemplar recibe su máxima durabilidad calculada. `excellent = 1` es la opción Excelente admitida por este catálogo. Las seis Kris normales son el fondo del caso de tienda: según el precio de venta de Task 15 en PR #132, venderlas a 81 Zen cada una debe dejar 486 Zen, suficiente para probar compras y movimientos pequeños. Conservá la séptima Kris normal como muestra no excelente y reservá la Excelente para comparación visual. No intentes equipar la Excelente al DK recién creado: sus requisitos de fuerza/agilidad pueden exceder sus estadísticas iniciales. Si el caso requiere verla equipada, prepará aparte un personaje que cumpla esos requisitos por un método normal del laboratorio y registrá cómo se obtuvo.

El grant entrega estas piezas en espacios libres de la mochila y no financia Zen hasta que el jugador venda las seis Kris. No presupongas saldo inicial. No hay que ejecutar SQL de escritura para este fixture. Si la creación de personaje, el grant o la venta no está disponible en el binario revisado, marcá los casos dependientes como **bloqueados por datos/capacidad** y anotá exactamente qué faltó; no inventes datos ni reutilices cuentas reales.

Anotá la revisión del servidor, generación y ajustes TOML usados, alias de cuentas/personajes y los identificadores de los objetos de prueba. Confirmá con `SELECT` que cada DK tiene siete Kris otorgadas (seis destinadas a venta), una Small Axe normal y una Kris con opción `excellent`; verificá durabilidad, ubicación y Zen antes de comenzar tienda/comercio. Usá un rol de solo lectura y el esquema realmente instalado. Como mínimo cotejá personaje y Zen (`characters`), propiedad/ubicación/slot/definición/nivel/durabilidad (`items`), opciones (`item_options`) e historial (`item_history_entries`); para comercio verificá ambos personajes y todas las filas de historial de la operación. Los esquemas de baúl y tienda aún dependen de tareas futuras: anotá sus tablas/consultas cuando estén definidas y disponibles. Si el laboratorio no ofrece un rol de lectura o las tablas/campos necesarios, ese caso queda bloqueado. No uses consultas que muten datos.

## Registro de corrida

Completá estos datos antes de entrar y repetilos si cambia algún componente. No incluyas contraseñas, códigos personales, IP públicas, nombres de personajes reales ni capturas con información privada.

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
| Tienda | Requisito: NPC accesible (tarea 14), compra/venta disponible (15), espacio de mochila y seis Kris normales de durabilidad plena. Vender las seis Kris (81 Zen c/u según PR #132; saldo esperado +486), conservar la Kris normal restante y luego comprar un artículo si hay saldo. Anotar precio/cantidad, resultado visual y saldo/objeto persistido. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Baúl | Requisito: NPC accesible (tarea 14), transferencia disponible (16), objeto y Zen de prueba. Abrir con A; mover objeto y Zen entre mochila y baúl. Cerrar, reingresar y verificar selector, contenido y saldos. B verifica que la cuenta no comparte el contenido. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Piso | Requisito: tirar/levantar disponible (tarea 13) y objeto descartable. A deja el objeto en el piso; B observa, intenta recogerlo y registra el resultado. Repetir con posiciones intercambiadas si el flujo lo permite. Verificar propietario y estado persistido tras cada paso. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Comercio normal | A y B ofrecen objetos y Zen de prueba, cada uno revisa la oferta y confirma. Anotar ofertas finales vistas por cada lado y comprobar después propiedad, saldos e historial de ambos. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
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
