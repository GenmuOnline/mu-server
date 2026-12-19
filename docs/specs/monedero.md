# Sistema de economía y monedero

**Estado.** Propuesta de diseño para revisar antes de definir el esquema y el primer cambio de código.

## Objetivo

Cada mundo puede participar en una economía propia o compartirla con otros mundos que el operador elija. Un módulo común gestiona las monedas y sus operaciones para eventos, tiendas, comercio y acreditaciones confirmadas. Cada moneda define quién tiene el saldo, por ejemplo una cuenta o un personaje. Una versión puede ofrecer Zen, puntos de cuenta o ambos, con las reglas de la generación y los ajustes del mundo.

## Referencia de OpenMU

- El Cash Shop de Season 6 usa tres saldos por cuenta. WCoin C, WCoin P y Goblin Points tienen sus propios valores y se muestran en campos separados del cliente. El producto comprado o regalado queda en el depósito de la tienda hasta reclamarlo. [Cash Shop](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/docs-website/docs/server-features/cash-shop.md)
- Una web o un proveedor puede crear una acreditación. OpenMU conserva su origen, motivo y referencia, y reutiliza la acreditación si la referencia ya se registró para la misma cuenta. El GameServer aplica las acreditaciones pendientes. También hay una regla configurable que entrega Goblin Points por tiempo jugado. [API de acreditaciones](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/docs-website/docs/admin-panel/authentication.md#granting-cash-shop-coins) · [Regla por tiempo jugado](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/CashShop/GoblinPointsForPlayTimePlugIn.cs)
- La tienda personal puede cobrar en monedas de cuenta mediante un plugin y una autorización por moneda. El comprador paga y el vendedor recibe esa misma moneda. OpenMU documenta esta modalidad para MuMain y conserva los precios en Zen en la tienda personal del cliente original de Season 6. [Monedas de la tienda personal](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/docs-website/docs/server-features/player-shop-currencies.md)
- En una venta con monedas de cuenta, OpenMU guarda de inmediato el débito del comprador. El crédito del vendedor se persiste en su guardado regular. [Liquidación de monedas de cuenta](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/PlayerShopCurrencies/AccountCoinShopCurrencyExchange.cs)

## Referencia de los emuladores de WoW

- **TrinityCore 3.3.5.** El oro, los puntos de arena y el honor se guardan en `characters`. El banco personal tiene operaciones de depósito y retiro de objetos en el servidor del juego. [Saldos de personaje](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/sql/base/characters_database.sql#L1340-L1400) · [Banco personal](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/game/Handlers/BankHandler.cpp#L60-L133)
- **TrinityCore moderno.** La tabla `character_currency` identifica el saldo por personaje y moneda. El catálogo tiene campos para máximos y condiciones de entrega. `ModifyCurrency` consulta esos datos y aplica por separado el máximo de saldo y el de ganancia semanal. En la revisión consultada, el depósito y retiro de dinero del banco de cuenta y el traslado de monedas entre personajes figuran como operaciones sin implementar. [Saldos](https://github.com/TrinityCore/TrinityCore/blob/c9f1b734b07c292a275cd8ca313db1e5f6f352da/sql/base/characters_database.sql#L744-L760) · [Catálogo](https://github.com/TrinityCore/TrinityCore/blob/c9f1b734b07c292a275cd8ca313db1e5f6f352da/src/server/game/DataStores/DB2Structure.h#L1445-L1462) · [Aplicación de topes](https://github.com/TrinityCore/TrinityCore/blob/c9f1b734b07c292a275cd8ca313db1e5f6f352da/src/server/game/Entities/Player/Player.cpp#L7069-L7151) · [Registro de operaciones](https://github.com/TrinityCore/TrinityCore/blob/c9f1b734b07c292a275cd8ca313db1e5f6f352da/src/server/game/Server/Protocol/Opcodes.cpp#L152-L153) · [Traslado de moneda](https://github.com/TrinityCore/TrinityCore/blob/c9f1b734b07c292a275cd8ca313db1e5f6f352da/src/server/game/Server/Protocol/Opcodes.cpp#L1150)
- **AzerothCore.** Una oferta de vendedor puede exigir oro, honor, arena y objetos. El comercio de personajes de la misma base guarda los dos inventarios y saldos de oro en una transacción. La compra inmediata en la casa de subastas incorpora sus entregas por correo a la transacción. La ruta de comercio entre bases distintas guarda a cada participante por separado. [Costos del vendedor](https://github.com/azerothcore/azerothcore-wotlk/blob/b1c8ab2ff83967a0fd9b06af33e310e77cc6a975/src/server/game/Entities/Player/Player.cpp#L10959-L10992) · [Comercio](https://github.com/azerothcore/azerothcore-wotlk/blob/b1c8ab2ff83967a0fd9b06af33e310e77cc6a975/src/server/game/Handlers/TradeHandler.cpp#L699-L716) · [Subastas](https://github.com/azerothcore/azerothcore-wotlk/blob/b1c8ab2ff83967a0fd9b06af33e310e77cc6a975/src/server/game/Handlers/AuctionHouseHandler.cpp#L591-L631)
- **Banco de gremio.** TrinityCore gestiona depósitos y retiros de dinero con un saldo del gremio, permisos de retiro y un registro propio. Es una modalidad de uso con sus propias reglas de titularidad. [Banco de gremio](https://github.com/TrinityCore/TrinityCore/blob/c9f1b734b07c292a275cd8ca313db1e5f6f352da/src/server/game/Guilds/Guild.cpp#L2040-L2123)

## Referencias de Tibia, EVE Online y otros juegos

- **Tibia · The Forgotten Server.** El mercado cobra una comisión con mínimo y máximo, y toma el oro de lo que lleva el personaje y de su saldo bancario. Al comprar una oferta de venta, el vendedor recibe el oro en su banco aunque esté desconectado. [Publicación de ofertas](https://github.com/otland/forgottenserver/blob/2beaf08038b49bd4b428bd53a2cffa80279253a9/src/game.cpp#L5374-L5426) · [Crédito al vendedor](https://github.com/otland/forgottenserver/blob/2beaf08038b49bd4b428bd53a2cffa80279253a9/src/game.cpp#L5642-L5647)
- **Tibia · Canary.** Según la oferta, la tienda cobra del saldo normal o admite combinarlo con el transferible. El envío a otra cuenta exige saldo transferible. Para una deducción combinada, la base comprueba y descuenta ambos saldos en una transacción y puede registrar cuánto tomó de cada uno. [Política de tienda](https://github.com/opentibiabr/canary/blob/337610965a5b3466dd99f3bb1507b9ad04731607/data/libs/gamestore/player.lua#L273-L294) · [Envío entre cuentas](https://github.com/opentibiabr/canary/blob/337610965a5b3466dd99f3bb1507b9ad04731607/data/libs/gamestore/parsers.lua#L101-L129) · [Deducción combinada](https://github.com/opentibiabr/canary/blob/337610965a5b3466dd99f3bb1507b9ad04731607/src/account/account_repository_db.cpp#L169-L218)
- **EVE Online · ESI.** La API histórica distingue ISK por personaje o división corporativa y puntos de lealtad por personaje y corporación otorgante. Una oferta de canje puede pedir puntos de lealtad, ISK y objetos. El diario vincula los movimientos con su motivo y distingue recompensas, comisiones, ventas y garantías de mercado. La guía de ESI identifica un mercado global de PLEX. [Especificación histórica](https://github.com/esi/esi-swagger-specs/blob/1a8b4e3381d1a0028472f74cf31b8efd1e774fbd/latest/swagger.json) · [Tipos de movimientos](https://github.com/esi/eve-glue/blob/2b6471f43967cbfd6bd89392d5825bcaaff0a241/eve_glue/wallet_journal_ref.py#L8-L51) · [Mercado global de PLEX](https://github.com/esi/esi-docs/blob/a7d5ffc555711dd7a8a76f8c5e38c6bceed5abe3/docs/guides/id-ranges.md#L68-L72)
- **EVE Online · EVEmu Crucible.** Este emulador de una expansión anterior separa la garantía de una orden de compra de la comisión y devuelve la garantía restante al cancelar. [Publicación](https://github.com/EvEmu-Project/evemu_Crucible/blob/f55b488a006e3090470d3b481aee47a1d7a0dade/src/eve-server/market/MarketProxyService.cpp#L287-L345) · [Cancelación](https://github.com/EvEmu-Project/evemu_Crucible/blob/f55b488a006e3090470d3b481aee47a1d7a0dade/src/eve-server/market/MarketProxyService.cpp#L685-L701)
- **Ragnarok Online · rAthena.** El Cash Shop usa Cash Points y Kafra Points de cuenta. Los NPC de puntos pueden usar una variable de cuenta o personaje. Los canjes declarados en YAML admiten un costo de Zeny y objetos que deben entregarse. [Tipos de tienda](https://github.com/rathena/rathena/blob/1c3305835acb7387463b9e1395c2b58082bc8a1b/doc/script_commands.txt#L330-L374) · [Catálogo de canjes](https://github.com/rathena/rathena/blob/1c3305835acb7387463b9e1395c2b58082bc8a1b/npc/barters.yml#L25-L53)
- **Guild Wars 2 · ArenaNet.** Los ejemplos históricos de su API separan los saldos de cuenta identificados por moneda del catálogo consultable en distintos idiomas y de las entregas pendientes del mercado. [Monedero](https://github.com/arenanet/api-cdi/blob/cd41bf43afe4c3f900a40c227be2c0de3214e6b9/v2/account/wallet.js#L1-L15) · [Catálogo](https://github.com/arenanet/api-cdi/blob/cd41bf43afe4c3f900a40c227be2c0de3214e6b9/v2/currencies.js#L1-L18) · [Entregas](https://github.com/arenanet/api-cdi/blob/cd41bf43afe4c3f900a40c227be2c0de3214e6b9/v2/commerce/delivery.js#L1-L19)

## Diseño propuesto

Una moneda universal simplifica la operación cuando todos los mundos comparten precios y reglas de emisión. Un monedero distinto por integración aísla cada sistema, aunque obliga a conciliar recompensas de eventos, compras y saldos de tienda entre servicios. La propuesta centraliza las operaciones económicas y permite ofrecer monedas y reglas diferentes por generación, perfil y mundo.

- **Identidad y alcance.** El saldo se identifica por economía, clave estable de moneda y titular. La moneda define si el titular es una cuenta o un personaje. La generación aporta los valores de base, el perfil define la variante de juego y el mundo elige los ajustes que le corresponden. Para compartir saldo, dos mundos seleccionan explícitamente la misma economía y comparten el significado de sus monedas y titulares. Pueden ofrecer usos distintos de una moneda según su política y su cliente. Cambiar el nombre visible o deshabilitar una tienda conserva el saldo y su historial. Cambiar una moneda de titular o trasladar saldos a otra economía requiere una migración explícita.
- **Fuentes.** Una recompensa de evento tiene la identidad de la entrega al jugador. Una compra o donación usa la referencia del pago confirmado por su integrador. MUna puede proponer una moneda y un importe dentro del catálogo del mundo. Rust aplica la misma validación para MUna, el operador y las tiendas. [Contratos de MUna](muna.md)

### Módulo económico y acceso al banco

La primera implementación vive como un módulo interno de `mu-world`. `content` resuelve el catálogo y las políticas por generación, perfil y mundo. `storage` confirma en PostgreSQL los saldos, los recibos y las entregas. Los mundos que comparten una economía coordinan sus operaciones en la misma base. Esto permite incluir en una transacción el saldo y el ítem que se compra o intercambia. [Arquitectura del servidor](arquitecturas.md#cómo-se-ve-la-d)

Un NPC bancario, una tienda o una vista del cliente pueden usar ese mismo contrato para consultar el saldo y para las operaciones que cada interfaz habilita. Se evaluaría un proceso separado si aparece una necesidad concreta de despliegue, como conectar economías con bases de datos independientes. Ese caso exigiría definir cómo se confirma o recupera una transferencia entre ambas bases antes de habilitarla.

### Saldos existentes y reglas de emisión

- **Zen de personaje.** El saldo actual se guarda en `characters.zen` y las transferencias de inventario ya pueden actualizarlo en su transacción. Su incorporación al contrato económico debe usar esa misma fuente de saldo y preservar los paquetes del perfil y las operaciones con inventario y baúl. La primera entrega del monedero introduce las monedas de cuenta. La integración de Zen se verifica como un paso aparte antes de delegar sus cobros al módulo. [Modelo de personajes](../../crates/storage/migrations/0003_characters_sessions.sql) · [Operaciones de inventario](../../crates/storage/src/operations.rs)
- **Límites por moneda.** Un perfil puede declarar un máximo de saldo y, de forma independiente, un límite a lo ganado por una fuente en un período. Cuando se alcance un tope, la regla de premio define si rechaza la acreditación o entrega solo el importe disponible. El recibo registra el importe confirmado. Una compra requiere cubrir el importe completo.
- **Precios compuestos y reservas.** Una tienda futura puede pedir Zen, puntos y un objeto en una misma compra. El objeto conserva su identidad en el inventario y se liquida junto con los saldos. Una subasta puede usar el mismo contrato para reservar fondos y registrar su entrega. La primera entrega se prueba desde la consola con saldos y operaciones registradas.

### Activación y compatibilidad por versión

La generación aporta la configuración base del monedero. El perfil de juego puede ajustarla para una variante original o personalizada. El mundo hereda esos valores y puede activar o desactivar el sistema, reemplazar su catálogo y elegir qué operaciones y canales habilita. Si ningún nivel declara activación, el monedero queda apagado. La política resuelta declara las fuentes de cada moneda, sus destinos y las reglas de comercio o canje aplicables.

El perfil de protocolo declara las capacidades comprobadas para esa compilación y región del cliente y distingue las variantes personalizadas de la edición original. Un adaptador de tienda nativa mapea las monedas del catálogo a los campos que muestra el cliente y valida que sus importes y productos se puedan representar. Una generación también puede ofrecer puntos mediante un NPC o comandos con los mensajes que ese cliente entiende. Si el mundo exige una interfaz que el perfil elegido todavía no admite, la configuración se rechaza antes de publicar la oferta. [Perfiles de protocolo](protocolos-por-version.md)

| Combinación | Configuración propuesta |
|---|---|
| 1.02i de referencia | Monedero apagado por defecto. La compatibilidad de una tienda nativa queda sujeta a evidencia del cliente concreto. |
| 1.02i personalizado | Monedero activo con puntos de eventos y canjes por NPC o comandos cuando esas interacciones estén verificadas. |
| Season 6 con Cash Shop | El perfil mapea WCoin C, WCoin P y Goblin Points a las monedas de la economía. El mundo decide si ofrece la tienda y qué usos habilita para cada moneda. |
| Otro cliente antiguo, moderno o propio | El perfil declara sus monedas visibles, mecanismos de consulta y compra y límites de representación. El mundo elige las operaciones disponibles dentro de esas capacidades. |

El interruptor del monedero controla los puntos y canales adicionales. La generación sigue definiendo sus monedas nativas, como Zen. Al apagar el monedero en un mundo se retiran sus accesos y se rechazan sus operaciones nuevas. Los movimientos confirmados conservan sus efectos, y los saldos y el historial sobreviven a la desactivación. Los demás mundos de la misma economía aplican su propia política. Al reactivar se usa el saldo confirmado disponible en esa economía.

### Confirmación e historial

- **Acreditación sin sesión activa.** PostgreSQL confirma el saldo de la cuenta aunque el jugador esté desconectado. Cualquiera de los mundos de la misma economía puede leer el saldo confirmado al abrir la tienda o consultar el monedero.
- **Una sola confirmación por operación.** La acreditación externa se identifica por el emisor y su referencia de pago. La clave se resuelve antes de seleccionar el saldo a modificar. Dos avisos idénticos recuperan el mismo resultado, incluso desde mundos distintos. Si se reutiliza la referencia con otra cuenta, economía, moneda o importe, el servidor informa el conflicto. Un premio de evento usa una clave estable para esa entrega y el mismo mecanismo de reintento.
- **Compra indivisible.** Los saldos usan unidades enteras. El servidor valida la moneda, el importe, el saldo y la oferta actuales dentro de la transacción. Una venta entre jugadores confirma el débito del comprador, el crédito del vendedor, el traspaso del ítem y el recibo juntos. Si dos mundos compiten por el mismo saldo, PostgreSQL serializa las escrituras sobre ese saldo y vuelve a comprobar los fondos después de la espera. Cuando se bloquean varios saldos, se usa un orden estable. [Transacciones de ítems y Zen](planes/2026-12-17-etapa-3-items-y-guardado.md#10-una-transacción-por-movimiento)
- **Cambios de precio o política.** Si el precio, la moneda o el producto cambiaron después de mostrar la oferta, el comprador recibe la oferta vigente y debe confirmarla de nuevo. Los movimientos ya confirmados conservan los valores con los que se ejecutaron.
- **Ajustes trazables.** El operador puede consultar una operación por referencia y ver su resultado. Un ajuste autorizado se registra con su motivo como un movimiento nuevo vinculado al original. Si hay dudas tras perder la respuesta, el servidor busca el recibo con la misma referencia antes de volver a aplicar la operación.

### Permisos de uso por moneda

| Operación | Ejemplo | Política propuesta |
|---|---|---|
| Compra al servidor | Gastar 50 puntos de evento en un NPC | El mundo habilita esa moneda para la tienda. |
| Venta entre jugadores | Pagar 100 créditos por la espada de otro jugador | Permiso por moneda y modalidad, desactivado por omisión como en la tienda personal de OpenMU. |
| Regalo de un producto | Pagar un paquete para entregárselo a otra cuenta | El producto admite regalo y la tienda acepta la moneda. |
| Envío de saldo | Pasar 20 puntos a otra cuenta sin un ítem a cambio | Capacidad independiente, prevista para una entrega posterior con autorización por moneda. |
| Conversión de moneda | Canjear 10 puntos de evento por un crédito | Ruta explícita con tasa, redondeo y límites configurados. Las dos cantidades se confirman juntas. |

La conversión y el envío directo quedan desactivados en la propuesta inicial. Comprar o vender con una moneda y regalar un producto tienen reglas independientes. El plan puede incorporar conversiones en una economía sin habilitarlas en las demás.

### Extensiones para monedas restringidas y mercados

La primera entrega conserva un saldo por moneda y titular. Si un perfil admite distintas restricciones dentro de una moneda visible, sus operaciones pueden validar saldos separados. Por ejemplo, una cuenta tiene 60 Créditos de eventos y 40 Créditos transferibles. Una tienda puede admitir los 100 si su política acepta ambos. Un envío a otra cuenta solo puede usar los 40 transferibles. La oferta define cuáles acepta y en qué orden los utiliza. El recibo guarda el importe tomado de cada saldo. Los puntos canjeables solo en la tienda de un evento pueden declararse desde el comienzo como una moneda propia con ese uso.

Cuando se incorpore un mercado de órdenes, publicar una compra reservará los fondos necesarios en el mismo módulo que mantiene el saldo disponible. Si una cuenta tiene 1.000 Zen y reserva 700, puede gastar los 300 restantes. Al ejecutar la orden se consume la parte correspondiente de la reserva. Una cancelación o vencimiento devuelve el remanente una sola vez. Si el mundo cobra una comisión, esta se registra como un movimiento separado. Una oferta de venta mantiene el ítem bajo custodia hasta que se complete o se cancele.

El diario debe permitir responder cuánto se emitió por eventos y compras, cuánto se gastó en tiendas o comisiones y cuánto se transfirió entre titulares. Los informes agregados y las estadísticas de precios del mercado pueden construirse a partir de esos movimientos y de las ventas confirmadas cuando existan.

## Entregas propuestas

1. **Núcleo del monedero.** Cargar el catálogo y la activación por generación, perfil de juego y mundo. Consultar saldos y acreditar o debitar mediante una operación de operador en un entorno de prueba. Verificar activación y desactivación, acreditaciones sin sesión, reintentos, saldo insuficiente y dos mundos que comparten o aíslan el saldo. Aprobar el esquema antes de implementar la persistencia.
2. **Eventos y tienda.** Integrar un premio de evento y una compra con una moneda configurable. Probar desconexión y respuesta perdida al confirmar, además de un fallo de entrega que conserve el saldo. Exponer las reglas de premio mediante un contrato de MUna cuando el evento tenga el contexto necesario.
3. **Comercio y adaptadores.** Agregar venta en tienda personal con monedas de cuenta para un perfil compatible, y Cash Shop según el cliente y su catálogo. Validar con el cliente real cada modalidad habilitada. Integrar las operaciones de Zen mediante su saldo existente. Incorporar regalo, pago externo o conversión como operaciones separadas cuando estén definidas sus reglas.

### Casos de aceptación

| Caso | Resultado esperado |
|---|---|
| Una cuenta desconectada recibe 500 puntos y luego entra por otro mundo de la misma economía. | Su consulta devuelve los 500 puntos. |
| Dos avisos del mismo pago de 500 llegan a mundos distintos. | Se aplican 500 puntos una sola vez. Ambos avisos recuperan el mismo recibo. |
| Un aviso usa la misma referencia de pago con otra cuenta. | Se rechaza el conflicto y quedan registrados los valores del pago original. |
| Dos compras de 400 compiten por un saldo de 500. | Una se confirma y deja 100. La otra falla por saldo insuficiente. |
| Se corta la conexión durante una venta entre jugadores. | Al reenviar la operación se recupera el recibo confirmado o se ejecuta la venta una sola vez. El ítem y ambos saldos corresponden al mismo resultado. |
| Se deshabilita una moneda de la tienda de un mundo. | Se rechazan las compras nuevas con esa moneda allí. El saldo y los movimientos siguen disponibles en su economía. |
| Dos mundos de una misma generación difieren en la activación del monedero. | El mundo activo ofrece los canales elegidos. El otro conserva el flujo nativo de Zen y recupera el saldo compartido de puntos al reactivar el monedero. |
| Un mundo 1.02i personalizado habilita un NPC. Otro exige Cash Shop nativo para el mismo cliente. | El primero usa los mensajes comprobados del perfil. La configuración del segundo se rechaza si falta la capacidad nativa. |
| Dos perfiles de cliente conectan a mundos de una misma economía y muestran una misma moneda de forma distinta. | Ambos consultan el mismo saldo. Cada uno recibe la representación y las operaciones compatibles con su cliente. |
| Una cuenta tiene dos personajes y recibe un premio de cuenta seguido de un crédito de Zen a uno de ellos. | Ambos personajes pueden consultar el premio de cuenta. Solo el personaje seleccionado recibe el Zen. |
| Un evento entrega 50 puntos a quien ya ganó 480 de un tope semanal de 500. | Con la política de acreditación parcial, el recibo informa los 20 puntos acreditados. Un precio de tienda siempre exige el importe completo. |

Antes de integrar pagos externos queda por definir el tratamiento de devoluciones y el caso en que los puntos ya se hayan gastado.

### Casos de aceptación de las extensiones

| Caso | Resultado esperado |
|---|---|
| Una cuenta tiene 60 Créditos de eventos y 40 transferibles. Intenta enviar 50 a otra cuenta. | Se rechaza el envío. Una tienda que admite ambos saldos puede cobrar 80 si la compra es válida. El recibo indica cuánto tomó de cada saldo según la política de la oferta. |
| Una orden reserva 700 Zen. Ejecuta 200 y luego recibe dos veces el pedido de cancelación. | Se liberan 500 Zen una sola vez. Los 200 ejecutados conservan su destinatario y su recibo. |
