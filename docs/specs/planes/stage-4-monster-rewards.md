# Recompensas de monstruos en la etapa 4

El [plan general de la etapa 4](2026-12-22-etapa-4-combate.md) ordena estas tareas junto con las de monstruos, combate, habilidades y grupos.

**Estado del juego individual.** El mundo registra una baja por vida del monstruo. Al resolver la propuesta de MUna, entrega XP y coloca el Zen sorteado. Una baja con base 24, Zen ×2500 y sin bono de dinero deja [60.007 de Zen en el suelo](../evidencia/zen-en-el-suelo.md) si sale el montón ordinario, aunque la XP que recibe el personaje esté limitada por su nivel. Ver el [recorrido desde el golpe hasta la recogida](../../../apps/mu-world/src/server/tests/entry/loot.rs). Las listas de equipo siguen vacías hasta [E10](2026-12-24-catalogo-de-datos.md#e10-la-caída-de-ítems).

El servidor fija el contexto, el instante y la configuración al confirmar una muerte. Cada muerte tiene una sola resolución de XP y botín ordinario. La etapa 4 incorpora esas recompensas con tasas fijas configurables. La [etapa 5 de sistemas y eventos](../2026-12-15-servidor-rust-design.md#etapas) incorpora ventanas de tasas y condiciones de MUna.

Una caída generada se entrega al [sistema de botín en el piso](botin-de-monstruos.md), que aplica la prioridad, el vencimiento y la recogida. Las cajas conservan sus [probabilidades por servidor](../muna.md#probabilidades-de-las-cajas-por-servidor).

## Referencias y unidades

- **GameServer del repack 1.02i.** La experiencia base depende del monstruo, del nivel y de la participación. La configuración `AddExperience` se lee en `gAddExperience` mediante `atof`. La VM consultada declara `2500`. En grupo, cada parte se reparte y limita antes de multiplicarla, y la XP resultante se trunca. Para el sorteo ordinario usa `rand() % max(1, ItemRate) < ItemDropPer`. `ItemRate` viene del monstruo y `ItemDropPer` es un umbral global, con valor `70` en esa VM. Los premios de evento y quest pueden resolverse antes del sorteo ordinario. [Configuración de la VM](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mu-golden/servidor-en-uso-vm2003/commonserver.cfg#L10) · [Lectura de AddExperience](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/GameMain.cpp#L1162-L1163) · [XP individual](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/user.cpp#L5387-L5421) · [XP en grupo](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/user.parts/u5.cpp#L122-L143) · [Sorteo](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/gObjMonster.cpp#L3209-L3263) · [Zen de reserva](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/gObjMonster.cpp#L3363-L3385)
- **OpenMU.** Separa la tasa global de XP, la maestra, los atributos del personaje y el multiplicador por mapa. El botín tiene grupos asociados a mapas, monstruos y personajes, con grupos garantizados y otros sujetos a sorteo. [Cálculo de XP](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/PlayerExperience.cs#L72-L91) · [Grupos de botín](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/DefaultDropGenerator.cs#L82-L103)
- **TrinityCore y AzerothCore.** Separan las tasas de XP por fuente y las de caída por calidad. AzerothCore distingue la probabilidad de una caída de la cantidad que se entrega. [Configuración de TrinityCore](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/worldserver/worldserver.conf.dist#L2319-L2367) · [Configuración de AzerothCore](https://github.com/azerothcore/azerothcore-wotlk/blob/3cc54445b02aca42bcae0478f572e47406bc5d33/src/server/apps/worldserver/worldserver.conf.dist#L2940-L2985)

## Configuración de etapa 4

La **generación** aporta la base y declara la capa propuesta del **perfil de juego**, que cada mundo selecciona explícitamente. Esta capa reúne configuración y contenido, con su selección independiente del perfil de protocolo. El perfil de juego elige la fórmula de XP, las reglas de grupo y las tablas de botín que corresponden. `world.content_settings` reemplaza los valores que declare y hereda los demás. La resolución es por campo en el orden generación, perfil de juego y mundo. El **perfil de protocolo** determina cómo representar la XP y las caídas para el cliente. Dos mundos con la misma generación, perfil de juego y protocolo pueden aplicar tasas distintas.

Cada `mu-world.toml` indica `game_profile = "repack-1.02i"` en `[world]` para usar el perfil incluido con `season-1`. El nombre selecciona `profiles/repack-1.02i.toml` dentro de la generación. La base se declara en `generation.toml` y los reemplazos del mundo se escriben en el archivo que indica `world.content_settings`.

Estos son valores base de ejemplo para un perfil de juego.

```toml
[rewards.experience]
monster_multiplier = 1.0

[rewards.loot.monsters]
common_chance_multiplier = 1.0
zen_amount_multiplier = 1.0
```

El 22 de diciembre de 2026 Emanuel confirmó los valores iniciales del [perfil `repack-1.02i`](../../../generations/season-1/profiles/repack-1.02i.toml). Aceptó la propuesta del coordinador de usar XP ×1000 y umbral de botín común 30, y confirmó Zen ×2500 independiente de la XP. Cada mundo puede reemplazar las tres tasas por separado.

Sin ajustes del mundo ni bonos, una base de 100 da 100.000 XP. Para el botín ordinario, el factor `30/70` escala el umbral de referencia de 70 a 30 antes de limitar la probabilidad al 100 %. Con `ItemRate = 50` pasan los resultados 0–29: 30 de 50, el 60 %. Con `ItemRate = 100` pasan 30 de 100, el 30 %. Con `ItemRate = 130` pasan 30 de 130.

### Cómo activar el Zen de los monstruos

El [perfil incluido](../../../generations/season-1/profiles/repack-1.02i.toml) ya lo activa. En un perfil propio, se puede tomar de allí la tabla `[loot.monsters]` completa. El mundo combina los campos de la generación, el perfil y los ajustes del mundo, en ese orden. Si falta la tabla en las tres capas, el mundo arranca con un aviso y los monstruos no dejan botín. Si la tabla existe pero falta un campo obligatorio, el arranque falla e indica el campo.

Para pagar Zen también hace falta `[progression]`. Si hay reglas de botín pero falta esa tabla, el mundo lo advierte una vez al arrancar. Cuenta cada muerte sin XP y, cuando el sorteo daba Zen, una pérdida por muerte. Si la progresión está habilitada y falla la propuesta, el registro identifica la baja afectada.

Cada número se hereda por separado. Por ejemplo, con el perfil incluido, un mundo puede cambiar solo `extra_zen.one_in` a 200 y conservar el resto ganador y los desplazamientos. La lista `additional` se reemplaza entera. Omitir `excellent_one_in` o `extra_zen` conserva lo que ya se declaró. Para desactivar una de esas opciones hay que omitirla en todas las capas.

- `[loot.monsters]` define los sorteos. Si no salió un ítem, el montón ordinario requiere una tirada de `MoneyRate` menor que `zen_threshold` (10). El mundo suma `zen_extra` (7) después del bono del rematador. `extra_zen` sortea por separado los cuatro montones extra, todos juntos, con una probabilidad de 1 en 400. Los extras no reciben ese bono ni los 7 de Zen.
- `[loot.monsters].excellent_mask_below` es obligatorio si se declara `[loot.monsters]`. El perfil incluido declara `[100, 32, 32, 0, 0, 0]` de F81. Se pueden sustituir juntos los seis umbrales. Cada declaración debe empezar en 100 y los umbrales no pueden aumentar. La tirada se detiene en el primer fallo.
- `[rewards.loot.monsters]` define los multiplicadores. Para cambiar el importe hay que ajustar `zen_amount_multiplier`. Con cero se omiten ambos sorteos de Zen. Las tasas se pueden recargar y cada muerte conserva las que tenía cuando ocurrió.
- `[loot.zen]` fija la prioridad y la vida de cada montón. El perfil incluido permite que cualquiera lo levante desde que aparece y lo retira a los 30 segundos. Los cambios de plazos y de sorteos requieren reiniciar el mundo.

En el panel, `Lost loot` distingue las bajas que perdieron el Zen sorteado por falta de una propuesta válida de XP de las caídas que no se pudieron colocar. El registro identifica la baja y el motivo.

### Ejemplos de tasas por mundo

Los ejemplos con XP ×2500 y umbral 70 usan los valores leídos en la configuración de prueba de la VM. [F47–F48](../evidencia/etapa-4.md#experiencia-nivel-y-puntos) distinguen la tasa del archivo de los importes deducidos al aplicarla. La captura de octubre no confirma esa tasa.

El mundo `Fast` puede declarar estos ajustes.

```toml
[rewards.experience]
monster_multiplier = 5.0

[rewards.loot.monsters]
common_chance_multiplier = 1.5
```

- La fórmula base de XP sigue en Lua e incluye el reparto por daño o grupo. Rust valida las contribuciones y aplica una sola vez el multiplicador fijo resuelto. La contribución individual se limita antes del factor y el producto final se trunca. Los ejemplos esperados son `3 × 1.5 → 4` y `100 × 2500 → 250000`. Se comprueban desbordamientos intermedios y acumulados. La XP otorgada debe caber en almacenamiento. La representación del protocolo es independiente.
- La **probabilidad de superar el umbral de botín común** depende de un solo dado de `D = max(1, ItemRate)` caras numeradas de 0 a `D − 1`. Con `common_chance_multiplier = 0` no pasa ninguna cara, incluso con VIP. En los demás casos el umbral del repack es `T = 70 × (common_chance_multiplier + vip_drop_bonus_percent / 100)`. Se compara el entero sorteado con el umbral decimal exacto, sin redondear los factores. Solo pasa si es estrictamente menor que `T`. Por eso la probabilidad es `min(D, ceil(T)) / D`, donde `ceil(T)` cuenta las caras enteras menores que `T` antes de aplicar el tope.
  - Sin bono, con tasa 1 y `D = 100`, pasan 0–69 y falla 70, como en la referencia. Con `D = 490` y tasa 1,5 pasan 105 de 490 caras, de modo que `1/7 × 1,5 = 3/14`.
  - Con tasa 0,75 y sin bono, `T = 52,5`. Sobre 100 caras pasan 0–52, el 53 %. No se vuelve a tirar en la cara 52. Con tasa 0,001, sin bono y una sola cara, el resultado siempre es 0 y supera el control porque `0 < 0,07`.
  - Superar el umbral no garantiza que exista un ítem válido. La tabla define qué ítem puede salir. Sus pesos relativos, los premios garantizados y los sorteos de cajas, quests y eventos tienen sus propias reglas.
- El multiplicador de Zen modifica el **importe** de una caída de Zen. En la referencia, tras no hallar un ítem válido, la caída de Zen tiene una compuerta separada de `MoneyRate` y requiere `Money > 0`. La tasa de botín común cambia cuántas veces se alcanza esa rama. El importe usa su propio multiplicador y la condición de `MoneyRate` se conserva. La cantidad de ítems por caída pertenece a su tabla y el perfil puede conservar rutas especiales de premios.
- Las tasas son finitas y no negativas. Un valor `1.0` conserva el valor base y `0.0` desactiva la cantidad o probabilidad a la que se aplica.

## Tareas de etapa 4

- [x] **Resolver las tasas.** Cargar valores en generación, perfil de juego seleccionado por mundo y mundo. Probar dos mundos con igual generación, perfil de juego y protocolo, uno con una tasa reemplazada y otro que la hereda. Comprobar precedencia perfil sobre generación y mundo sobre perfil en campos distintos. Rechazar valores negativos o no finitos con su origen.
- [x] **Entregar XP por monstruos.** Ver las pruebas [individuales](2026-12-22-etapa-4-combate.md#15-entregar-xp-y-subir-de-nivel) y [de grupo](2026-12-22-etapa-4-combate.md#27-compartir-la-vida-y-la-xp-del-grupo). Comparar la fórmula Lua en casos individuales y de grupo. Probar `3 × 1.5 → 4`, `100 × 2500 → 250000`, `0.0`, la XP acumulada y los desbordamientos intermedios. Verificar que la representación del cliente no cambia la XP otorgada.
- [ ] **Sortear el botín ordinario.** Comparar con sorteo controlado `ItemDropPer = 70`, `ItemRate = 100`, donde 69 pasa y 70 falla. Probar `1/7 × 1.5 = 3/14`, sin redondeo intermedio, el tope del 100%, pesos de tabla y la posibilidad de no hallar ítem válido. Verificar la compuerta de Zen y el escalado del importe.
- [ ] **Fijar la resolución por muerte.** Entregar XP una vez por destinatario elegible y sortear botín ordinario una vez por oportunidad elegible. Una repetición de la muerte no vuelve a sortear, incluso si no produjo ítem. Una muerte nueva tras reaparecer puede sortear de nuevo.

## Recarga de tasas

El operador edita los archivos y da la orden `reload` en la consola local de `mu-world` ([tarea 15b](2026-12-22-etapa-4-combate.md#15b-publicar-las-tasas-y-las-reglas-en-caliente)). En una tarea aparte, la [preparación del arranque](2026-12-22-etapa-4-combate.md#15a-preparar-y-validar-las-reglas-del-mundo) resuelve `monster_multiplier`, `common_chance_multiplier` y `zen_amount_multiplier` por campo en el orden generación, perfil de juego y mundo (`world.content_settings`). Relee y prueba la fórmula, la lista y las fuentes de kits, `/move` y la comisión del baúl con los límites vigentes. Si algo falla, siguen vigentes las tasas y las reglas anteriores. La consola conserva el diagnóstico del arranque con su posición cuando existe. Para módulos identifica la fuente y, si falta la línea, su declaración o el perfil y la fase de la fórmula obligatoria.

El mundo publica tasas y reglas en un solo paso al comienzo de la vuelta siguiente, antes del combate. Recién entonces el operador ve qué cambió. La consola enumera lo que pide reinicio, incluido el catálogo de ítems o las tiendas si cambiaron. Si cambia `world.game_profile`, `world.generation` o la ruta de `world.content_settings`, todo espera al reinicio. La recarga no desconecta a nadie, no fuerza un guardado ni manda anuncios. Al arrancar rigen los archivos.

Al confirmar la muerte, `Kill.rates` conserva los tres multiplicadores y `mu-world` fija la revisión de MUna de esa muerte. Cada parte de XP se calcula y se valida con esa revisión y esas tasas aunque la propuesta llegue después de la recarga. En la misma vuelta de la muerte se sortea el botín común y, si corresponde, el montón ordinario de Zen y la oportunidad de los extras. Con las tasas de ensayo de 15b y umbral 40 sobre 100, el mismo 50 falla antes y pasa después. El nuevo umbral es `40 × 1.5 = 60`: pasa 59 y falla 60.

Al cargar el catálogo, `item_rate` y `money_rate` se llevan como mínimo a 1, igual que en F78 al usarlos. Con `money_rate = 0`, el divisor es 1 y siempre pasa `dado % 1 < 10`. En cambio, con `zen_amount_multiplier = 0.0` se omiten las dos compuertas de Zen sin consumir sus dados. Un ítem válido evita el sorteo del montón ordinario y los extras tienen su propia tirada. Al implementar E10, el ítem deberá colocarse aunque venza la espera de XP. Hasta entonces, si se sortea un ítem, se cuenta la pérdida y se registra una advertencia con la baja y el ítem en el turno del sorteo.

Si toca Zen se espera la primera respuesta dentro del plazo de la [tarea 14](2026-12-22-etapa-4-combate.md#14-evaluar-la-fórmula-de-xp-en-muna-y-medirla). Cada elegible figura una vez, incluido el rematador solo si le corresponde. Una propuesta inválida cierra la muerte. Si se cierra sin propuesta válida, se cuentan una muerte sin XP y, solo si se sorteó a favor el ordinario o los extras, una sola pérdida de Zen por muerte. Una respuesta tardía o repetida se descarta y se cuenta una vez por pedido.

Los plazos configurables empiezan al aparecer: en el repack, prioridad y vida de 0 y 30 s para Zen, 30 y 60 s para equipo. El vencimiento retira la caída en un paso, gana ante un pedido nuevo simultáneo y respeta la reserva anterior. Si al recoger el Zen se superaría el saldo máximo de 2.000.000.000, se rechaza la recogida completa y el montón conserva sus plazos.

**Leído en el GameServer del repack 1.02i.** La [orden de menú `0x8016`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/0048fd80.c#L142-L145) y el [mensaje `0x62`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/00412e70.c#L43-L44) del JoinServer ([opciones 0 y 3](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/00413bb0.c#L6-L19)) vuelven a leer la [configuración común](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/0048c2e0.c#L243-L252) sin reiniciar. La opción 3 también recarga [monstruos](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/0048ba40.c#L9-L21) y [tiendas](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/00484fa0.c#L9-L28). El integrado ayuda a identificar el [menú](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/integrated/win32-vc6/GameServer.cpp#L226-L237), el [mensaje](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/integrated/win32-vc6/JSProtocol.cpp#L57), sus [opciones](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/integrated/win32-vc6/JSProtocol.cpp#L356-L375) y la [recarga de monstruos](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/integrated/win32-vc6/GameMain.cpp#L737-L752).

### Importe del Zen ordinario

**Referencia del 1.02i.** Según [F82–F84](https://github.com/GenmuOnline/mu-server/blob/f645581777c87306873d6d95ca9264f92c1c5e99/docs/specs/evidencia/etapa-4.md#L301-L303), en individual el original suma los abonos positivos de XP ya otorgados antes del ajuste por subida de nivel. En grupo multiplica el total común por la tasa de XP y trunca. Con base positiva, sin ítem y superada la prueba de `MoneyRate`, suma el adicional porcentual `MonsterDieGetMoney` y 7. Para una parte de 24 sin bono de dinero, una tasa de 2500 daría 60.007 y una de 1500 daría 36.007.

**Diferencia deliberada.** El plan aprobado separa las tasas para que el operador pueda subir la XP sin aumentar el Zen. La [tarea 18](2026-12-22-etapa-4-combate.md#18-sortear-el-botín-ordinario-y-el-zen) lo comprueba con dos muertes de parte base 3: al subir solo la tasa de XP de 1,5 a 5, la XP pasa de 4 a 15 y el Zen a tasa 2500 sigue en 7.507. El PR de implementación registra la diferencia y su prueba en [differences.md](../../differences.md).

**Cálculo de los montones.** Las [dos decisiones de juego](2026-12-22-etapa-4-combate.md#qué-aprueba-este-plan) se aprobaron el 2026-12-23: la base de grupo es el total común `party_total` y, además del montón ordinario, se reproduce la oportunidad de cuatro montones extra de F83, incluso si cayó un ítem. Cada muerte puede dejar hasta cinco caídas que conviven: el ítem y cuatro extras, o el ordinario y los cuatro extras. La [tarea 18](2026-12-22-etapa-4-combate.md#18-sortear-el-botín-ordinario-y-el-zen) define las compuertas. Cada extra vale `M`, sin `P` ni `E`. Los ejemplos de abajo son el importe del montón ordinario.

Antes de construir la propuesta, el adaptador de la tarea 14 exige para cada parte y para `party_total` un número finito, entero, `0 ≤ n < 2^64`, convertible sin pérdida a `u64`. Un valor fuera de rango invalida toda la propuesta. La tarea 15 valida los destinatarios, limita cada parte para XP y comprueba todos los abonos y saldos. Solo después, si se sorteó Zen, se calcula el importe:

1. En individual, `B` es la suma en `u64` de las partes base positivas de `shares` de la propuesta válida, antes del tope, la tasa y el bono de XP. En grupo, `B` es `party_total`, el total común antes de porcentajes, reparto, topes, tasas y bonos.
2. Con la tasa de Zen `Z = kill.rates.zen_amount_multiplier`, calcular `M = trunc(B × Z)`. Si `B`, `Z` o `M` vale cero, no cae Zen ni se cuenta un fallo.
3. Solo si `M > 0`, el ordinario vale `trunc(M + M × P / 100 + E)` y cada extra vale `M`. `P` es el del rematador efectivo, fijado al confirmar la baja y separado del titular de la caída ([tarea 18](2026-12-22-etapa-4-combate.md#18-sortear-el-botín-ordinario-y-el-zen)). El orden sigue a F83–F84: después de multiplicar y truncar se suman el porcentaje adicional de dinero `P` (0 sin bono) y el extra fijo `E` (7 en el repack). `E` es un dato finito y no negativo del perfil, configurable por mundo. `P` no se configura: es la suma del porcentaje de dinero de cada pieza defensiva Excelente con el bit `01` que llevaba el rematador efectivo al confirmarse la baja (40 por pieza en el 1.02i, dato del catálogo de opciones).

#### Decimal canónico

La consola de 15b y el cálculo de `Z`, `P` y `E` siguen la misma regla. Entre los decimales con el menor número de cifras significativas que recuperan el mismo `f64` resuelto, elegir el más cercano al valor binario exacto. Si empatan, elegir el de última cifra significativa par. Para `2⁻²⁵` empatan `2.9802322387695312e-8` y `2.9802322387695313e-8`. Se usa el primero, incluso si el archivo contiene el segundo.

**Precisión.** Usar cada decimal canónico como fracción exacta. Conservar numerador y denominador enteros hasta cada uno de los dos truncamientos y allí dividir hacia cero. El bono porcentual conserva su fracción hasta sumar el extra fijo. Así, `100 × 0,29 = 2900 / 100 = 29`. Se evita que el redondeo binario quite o agregue Zen. Registrar esta diferencia con su prueba: con `M = 20.000.000`, sin bono y con extra 7, se entregan 20.000.007; el almacenamiento de 32 bits del ejemplo de [F83–F84](https://github.com/GenmuOnline/mu-server/blob/ad53f689710dce161f12ca40f1af9a1cc8ebc342/docs/specs/evidencia/etapa-4.md#L339-L340) daría 20.000.008 al redondear al par.

Comprobar sumas y productos antes de convertir. Si la suma de partes base o el producto truncado no caben en `u64`, un resultado no es finito o el importe final supera `MAX_CARRIED_ZEN` (2.000.000.000), descartar el montón entero y conservar la XP válida. El desborde de la base o de `M` invalida el cálculo común y se cuenta una sola pérdida por la baja. Si los importes ya se pudieron calcular, se cuenta una pérdida por cada montón que supere el tope. Por ejemplo, si solo lo supera el ordinario por su adicional, los extras válidos siguen. Registrar `KillId`, operación y valores en cada caso. Una tasa desmedida debe quedar a la vista del operador sin convertirse en un pago al jugador.

| Ejemplo sin bono de dinero, salvo indicación | Base | Zen |
|---|---|---|
| A, parte 3, XP ×1,5, Zen ×1 | `3` | `3 × 1 + 7 = 10` |
| B, parte 3, XP ×5, Zen ×2500 | `3` | `3 × 2500 + 7 = 7.507` |
| Parte individual 24, XP ×1000, Zen ×2500 | `24` | `24 × 2500 + 7 = 60.007` |
| Dos partes base individuales de 3 y 5, Zen ×1 | `3 + 5 = 8` | `8 + 7 = 15` |
| Dos partes base individuales de 1, Zen ×0,5 | `1 + 1 = 2` | `trunc(2 × 0,5) + 7 = 8` |
| Grupo de [F51](https://github.com/GenmuOnline/mu-server/blob/f645581777c87306873d6d95ca9264f92c1c5e99/docs/specs/evidencia/etapa-4.md#L235), partes de 14, Zen ×1 | `24` | `24 + 7 = 31`; con la parte del rematador serían `14 + 7 = 21` |
| Parte 3, Zen ×2 | `3` | `3 × 2 + 7 = 13` |
| Parte 3, Zen ×1,5, bono de dinero del 40 % | `3` | `M = trunc(4,5) = 4`; `trunc(4 + 1,6 + 7) = 12` |
| Parte 1, Zen ×1, bono del 50 % y extra 7,5 | `1` | `M = 1`; `trunc(1 + 0,5 + 7,5) = 9` |
| Parte 33.554.432, Zen ×`2⁻²⁵` | `33.554.432` | `M = trunc(0,999999999999999983222784) = 0`, sin montón |
| Parte 3, Zen ×0 o ×0,1 | `3` | `M = 0`, sin montón |

## Eventos de tasas y MUna en etapa 5

La etapa 5 podrá declarar en `world.content_settings` una ventana que aplique un bono temporal sobre las tasas ya resueltas de ese mundo. El ejemplo usa la hora del servidor, incluye el inicio y excluye el fin. Los timestamps deben incluir offset y el inicio debe preceder al fin. La etapa 4 rechaza `rewards.events` e identifica su origen.

```toml
[[rewards.events]]
key = "xp_doble"
starts_at = 2026-12-26T00:00:00-03:00
ends_at = 2026-12-28T00:00:00-03:00
experience.monster_multiplier = 2.0
```

`experience.monster_multiplier` es el factor sobre la tasa de XP ya resuelta. `Fast` pasa de ×5 a ×10 durante la ventana y vuelve a ×5 al terminar. La XP que se entrega por **completar** un evento se define en el premio de ese evento. La ventana también puede declarar un ajuste de botín. Las tasas de mundo y tablas de premios son configuraciones distintas.

MUna puede proponer condiciones más específicas, por ejemplo XP adicional en Lorencia para un VIP Gold durante un evento, o un ajuste al grupo de botín común para quien ganó Blood Castle ese día. VIP actualmente regula acceso. Un beneficio requiere configuración explícita y elegibilidad válida en ese mundo al instante de la muerte. Rust expone el contexto comprobado, decide qué bonos permite acumular y aplica topes. En botín compartido, Rust usa el destinatario asignado y controla el sorteo. Los scripts proponen ajustes. [Eventos y premios en MUna](../muna.md#eventos-y-premios-en-muna)

- [ ] **Integrar las ventanas de tasas con el calendario.** Probar inicio incluido, fin excluido, vuelta a tasa base y premio de completar evento con su propia configuración. Definir el comportamiento de ventanas coincidentes antes de habilitarlas.
- [ ] **Integrar las condiciones de MUna.** Probar elegibilidad por fecha, mundo y perfil, con los límites del mundo aplicados. Probar una muerte antes del fin cuyo botín aparece después, con el instante y la configuración de muerte fijados. Probar una caída aparecida antes del fin y recogida después, manteniendo los plazos contados desde su aparición. La recogida y su reintento usan el objeto resuelto aunque venza la ventana o se recargue la configuración.
