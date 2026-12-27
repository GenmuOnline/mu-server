# Administradores y GM

2026-12-16. **Decidido por el usuario: que se gestionen como en OpenMU y los emuladores de WoW.** Ningún nombre da permisos.

2026-12-26. **Decidido por el usuario: el nivel de personal se asigna al personaje, como en OpenMU.** La cuenta conserva la excepción de admisión VIP de administrador.

2026-12-26. **Decidido por el usuario: el nivel queda siempre activo, el GM puede esconderse y el perfil elige si los monstruos cazan a los GM visibles.**

## Cómo lo hacen
| | Dónde está el permiso | Niveles | Quién lo da | Registro |
|---|---|---|---|---|
| **AzerothCore, TrinityCore** | En la **cuenta**, para un reino o para todos (`account_access`) | Jugador, moderador, GM, administrador, y la consola por encima de todos. Además, permisos sueltos por comando (`rbac_*`) | Un comando. **Nadie puede dar un nivel igual o mayor que el suyo,** ni tocar a alguien de su nivel o más (`cs_account.cpp`) | Cada comando de un GM: quién, desde dónde y sobre quién (`LogCommandUsage`) |
| **OpenMU** | En **dos lados:** la cuenta (`AccountState`: entra a cualquier servidor) y el personaje (`CharacterStatus`: usa los comandos y lleva la marca) | Uno solo: GM o no | Desde el panel | En el registro general |
| **1.02i** | En el personaje. El GameServer reconstruido también reconoce nombres con «webzen» o «Webzen» | Uno solo | La base o ese nombre | No se miró |

## Cómo queda
**Cada personaje tiene su propio nivel de personal.** Los otros personajes de la cuenta necesitan su propia asignación.

1. **Tres niveles:** moderador, GM y administrador. La consola está por encima.
2. **El nivel vale en todos los subservidores** donde juega ese personaje.
3. **Qué puede cada nivel está en un archivo,** comando por comando. Hoy se configura `player.move` al iniciar el mundo. Queda pendiente aplicar cambios de permisos con `reload`. El ejemplo muestra los permisos previstos.

```toml
# roles.toml: sample data
[moderator]
may = ["chat.mute", "player.kick", "player.find"]

[game_master]
inherits = "moderator"
may = ["player.ban", "player.summon", "monster.create", "event.start", "notice.send"]

[administrator]
inherits = "game_master"
may = ["item.create", "character.edit", "role.grant"]
```

