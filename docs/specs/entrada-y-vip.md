# Entrada, VIP y cola

2026-12-16. Lo que empieza con «~» es inferido.

## Qué decidió el usuario
1. **Por ahora, el enfoque de OpenMU,** para la entrada y para el VIP.
2. **A futuro, un canal como el Gold Channel de Webzen:** con tiempo, a la vista en la selección de personajes.
3. `mu-login` administra todos los servidores: lista, reparto de carga y, quizás más adelante, una cola.

## Cómo queda

### Entrar
1. `mu-login` da la lista, igual para todos, con la carga de cada servidor.
2. El jugador elige, y `mu-login` contesta IP y puerto.
3. El cliente manda cuenta y contraseña **a `mu-world`**.
4. `mu-world` comprueba, en este orden: contraseña, bloqueo, si ya está conectada, **el permiso que pide el servidor**, y el cupo.
5. Si falta el permiso, lo rechaza. Una fila `administrator` de `account_roles` que alcance al mundo permite entrar sin el paquete requerido.

**El servidor VIP lo ven todos,** y el que no es VIP se entera después de la contraseña. Pasa lo mismo en OpenMU, con todas las versiones de cliente: el orden es del cliente.

### VIP
Un permiso en la cuenta identifica el paquete, el mundo si tiene alcance local y su intervalo de vigencia. V1 lo guarda en [`account_vip_grants`](../../crates/storage/migrations/0009_account_vip_grants.sql).

- Vale para todos los personajes de la cuenta. El permiso de entrada y los bonos se resuelven por separado.
- **Renovación de un mismo paquete.** Cada permiso tiene fecha de inicio. Renovar un VIP de 30 días antes de su vencimiento da 60 días seguidos con el mismo beneficio. En OpenMU, dos concesiones simultáneas de VIP 1 aportan VIP 2 durante el período que comparten.

### Beneficios por mundo

