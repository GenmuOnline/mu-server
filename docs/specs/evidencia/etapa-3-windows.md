# Etapa 3 · Verificación con clientes originales en Windows

**Estado: pendiente.** Esta guía está preparada para que el operador ejecute la verificación con dos clientes originales en Windows. No se ha ejecutado este procedimiento ni se afirma aquí que una operación integrada funcione. Las observaciones de MuRet, las capturas y reconstrucciones de protocolo, y las observaciones de los clientes originales se anotan en columnas separadas.

La guía cubre la [tarea 19](../planes/2026-12-17-etapa-3-items-y-guardado.md#19-comprobar-con-dos-clientes-originales). Consultá la [guía de etapa 2 para Windows](etapa-2-windows.md) para preparar el entorno, cuentas descartables, red privada y respaldo/restauración de `ConnectIp`. Reutilizá ese procedimiento solo después de adaptarlo a una copia aislada de esta revisión; no repitas ni publiques datos de cuentas reales.

## Disponibilidad previa

Los ensayos integrados dependen de que estén implementadas y disponibles las tareas 13 a 18 de la [planificación de etapa 3](../planes/2026-12-17-etapa-3-items-y-guardado.md): apariencia y equipo (13), recoger y dejar objetos (14), tiendas (15), baúl (16), comercio entre jugadores (17) y recuperación/carga (18). Antes de probar, anotá para cada una si hay un binario y configuración de laboratorio utilizables. Si una capacidad falta, marcá sus casos como **bloqueados por disponibilidad**; no los conviertas en aprobados basándote en lectura de código o pruebas automáticas.

Usá un laboratorio privado y descartable con base de datos aislada y cuentas/ personajes de prueba. Conservá intactos las bases, configuración, activos y cuentas de producción. No cambies la configuración de un cliente instalado: trabajá en copias de laboratorio. Antes de redirigirlas, guardá su configuración completa y el valor de `ConnectIp` para restaurarlo con certeza. Si no podés verificar la restauración, no inicies la prueba. Para el procedimiento de red y Docker, seguí la [guía de etapa 2](etapa-2-windows.md) y sustituí su nombre de proyecto por uno exclusivo de esta corrida.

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
| Estado/commit disponible de tareas 13, 14, 15, 16, 17 y 18 | Pendiente |
| Configuración original restaurada al terminar | Pendiente |

## Método de observación

Para cada caso, anotá la acción exacta, el orden, los tiempos aproximados y el resultado en cada cliente. Registrá por separado: **MuRet**, **captura o reconstrucción** y **cliente original A/B**. Una reconstrucción de paquete sirve para describir el protocolo; no demuestra lo que presenta o acepta el cliente original. Si una pantalla no permite continuar, anotá el punto en que se detuvo. No deduzcas una regla del juego cuando el cliente o servidor solo mostró un rechazo sin explicación.

Antes de cada caso prepará un estado conocido: dos cuentas distintas, personajes identificados con alias, objetos y Zen de prueba anotados y sin otros jugadores. Tomá el estado persistido de ambas cuentas antes y después mediante el mecanismo de inspección de solo lectura aprobado para el laboratorio. Guardá historial/registro correspondiente. No edites filas para producir un resultado. Tras interrupciones, esperá el mecanismo normal de expiración/reconexión y registrá el tiempo; no fuerces cambios de propiedad.

## Recorrido visual y persistencia

| Caso | Preparación y acción | Observación A | Observación B / vecinos | MuRet | Captura/reconstrucción | Estado |
|---|---|---|---|---|---|---|
| Apariencia y equipo | Con personaje descartable de tarea 13, registrar aspecto inicial, equipar y retirar cada pieza admitida. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Posición al volver | Caminar a un punto reconocible, salir normalmente, volver a entrar con el mismo personaje y comparar mapa/posición con el registro previo. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Visibilidad de cambios | Con A y B juntos, A realiza cada operación disponible de equipo, inventario, Zen o estado. B registra lo que ve antes/después; luego invertir los papeles. No asumir que todo cambio debe ser visible en pantalla. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Tienda | Con saldo y espacio descartables, comprar un artículo de prueba y luego vender solo si la acción está disponible. Anotar precio/cantidad, resultado visual y saldo/objeto persistido. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Baúl | Abrir baúl con A; mover un objeto y una cantidad de Zen entre mochila y baúl. Cerrar, reingresar y verificar selector, contenido y saldos. B verifica que la cuenta no comparte el contenido. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Piso | A deja un objeto descartable en el piso; B observa, intenta recogerlo y registra el resultado. Repetir con posiciones intercambiadas si el flujo lo permite. Verificar propietario y estado persistido tras cada paso. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Comercio normal | A y B ofrecen objetos y Zen de prueba, cada uno revisa la oferta y confirma. Anotar ofertas finales vistas por cada lado y comprobar después propiedad, saldos e historial de ambos. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |
| Cambio/cancelación de oferta | Iniciar comercio, modificar o retirar una oferta después de la primera aceptación y observar si las confirmaciones se invalidan. Si la interfaz no permite el caso, documentar el bloqueo. | Pendiente | Pendiente | Pendiente | Pendiente | [ ] |

## Interrupciones de persistencia y comercio

Realizá estos casos solo en la base y servidor desechables. Acordá previamente cómo restaurar el servicio de laboratorio. No interrumpas procesos ni bases compartidas con otras pruebas. Antes de cada ensayo, guardá una referencia del inventario, posición, Zen e historial de ambas cuentas; anotá los identificadores de los objetos de prueba si están disponibles.

| Caso | Momento de la interrupción | Qué registrar al reconectar | Estado |
|---|---|---|---|
| Tienda, antes de confirmación | Interrumpir el servicio/base únicamente cuando el cliente muestra la compra pendiente y antes de cualquier confirmación visible. | Mensaje y estado de A/B; propiedad del artículo, Zen e historial antes/después. | [ ] Pendiente |
| Tienda, después de confirmación | Tras confirmar la compra y observar la respuesta, interrumpir el servicio/base antes de cerrar la sesión. | Si el artículo y cobro se conservan juntos; duplicación o ausencia; historial y mensajes. | [ ] Pendiente |
| Baúl, antes de confirmación | Iniciar transferencia de objeto o Zen y cortar antes de la respuesta/confirmación. | Quién posee el objeto, saldos de mochila/baúl, historial y estado de A/B. | [ ] Pendiente |
| Baúl, después de confirmación | Confirmar una transferencia y cortar inmediatamente después de la respuesta. | Propiedad y saldos en ambas ubicaciones, historial y resultado del reingreso. | [ ] Pendiente |
| Comercio, corte de A antes de confirmar | Oferta preparada; A se desconecta antes de confirmar. | Si la operación se cancela; identidad/propiedad de los objetos y Zen de ambos; historial. | [ ] Pendiente |
| Comercio, corte de B antes de confirmar | Repetir con B desconectado antes de confirmar. | Mismos datos, indicando que el lado desconectado fue B. | [ ] Pendiente |
| Comercio, corte de A después de confirmar | Solo si ambos recibieron confirmación observable: desconectar A enseguida y recuperar el servicio normalmente. | Propiedad e identidad de cada objeto, Zen, historial y avisos de ambas cuentas. | [ ] Pendiente |
| Comercio, corte de B después de confirmar | Repetir el caso anterior desconectando B después de ambas confirmaciones. | Mismos datos, indicando que el lado desconectado fue B. | [ ] Pendiente |
| PostgreSQL durante la operación | En una corrida distinta y desechable, interrumpir PostgreSQL durante el flujo de comercio según la tarea 17, sin manipular archivos de datos. | Si se recuperan ambos lados o ninguno; identidad/propiedad, Zen e historial. Registrar recuperación y reintento. | [ ] Pendiente |

“Antes” y “después” describen únicamente el punto observado en el cliente; no presuponen atomicidad ni comportamiento del cliente original. Compará los resultados visibles con el estado persistido y el historial de **ambos** lados. Si la respuesta no permite saber si hubo confirmación, clasificá el ensayo como ambiguo y repetilo desde un estado limpio, sin alterar datos para completar el resultado.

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
