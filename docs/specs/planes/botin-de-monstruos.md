# Botín de monstruos

**Objetivo.** Definir quién puede levantar un ítem caído de un monstruo y cuándo desaparece. Este plan acompaña el trabajo de monstruos y grupos de la etapa 4.

**Zen de monstruos.** Al morir el monstruo, el mundo sortea el montón ordinario y los cuatro extras. Los importes se calculan cuando llega una propuesta válida de experiencia. Los plazos corren desde que aparece cada montón. La [prueba de recogida](../../../apps/mu-world/src/server/tests/entry/loot.rs) sigue una baja de Bull Fighter hasta el saldo guardado y el rechazo de un segundo pedido sobre el mismo montón.

**Pendiente.** El equipo empieza a caer con [E10](2026-12-24-catalogo-de-datos.md#e10-la-caída-de-ítems).

La prioridad de grupo se comprueba al reservar la recogida. Durante ese plazo pueden levantar la caída su dueño y quienes compartan grupo con él en ese momento. Las [pruebas de configuración](../../../apps/mu-world/src/config/startup_tests/game_profile.rs) cubren ambos tipos de botín.

El campo `drop_delay_milliseconds` de `[loot.zen]` mide la espera mínima desde la muerte. La generación puede fijar el valor inicial, el perfil ajustarlo para su versión y el mundo ajustarlo para su instalación. Si ninguna capa lo declara, vale `0`. El perfil `repack-1.02i` usa `800`, el plazo ordinario del mensaje de botín en el GameServer decompilado. En el original también inciden los barridos de la cola y de visibilidad. OpenMU `45f0e430` espera 1000 ms por defecto tras procesar la muerte y la XP. [GameServer, F115–F117](../evidencia/etapa-4.md#del-golpe-al-piso), [OpenMU](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/NPC/AttackableNpcBase.cs#L354-L388).

El aviso de muerte `17` sale al morir. Cada montón se publica con `20` en la primera vuelta en que ya venció la demora y hay una propuesta válida de XP. Si la propuesta vence sin respuesta, se conserva el rechazo de Zen. Los plazos para recoger y para que desaparezca el montón empiezan cuando aparece. El máximo de bajas con Zen pendiente de publicar usa `limits.monster_experience.pending_capacity`. Si se llena, se registra la pérdida de botín de esa baja y se conserva su XP.

**Base.** El [modelo de ítems](../items.md) define el catálogo y los ejemplares. La [etapa 3](2026-12-17-etapa-3-items-y-guardado.md#13-tirar-y-levantar) aporta la interacción con el piso y la transacción de inventario. El servidor decide el destinatario, el instante de vencimiento y la única recogida que puede confirmarse.

El [plan de recompensas de etapa 4](stage-4-monster-rewards.md) define la tasa de XP y el sorteo del botín antes de aplicar estas reglas de recogida.

El [plan general de la etapa 4](2026-12-22-etapa-4-combate.md) ordena estas tareas junto con las demás de la etapa.

## Regla del perfil 1.02i

El perfil de juego de la VM del repack 1.02i usa **30 segundos de prioridad y 60 segundos de vida total** desde que aparece el ítem. Durante los primeros 30 segundos tienen prioridad el personaje al que se asigna el botín y su grupo. Desde el segundo 30 y hasta antes del 60 puede recogerlo cualquier personaje elegible. Al cumplirse 60 segundos desaparece si sigue en el suelo.

Una muerte puede dejar hasta cinco caídas que conviven: un ítem y cuatro montones extra de Zen, o el montón ordinario y los cuatro extras. Cada una tiene identidad, plazos y recogida propios. El ordinario solo sale sin ítem; los extras también salen con ítem ([tarea 18](2026-12-22-etapa-4-combate.md#18-sortear-el-botín-ordinario-y-el-zen), decisión del 2026-12-23).

La caída ordinaria del repack se asigna al personaje con mayor daño registrado. El GameServer comprueba el grupo al recibir el pedido de recogida. La VM carga `LootingTime = 30` y su ensamblado usa 60.000 ms de vida para este botín. El fuente reconstruido usa 120.000 ms en esa ruta y la versión integrada toma el plazo de la configuración. [Asignación del botín](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/gObjMonster.cpp#L3353-L3360) · [Regla de recogida](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/MapClass.cpp#L776-L815) · [Configuración de la VM](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mu-golden/servidor-en-uso-vm2003/commonloc-chs.cfg#L13) · [Ensamblado en uso](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/disasm/gs_live.asm#L131636-L131645) · [Plazo integrado](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/integrated/win32-vc6/MapItem.cpp#L64-L74)

OpenMU usa 10 segundos de prioridad y 60 segundos de vida en la configuración inicial. También admite reservar una caída a sus dueños durante toda su vida. [Prioridad](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/DroppedItem.cs#L16-L25) · [Exclusividad](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/DroppedItem.cs#L93-L108) · [Vida total](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/Persistence/Initialization/GameConfigurationInitializerBase.cs#L57-L62)

## Configuración por generación, perfil y mundo

La generación aporta la regla base. El perfil de juego puede ajustar sus valores y la configuración TOML de cada mundo tiene la última palabra para cada valor que declare. Dos mundos de la misma generación pueden elegir reglas distintas. El perfil de protocolo sigue determinando cómo se le muestra la caída al cliente.

| Acceso al aparecer | Durante la prioridad | Al terminar la prioridad si el ítem sigue en el piso |
|---|---|---|
| Individual | Solo el personaje premiado | Cualquier personaje elegible |
| Grupo | El personaje premiado y quienes pertenezcan a su grupo al intentar recoger. Si juega solo, la prioridad es individual | Cualquier personaje elegible |
| Público | Cualquier personaje elegible desde que aparece. La prioridad es de 0 segundos | Cualquier personaje elegible |

Si el titular de una caída sale del mundo, la caída conserva sus plazos hasta vencer. Si nació sin titular, el acceso es inmediato para todos.

La vida total debe ser positiva y la prioridad puede ir de cero hasta la vida total. En los modos individual y de grupo, igualar prioridad y vida total mantiene la exclusividad hasta que desaparece. Los permisos de recogida se verifican junto con las condiciones del mundo y del inventario.

Al cargar la generación, el perfil y los ajustes del mundo se usa un único instante de referencia. El reloj debe admitir el doble de cada plazo declarado. Es el mismo margen conservador que aplica `mu-world` a la vida de los ítems que tiran los jugadores: deja espacio para otro intervalo porque el vencimiento se calcula al aparecer el ítem, después de la carga. La prioridad y la vida en el piso duran lo configurado. Si un plazo excede el límite, el error indica archivo, línea, campo y valor, aunque otra capa lo reemplace.

Los ítems normales y Excelentes usan 30 y 60 segundos en el perfil 1.02i, salvo que se configure una regla para los Excelentes o para un ítem especial. Después de resolver los ajustes de generación, perfil y mundo, la regla de una definición especial, identificada por su clave de catálogo, tiene prioridad para los plazos que declare. Los demás se toman de la regla Excelente si corresponde y luego de la regla general. Una combinación inválida se rechaza antes de poner el mundo en servicio.

La tabla `[loot]` recibe `access` (`"individual"`, `"group"` o `"public"`), `priority_seconds` y `lifetime_seconds`. Las tablas `[loot.excellent]` y `[loot.items.<clave>]` reciben los dos plazos y heredan el acceso general. Por ejemplo, `[loot.items.kris]` ajusta los plazos de la Kris.

## Plazos del Zen

Los montones de Zen tienen sus propios plazos en `[loot.zen]`, con `priority_seconds` y `lifetime_seconds`. Se resuelven como los del equipo, valor por valor: generación, perfil y mundo. El perfil 1.02i usa **0 segundos de prioridad y 30 de vida**: cualquiera puede levantar un montón desde que aparece.

El Zen no hereda ningún plazo del equipo, ni el general, ni el Excelente, ni el de un ítem. Si ninguna capa declara alguno de sus dos plazos, el mundo no arranca y el error nombra el perfil y el campo. El acceso es el general de `[loot]`, y rigen las mismas comprobaciones: la vida es positiva, la prioridad no la supera, el acceso público exige prioridad cero y el reloj admite el doble de cada plazo.

## Caídas sin titular

Una caída que nace sin titular es de todos desde que aparece, cualquiera sea el acceso configurado. En cambio, si el titular sale del mundo, la caída conserva sus plazos hasta vencer. En un reparto de grupo sin elegibles no hay montones de Zen ni se cuenta una pérdida; el ítem conserva su titular.

## Conductas conocidas

- **Titular que sale del todo y vuelve.** Una reconexión dentro de la espera conserva la prioridad. Quien sale del mundo y vuelve a entrar es otro jugador para el piso: pierde la prioridad, no puede recoger la caída hasta que se hace pública y puede hacerlo desde entonces, como cualquiera.
- **Pedido de recogida.** Desde que la sesión empieza a tramitarlo hasta la reserva, un cambio de mapa del personaje o un botín de monstruo nuevo con la misma clave invalidan el pedido. El nuevo montón queda disponible para una petición posterior. La aparición de otro montón en una clave distinta no afecta al pedido. El cliente solo envía la clave, por lo que el servidor no puede distinguir un reemplazo ocurrido mientras el paquete viajaba. Esta comprobación de antigüedad cubre el botín de monstruo. Los ítems tirados por personajes conservan su tratamiento anterior dentro del mismo mapa.
- **Caída reservada con la base sin responder.** Sigue a la vista, aun pasada su vida, hasta conocer el resultado de la recogida. Nadie más puede pedirla.
- **Personaje eliminado durante la recogida.** Si la base confirma que el personaje ya no existe, se cierra la sesión. Un rechazo confirmado deja el botín disponible hasta su vencimiento. Si la escritura se confirmó o queda en duda, el mundo retira el botín.
- **Lugares del suelo.** Los 300 lugares de cada mapa se comparten con lo que tiran los jugadores: con el piso lleno de botín no entra una tirada, y al revés.
- **Reconexión con la recogida en vuelo.** La recogida se guarda o no igual, pero la respuesta solo va a la misma partida. Quien reconecta ve el inventario guardado al entrar, sin respuesta a su pedido.
- **Costo por recogida.** Una recogida normal pide un identificador, guarda la operación y lee el inventario. Si se pierde la respuesta a la escritura, el mundo consulta el recibo y puede necesitar otra lectura. El vencimiento recorre en cada vuelta todo lo que hay en el piso.

## Identidad y persistencia

El botín conserva en memoria su identidad, las propiedades sorteadas y los dos vencimientos. La clave que manda el cliente puede volver a usarse para otra caída. Si otra operación tiene ocupada la sesión, el servidor rechaza la recogida en el momento y el jugador puede volver a pedirla. Al aceptar el pedido, el servidor solicita la reserva al hilo del mundo antes de esperar el guardado del desgaste o el identificador de operación de la base.

La reserva es exclusiva y corresponde a una sola caída. Si se tomó a tiempo, la operación puede terminar después del vencimiento. Un pedido nuevo en el instante de vencimiento se rechaza.

El servidor guarda el ítem o el Zen y el recibo de la operación en la misma transacción. Una confirmación de la escritura sigue siendo válida aunque se purgue el recibo. Si se pierde la respuesta, el servidor espera a que termine la transacción y consulta el recibo. Ante un rechazo confirmado devuelve la caída al piso con los plazos originales.

Si faltan tanto la respuesta como el recibo, el servidor compara el inventario guardado con el anterior al pedido. Solo devuelve la caída al piso si ambos coinciden y pasaron menos de 12 horas desde el intento, la mitad del plazo mínimo de conservación de recibos. Si todavía hay dudas, retira la caída, registra el caso y cierra la sesión para evitar un segundo cobro. Esto puede dejar sin botín a quien no llegó a cobrarlo. Ver las [pruebas de recogida](../../../apps/mu-world/src/server/tests/entry/loot.rs).

Al confirmar la recogida, el mundo pone el aviso del ítem o del saldo guardado en la cola de la conexión que hizo el pedido. Lo hace antes de permitir la siguiente operación de inventario. Si el personaje muere mientras recoge Zen, esa conexión recibe primero el saldo con el crédito y después el saldo con la penalización. Si la muerte le quita el ítem recién recogido, el cliente ve primero el alta y después la baja de la misma casilla.

Si el ítem vence sin recogida o el mundo se reinicia, la caída generada se descarta. Los ítems que un jugador saca de su inventario y tira al piso conservan el mismo UUID y la transferencia confirmada de [#130](https://github.com/GenmuOnline/mu-server/pull/130).

## Tareas y comprobaciones

- [x] **Resolver la configuración.** Probar dos mundos de la misma generación con modos de acceso distintos. Verificar 30 y 60 segundos para equipo normal y Excelente en el perfil 1.02i. Probar una regla Excelente y un ajuste de ítem especial que coincidan, incluida la herencia de un plazo que la regla especial omite. Rechazar vida cero, prioridad mayor que la vida, prioridad positiva con acceso público y una clave de catálogo inexistente.
- [ ] **Aplicar los dos plazos.** Con un reloj controlado, comprobar a 29,999 s, 30 s, 59,999 s y 60 s qué ocurre con el personaje premiado, su grupo y un tercero. Probar los tres modos, al personaje sin grupo y prioridad igual a vida total. Comprobar que el vencimiento retira la caída y que los observadores ven su desaparición.
  La [tarea 28](2026-12-22-etapa-4-combate.md#28-compartir-el-botín-del-grupo) cubre los plazos y el
  acceso por grupo con equipo inyectado. La activación del catálogo de botín se comprueba en E10.
  Cambiar los plazos de botín requiere reiniciar el mundo.
- [ ] **Confirmar una sola recogida.** Probar dos pedidos sobre la misma caída, una recogida reservada antes del vencimiento y un pedido nuevo al cumplirse. Cortar el mundo antes de confirmar y comprobar que la caída generada queda fuera del inventario. Cortarlo después y comprobar que el ejemplar con sus opciones ya está guardado, que el reintento devuelve el resultado original y que un vencimiento atrasado no retira un ítem recogido.
  Los dos cortes del mundo se prueban con el enganche del sorteo; hoy los cubren una escritura que falla, un commit tardío y una desconexión.