4. **El nivel está siempre activo.** El traslado de personal exige el permiso `player.move` del nivel vigente. El cliente dibuja la marca de GM y administradores al entrar y al aparecer ante otros. Véase la [evidencia del cliente](evidencia/marca-de-gm.md).
5. **Con `/hide` el GM o administrador desaparece de la vista ajena.** Los monstruos dejan de elegirlo y su pantalla no los despierta. El personaje oculto sigue viendo a los demás y puede atacar. Una habilidad ofensiva contra otro jugador solo comunica el daño a la víctima con su propio número. Un beneficio dirigido a otro jugador se aplica y se cobra normalmente. El receptor recibe el cambio de sus valores y omite la animación del lanzador oculto, tal como cuando el lanzador está fuera de su vista. El fin de ese beneficio se anuncia al lanzador que recibió el lanzamiento, si aún ve al receptor en la misma conexión. Los lanzamientos sobre sí mismo, un monstruo o una celda se conservan. La invocación sigue visible y los demás reciben su aparición con el nombre del dueño vacío. En el grupo sigue el nombre del miembro oculto. Al ocultarse o volver a mostrarse se actualiza la lista de sus compañeros. El protocolo no distingue un lugar ausente por miembro. Mientras se oculta, sus compañeros ven el nombre con los valores fijos de Lorencia, celda (0, 0), vida 0 / 0 y cero décimos en la barra corta. El miembro oculto sigue viendo los datos de sus compañeros. Véase [la lectura del cliente](evidencia/etapa-4.md#grupo). Al ocultarse se cancela el comercio abierto y se devuelven las ofertas. Si el comercio ya está confirmado y en liquidación, el personaje sigue visible y recibe un aviso para reintentar. Si el resultado sigue incierto durante dos plazos de adquisición de la base de datos desde la primera lectura incierta, se cierran ambas conexiones. La reserva del inventario sigue vigente hasta que la conciliación permita devolver las ofertas o instalar el resultado. Ambos personajes completan su salida normal y se conservan su posición y los cargos de muerte pendientes. Un traslado por nombre trata a otro personaje oculto como ausente, incluso si se ocultó entre la búsqueda y la aplicación. `/unhide` vuelve visible al personaje aunque haya perdido el nivel. `/hide` conserva el bloqueo del nivel hasta aplicar el ocultamiento. Una revocación confirmada primero impide que se esconda. El plazo para que la simulación tome la solicitud es el de adquisición de la base de datos. Si vence antes de que la tome, se libera el bloqueo y el comando avisa que no pudo cambiar la visibilidad. Una vez tomada, el bloqueo se mantiene hasta aplicar el cambio y se espera el resultado. Si la lectura periódica revoca el nivel de un personaje conectado y oculto, el personaje vuelve a verse y recibe un aviso. Si se corta la conexión, conserva el ocultamiento durante la gracia y al volver con nivel de GM o administrador. Sin ese nivel vuelve visible, igual que en una entrada nueva.
6. **Un GM visible recibe golpes de jugadores y, con la regla del perfil incluida, de monstruos.** Se puede recuperar la regla del 1.02i con `hunt_game_masters = false` en la sección `[monsters]` del perfil o del archivo de ajustes del mundo. La clave debe resolverse al iniciar y se toma del mundo, el perfil o la generación, en ese orden de prioridad. En ese caso un golpe a distancia del GM visible aún puede provocar al monstruo. Se registran los traslados de personal, `/hide` y `/unhide`, incluidos los rechazos. Los traslados registran el nombre del actor y los errores de sintaxis. Escribir el antiguo `/gm` también queda registrado y devuelve un aviso sobre el nivel vigente. Los comandos de personal y la reaparición por revocación se escriben a nivel `info` bajo el destino `audit`, con independencia del nivel general. Una regla explícita de `[log].targets` para `audit` tiene prioridad. Por ejemplo, `targets = { audit = "off" }` silencia esas líneas.
7. **El mundo actualiza el nivel mientras el personaje juega.** `[world].staff_role_check_seconds` es obligatorio, admite de 1 a 60 segundos y el ejemplo usa 10. Cada revisión consulta en conjunto los niveles autorizados del mundo. Se toma el mismo bloqueo de `/hide` solo si lo que muestra el personaje difiere de esa consulta. La espera por la lista de la simulación tiene el plazo de adquisición de la base de datos. La simulación aplica el nivel bloqueado sobre el estado que encuentra al recibirlo, incluida la marca de quien se ocultó antes de la primera revisión. Al revocar el nivel se quita la marca y se vuelve a mostrar al personaje. Si estaba oculto se registra su reaparición. Una nueva asignación muestra la marca a los observadores. Una lectura fallida conserva el estado y deja un aviso por cada interrupción de la lectura. Al reconectar se lee el nivel actual para la marca propia y la de los observadores. **Pendiente:** dar y sacar niveles desde la consola con la regla de jerarquía, registrar cada cambio de nivel y registrar todos los comandos de personal, incluidos los rechazados. Hasta entonces los niveles se asignan [por SQL](traslados.md#configuración-del-mundo).

En la base, `characters.staff_role`. Solo las filas `administrator` de `account_roles` se usan para la [admisión VIP](entrada-y-vip.md). Crear ítems o editar personajes queda solo para el administrador: son los que pueden arruinar la economía.

## Pruebas que tiene que pasar
- Un personaje «Webzen» sin nivel: los comandos le contestan que no tiene permiso.
- Solo el personaje con nivel puede usar sus comandos. Volver a la selección o reutilizar la plaza de un personaje borrado no da permisos.
- El mismo personaje conserva su nivel al entrar en otro subservidor.
- Al volver al mundo se lee el nivel actual del personaje.
- Una cuenta con la excepción de administrador puede entrar al mundo VIP antes de elegir personaje.
- Un GM puede hacer un traslado autorizado desde que entra. El nivel de otro personaje de su cuenta no le presta permisos.
- El GM y el administrador reciben la marca propia y la que ven los demás. El moderador y el jugador entran sin marca.
- Al esconderse desaparece de cada vista y al volver reaparece. El escondido ve a quien acaba de llegar, pero el recién llegado no lo ve a él. Si se rechaza `/hide`, se avisa al jugador y se escribe el rechazo.
- El monstruo golpea al GM visible cuando el perfil lo permite. El GM escondido no es elegido, deja de ser el blanco y no provoca un cambio de blanco al golpear a distancia.
- Pendiente de la gestión de niveles: un GM no puede nombrar a otro GM ni bajar a un administrador.

## Qué falta decidir
Qué comandos tiene cada nivel. Se puede arrancar con los del 1.02i.