**Propuesta.** VIP es un nombre para paquetes configurables. La concesión de cuenta tiene una clave estable, origen y vigencia. El alcance indica en qué mundos rige. El mundo resuelve por separado el permiso de entrada y los beneficios de juego. El mismo derecho puede aportar XP en un mundo y abrir una puerta en otro. La regla de renovación consecutiva de la membresía sigue descrita en [VIP](#vip).

#### Catálogo de paquetes VIP

El administrador elige cuántos paquetes ofrece mediante una lista en TOML. La generación puede declarar un catálogo base, el perfil VIP (`world.vip_profile`) puede adaptarlo y cada mundo puede sobrescribirlo. Si se omite la lista, se hereda el catálogo. Una lista presente lo reemplaza y una lista vacía deja al mundo sin paquetes VIP. Cada paquete tiene una clave estable, un nombre visible y los efectos o permisos que ese mundo le asigna. El orden de la lista no le da jerarquía. Si el mundo exige un rango o paquete para entrar, lo declara expresamente. Los derechos ausentes del catálogo local conservan su vigencia y se pueden usar en otros mundos donde correspondan.

Por ejemplo, un perfil VIP para 1.02i puede ofrecer solo `gold`, que da XP ×1,20 y acceso a su canal. Un mundo del mismo perfil puede ofrecer también `hunter`, que da un bono de caída. Si una cuenta tiene ambos derechos vigentes y aplicables en ese mundo, recibe los dos efectos durante el cruce de fechas. Al vencer `hunter`, conserva `gold`. Si renueva `gold`, la nueva vigencia empieza al terminar la anterior. Si el administrador quiere otorgar otra concesión de `gold` en paralelo, el mundo debe permitir ese solapamiento expresamente y declarar cómo resuelve cada efecto compartido.

#### Resolución de efectos

| Configuración del mundo | Ejemplo |
|---|---|
| Tabla de rangos en TOML | Gold durante 30 días concede XP ×1,20 y permite entrar en el mundo que exige ese rango. |
| Buff temporal | Un consumible concede durante 30 minutos XP ×1,25 y multiplica por 1,10 la probabilidad de que un monstruo deje un ítem. Una tasa del 20 % pasa al 22 %. El reparto de piezas dentro del grupo, las cajas y los premios tienen sus propios efectos. |
| Regla condicional de MUna | Un mundo aplica un bono del catálogo si el jugador tiene Gold vigente y está activo el festival. Otro mundo puede resolver los mismos derechos con su tabla fija. |

PostgreSQL es la fuente de los derechos confirmados. `mu-world` resuelve los efectos vigentes al entrar, al cambiar una concesión, al empezar o vencer un intervalo, al cambiar una condición de la regla o al publicar una revisión. Cada recompensa consulta esa vista y su próximo vencimiento. Una concesión hecha por la consola del mismo mundo rige de inmediato; la hecha por otro proceso rige desde el próximo guardado. Si la lectura falla al entrar, el personaje entra sin bono y la relectura del guardado lo corrige. MUna puede proponer efectos tipados o sus parámetros permitidos. Rust valida su alcance, límite y acumulación, y aplica la recompensa. La presentación del buff depende de los avisos o íconos que soporte el perfil.

La acumulación entre fuentes distintas se define por efecto. Se puede elegir el mayor bono o una suma con tope. Quedan por acordar la atribución del botín de grupo, los efectos que se midan por tiempo jugado y qué pasa si un derecho vence dentro de un mundo que lo exige. [Etapas de integración](planes/2026-12-18-muna.md#beneficios-por-mundo)

#### Configurar y operar el catálogo

En `generation.toml`, en el perfil VIP o en el archivo de ajustes del mundo, la misma lista puede contener tantos paquetes como haga falta. Los valores del ejemplo son porcentajes adicionales sobre la base.

```toml
[vip]
experience_stacking = { sum_cap_percent = 50 }
item_drop_stacking = "max"
packages = [
  { key = "gold", name = "Gold", experience_bonus_percent = 20 },
  { key = "hunter", name = "Hunter", item_drop_bonus_percent = 10 },
]
```

`world.vip_profile` selecciona el perfil VIP mediante una ruta relativa al archivo de `mu-world`. El perfil de juego (`world.game_profile`) rechaza la tabla `[vip]`. `world.content_settings` puede sobrescribir su lista. Si se omite la regla de un efecto, se hereda. El valor inicial es `"max"`. Para abrir un mundo a cualquiera, omití `world.required_vip`. Para exigir un paquete, indicá su clave con `required_vip = "gold"` dentro de `[world]`. También entran las cuentas con una fila `administrator` en `account_roles`, global o para ese mundo. Se comprueba antes de elegir personaje. Esa fila solo da la excepción de entrada. Un nivel de administrador en el personaje tampoco da esa excepción.

Este ejemplo habilita la excepción de admisión para la cuenta `Operator` en todos los mundos. Para limitarla a un mundo, reemplazá `NULL` por su número.

```sql
INSERT INTO account_roles (account_id, world_id, role, granted_by)
SELECT id, NULL, 'administrator', 'console'
FROM accounts
WHERE lower(login_name) = lower('Operator')
ON CONFLICT (account_id, world_id) DO UPDATE
SET role = EXCLUDED.role, granted_by = EXCLUDED.granted_by
RETURNING account_id, world_id, role;
```

Si ya hay una fila para la cuenta en ese alcance, la sentencia la actualiza. Comprobá que devuelva la cuenta y el alcance esperados.

En la consola local de `mu-world`, `vip grant Nora gold 30` agrega 30 días en ese mundo. Si `gold` ya tiene una vigencia activa o programada en el mismo alcance, el período nuevo empieza cuando termina el último. `vip grant Nora gold 30 global` concede el paquete en los mundos que lo ofrecen. Cuando coinciden una renovación global y una del mundo para el mismo paquete, los dos períodos conservan sus fechas y cuentan como un solo aporte al bono. Para que una concesión sume aparte, usá `vip grant Nora gold 30 world overlap` y habilitá `allow_overlap = true` en ese paquete.

`vip status Nora` muestra los períodos activos y programados que aplican al mundo, además de los bonos que resultan de los paquetes vigentes. Los períodos se guardan en PostgreSQL y se evalúan con un inicio incluyente y un fin excluyente. Cada día concedido equivale a 24 horas. Para los bonos en juego, el mundo traslada el resto de vigencia a su reloj monotónico desde el inicio de la lectura, y el comienzo de un permiso futuro desde que recibe la respuesta. La muestra de PostgreSQL cae entre esos instantes. Una lectura lenta puede acortar la vigencia observada, incluso entre dos permisos consecutivos.

V1 controla el ingreso y permite consultar los bonos calculados desde la consola. Al resolver cada muerte de monstruo, los bonos fijos de XP y de botín se suman a las tasas respectivas del mundo, según la [decisión de la etapa 4](planes/2026-12-22-etapa-4-combate.md#decisiones). Los avisos durante la partida y la integración con MUna quedan para V2 y V3.

### A futuro: canal con tiempo
Usa el mismo permiso, así que **no hay que rehacer nada**. Se agregan dos cosas:
- **El aviso en la selección de personajes:** «VIP: quedan 12 días». El primer aviso `0D` de tipo 1 que llega ahí se dibuja en la franja de esa pantalla.
- **Qué pasa al vencer adentro.** El de Webzen desconecta. OpenMU saca las ventajas y lo deja seguir hasta que salga.

## De dónde sale

### OpenMU (`7dd03ea`)
- **No es un buff que se vea.** Es `AccountAttributeGrant`: suma un valor mientras dura y lo saca al vencer (`AccountAttributeGrantPowerUps.cs`). No trae ícono ni aviso.
- La puerta es `GameServerDefinition.JoinRequirements`, y se mira solo al entrar (`LoginAction.cs:367`).
- Un permiso dado con el jugador adentro no se aplica hasta que vuelva a entrar con un personaje.
- **Los buffs con ícono son otra cosa: los «sellos» de Season 6,** ítems que se consumen (experiencia ×1,5 o ×2 por 30 minutos). Se cortan al salir del juego. No están atados al VIP.
- Trae datos para 0.75, 0.95d y Season 6. No trae 0.99b.
- Acepta un ticket de un solo uso emitido por una web, pero hace falta un cliente modificado.

### Gold Channel
- Ticket de 7 días que no queda en el inventario, más experiencia, más entradas a eventos, tiempo a la vista, y al vencer desconecta ([guía](https://muonline.webzen.com/en/gameinfo/guide/detail/37)). No se podía comprar otro con uno vigente ([2010](https://muonline.webzen.com/news/notices/887/faq-on-gold-channel?page=1)).
- **No encontré que se haya reemplazado por un buff.** Un [aviso del 3 de noviembre de 2026](https://muonline.webzen.com/en/news/notices/patch-note) todavía nombra los «Gold Channels».
- Conviven con los buffs: los sellos se suman a la experiencia del canal.

### Servidores privados
**[RosarioMU](https://rosariomu.com.ar/info), 0.99b, hace casi lo mismo que se quiere acá:** una sala con PK y otra sin, «mismo personaje y misma economía», y VIP de 30 días con más experiencia (x45 contra x35), más caída y más horas sin estar conectado. No dice cómo lo guarda. [MuGNN](https://mugnn.games/guide/lista-de-servidores-mugnn), 97j, tiene una sala solo para VIP, sin PvP.

Cinco guías, una muestra chica, en dos familias de textos casi iguales. El VIP es un nivel (gratis, plata, oro) con experiencia, caída, mezcla, baúles y a veces un mapa. Ninguna lo describe como un buff.

### Hoy en el repack
Un byte **del personaje** (`Quest`, byte 49) que da más puntos por nivel, no vence y nadie escribe. Aparte, `ConnectMember.txt`: hasta 60 cuentas por GameServer (`protocol.cpp:1318`).

## Qué permite el cliente 1.02i
Leído en el `main.exe` original (`2f16a9c6`). **No se probó jugando.**

- **La lista lleva la carga:** menos de 100 se puede elegir; de 100 a 127 avisa que está lleno y no entra; 128 o más no hace nada, útil para mantenimiento (a través de MuRet).
- **Esperar.** Después de la contraseña escribe «Verificando su cuenta» y «Por favor aguarde ...» (`0x6427d9`). El `0D` de tipo 1 escribe en el mismo lugar (`0x4c65d4` → `0x555190`), y la pantalla de login lo dibuja (`0x63553f`). Los renglones suben uno cada 150 pasos: hay que repetirlo. Ninguna lectura del estado de espera (`0x57678c0`) mira un tiempo.
- **Saltar a otra dirección sin contraseña** (`B1 00`, `0x412b30`): solo exige que ya se haya mandado la cuenta, no mira la pantalla. Un «aceptado» posterior lleva a la selección (`0x4e2ba9`, `0x634daf`). La traducción de mensajes de FoxAnti no toca `B1` ni `0D`.
- **Rechazar:** es un número, y el texto está en `Text.bmd`. El nuestro dice «Sua assinatura acabou» para el 10, y «Nenhuma alteracao» para el 9, que OpenMU usa para «nunca fue VIP» y no sirve. Se puede mandar antes un `0D` con un texto propio.
- **Íconos de buff:** no encontré que los tenga.

## Guardado para más adelante
- **Cola.** En AzerothCore y TrinityCore la lleva el mundo, en memoria, y la saltean los que tienen permiso. Acá puede ser igual: `mu-world` demora la respuesta a la contraseña y manda la posición. **Ojo:** con la carga en 100 el cliente no deja elegir el servidor, así que nadie llegaría a la cola. Si hay cola, la lista tiene que mostrar 99 como mucho (lo marcó Astra).
- **Que `mu-login` tome la contraseña,** como en WoW, y pase al jugador con `B1`. Serviría para que el VIP vaya solo a su servidor, sin estar en la lista. Primero hay que probarlo con el cliente. Haría falta un puerto por destino: en la segunda conexión el cliente no dice qué eligió (lo marcó Astra).
- **Repartir entre copias iguales** de un servidor: `mu-login` elige la dirección. Puede separar amigos, porque al elegir no se sabe quién es.
- **Todo el tráfico por un programa intermedio,** como [ToCloud9](https://github.com/walkline/ToCloud9). [AzerothCore](https://www.azerothcore.org/wiki/cluster-mode) lo llama experimental.

## Vías de otorgamiento

- **Concesión directa desde la consola.** El operador autorizado a manejar la consola de `mu-world` puede otorgar un paquete a una cuenta mediante `vip grant`. La operación usa el paquete, la duración y el alcance indicados y es gratuita para la cuenta. El acceso a esa consola se administra con los permisos del proceso en el host.
- **Solicitud tramitada por un administrador.** La cuenta solicita un paquete ofrecido por su servidor. Un administrador con permiso para tramitar solicitudes en ese ámbito presenta la operación y `mu-world` verifica los requisitos de la oferta. Cada generación, perfil VIP y mundo puede definir qué paquetes ofrece por esta vía, su vigencia y alcance, las condiciones de elegibilidad y si cobra puntos o créditos. Un canje con costo requiere la confirmación de la cuenta que aporta el saldo. [Canje de VIP y monedero](monedero.md#canje-de-vip)

Las dos vías usan los mismos derechos de cuenta y resuelven vigencias y renovaciones con las reglas del paquete. El diseño registra el origen, el beneficiario, el paquete, la vigencia y el alcance. Para una solicitud también registra quién la tramitó y vincula el recibo si hubo canje.

## Otras formas de VIP
De la [consulta a Astra](consultas/entrada-y-vip-astra.md): una sola fecha por cuenta, sin niveles; horas jugadas en lugar de días; un objeto equipado; por pertenecer a un gremio; por cantidad de usos. Con el permiso de arriba se puede hacer la primera sin cambiar nada.

## Qué falta decidir
1. Qué da el VIP además de la puerta: experiencia, caída, puntos por nivel.
2. Qué pasa si vence adentro del servidor VIP.
