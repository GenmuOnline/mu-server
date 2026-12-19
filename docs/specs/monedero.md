# Monedero de cuenta

**Estado.** Propuesta de diseño para revisar antes de definir el esquema y el primer cambio de código.

## Objetivo

Una cuenta tiene un monedero por economía. Una economía puede pertenecer a un solo mundo o ser compartida por mundos que el operador elija. Los eventos, las tiendas, los premios y las acreditaciones por compras o donaciones confirmadas usan las mismas operaciones de saldo. Cada economía puede ofrecer cero, una o varias monedas.

## Referencia de OpenMU

- El Cash Shop de Season 6 usa tres saldos por cuenta. WCoin C, WCoin P y Goblin Points tienen sus propios valores y se muestran en campos separados del cliente. El producto comprado o regalado queda en el depósito de la tienda hasta reclamarlo. [Cash Shop](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/docs-website/docs/server-features/cash-shop.md)
- Una web o un proveedor puede crear una acreditación. OpenMU conserva su origen, motivo y referencia, y reutiliza la acreditación si la referencia ya se registró para la misma cuenta. El GameServer aplica las acreditaciones pendientes. También hay una regla configurable que entrega Goblin Points por tiempo jugado. [API de acreditaciones](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/docs-website/docs/admin-panel/authentication.md#granting-cash-shop-coins) · [Regla por tiempo jugado](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/CashShop/GoblinPointsForPlayTimePlugIn.cs)
- La tienda personal puede cobrar en monedas de cuenta mediante un plugin y una autorización por moneda. El comprador paga y el vendedor recibe esa misma moneda. OpenMU documenta esta modalidad para MuMain y conserva los precios en Zen en la tienda personal del cliente original de Season 6. [Monedas de la tienda personal](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/docs-website/docs/server-features/player-shop-currencies.md)
- En una venta con monedas de cuenta, OpenMU guarda de inmediato el débito del comprador. El crédito del vendedor se persiste en su guardado regular. [Liquidación de monedas de cuenta](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/PlayerShopCurrencies/AccountCoinShopCurrencyExchange.cs)

## Diseño propuesto

Una moneda universal simplifica la operación cuando todos los mundos comparten precios y reglas de emisión. Un monedero distinto por integración aísla cada sistema, aunque obliga a conciliar recompensas de eventos, compras y saldos de tienda entre servicios. La propuesta usa un monedero central con un catálogo de monedas y una economía explícita por mundo. Así se puede ofrecer una sola moneda o varias con las mismas garantías de saldo e historial.

- **Identidad y alcance.** El saldo se identifica por cuenta, economía y clave estable de moneda. La generación aporta los valores de base, el perfil define la variante de juego y el mundo elige los ajustes que le corresponden. Para compartir saldo, dos mundos seleccionan explícitamente la misma economía. Pueden ofrecer usos distintos de la moneda según su política y su cliente. Cambiar el nombre visible o deshabilitar una tienda conserva el saldo y su historial. Trasladar saldos a otra economía requiere una operación de migración explícita.
- **Fuentes.** Una recompensa de evento tiene la identidad de la entrega al jugador. Una compra o donación usa la referencia del pago confirmado por su integrador. MUna puede proponer una moneda y un importe dentro del catálogo del mundo. Rust aplica la misma validación para MUna, el operador y las tiendas. [Contratos de MUna](muna.md)
- **Presentación.** El adaptador de cada perfil decide qué monedas ofrece y cómo representa el importe. Un Cash Shop compatible traduce sus campos a las claves del monedero. Un perfil puede ofrecer una interacción con NPC o un comando para consultar o gastar puntos, según las capacidades verificadas de su cliente. El servidor comprueba los importes que admite cada modalidad antes de publicarlos. [Perfiles de protocolo](protocolos-por-version.md)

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

## Entregas propuestas

1. **Núcleo del monedero.** Cargar el catálogo por perfil y mundo, consultar saldos y acreditar o debitar mediante una operación de operador en un entorno de prueba. Verificar acreditaciones sin sesión, reintentos, saldo insuficiente y dos mundos que comparten o aíslan el saldo. Aprobar el esquema antes de implementar la persistencia.
2. **Eventos y tienda.** Integrar un premio de evento y una compra con una moneda configurable. Probar desconexión y respuesta perdida al confirmar, además de un fallo de entrega que conserve el saldo. Exponer las reglas de premio mediante un contrato de MUna cuando el evento tenga el contexto necesario.
3. **Comercio y adaptadores.** Agregar venta en tienda personal con monedas de cuenta para un perfil compatible, y Cash Shop según el cliente y su catálogo. Validar con el cliente real cada modalidad habilitada. Incorporar regalo, pago externo o conversión como operaciones separadas cuando estén definidas sus reglas.

### Casos de aceptación

| Caso | Resultado esperado |
|---|---|
| Una cuenta desconectada recibe 500 puntos y luego entra por otro mundo de la misma economía. | Su consulta devuelve los 500 puntos. |
| Dos avisos del mismo pago de 500 llegan a mundos distintos. | Se aplican 500 puntos una sola vez. Ambos avisos recuperan el mismo recibo. |
| Un aviso usa la misma referencia de pago con otra cuenta. | Se rechaza el conflicto y quedan registrados los valores del pago original. |
| Dos compras de 400 compiten por un saldo de 500. | Una se confirma y deja 100. La otra falla por saldo insuficiente. |
| Se corta la conexión durante una venta entre jugadores. | Al reenviar la operación se recupera el recibo confirmado o se ejecuta la venta una sola vez. El ítem y ambos saldos corresponden al mismo resultado. |
| Se deshabilita una moneda de la tienda de un mundo. | Se rechazan las compras nuevas con esa moneda allí. El saldo y los movimientos siguen disponibles en su economía. |

Antes de integrar pagos externos queda por definir el tratamiento de devoluciones y el caso en que los puntos ya se hayan gastado.
