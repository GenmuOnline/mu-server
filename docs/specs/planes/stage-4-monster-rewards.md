# Recompensas de monstruos en la etapa 4

El [plan general de la etapa 4](2026-12-22-etapa-4-combate.md) ordena estas tareas junto con las de monstruos, combate, habilidades y grupos.

El servidor fija el contexto, el instante y la configuración al confirmar una muerte. Cada muerte tiene una sola resolución de XP y botín ordinario. La etapa 4 incorpora esas recompensas con tasas fijas configurables. La [etapa 5 de sistemas y eventos](../2026-12-15-servidor-rust-design.md#etapas) incorpora ventanas de tasas y condiciones de MUna.

Una caída generada se entrega al [sistema de botín en el piso](botin-de-monstruos.md), que aplica la prioridad, el vencimiento y la recogida. Las cajas conservan sus [probabilidades por servidor](../muna.md#probabilidades-de-las-cajas-por-servidor).

## Referencias y unidades

- **GameServer del repack 1.02i.** La experiencia base depende del monstruo, del nivel y de la participación. La configuración `AddExperience` se lee en `gAddExperience` mediante `atof`. La VM consultada declara `2500`. En grupo, cada parte se reparte y limita antes de multiplicarla, y la XP resultante se trunca. Para el sorteo ordinario usa `rand() % max(1, ItemRate) < ItemDropPer`. `ItemRate` viene del monstruo y `ItemDropPer` es un umbral global, con valor `70` en esa VM. Los premios de evento y quest pueden resolverse antes del sorteo ordinario. [Configuración de la VM](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mu-golden/servidor-en-uso-vm2003/commonserver.cfg#L10) · [Lectura de AddExperience](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/GameMain.cpp#L1162-L1163) · [XP individual](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/user.cpp#L5387-L5421) · [XP en grupo](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/user.parts/u5.cpp#L122-L143) · [Sorteo](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/gObjMonster.cpp#L3209-L3263) · [Zen de reserva](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/gObjMonster.cpp#L3363-L3385)
- **OpenMU.** Separa la tasa global de XP, la maestra, los atributos del personaje y el multiplicador por mapa. El botín tiene grupos asociados a mapas, monstruos y personajes, con grupos garantizados y otros sujetos a sorteo. [Cálculo de XP](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/PlayerExperience.cs#L72-L91) · [Grupos de botín](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/DefaultDropGenerator.cs#L82-L103)
- **TrinityCore y AzerothCore.** Separan las tasas de XP por fuente y las de caída por calidad. AzerothCore distingue la probabilidad de una caída de la cantidad que se entrega. [Configuración de TrinityCore](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/worldserver/worldserver.conf.dist#L2319-L2367) · [Configuración de AzerothCore](https://github.com/azerothcore/azerothcore-wotlk/blob/3cc54445b02aca42bcae0478f572e47406bc5d33/src/server/apps/worldserver/worldserver.conf.dist#L2940-L2985)

## Configuración de etapa 4

La **generación** aporta la base y declara la capa propuesta del **perfil de juego**, que cada mundo selecciona explícitamente. Esta capa reúne configuración y contenido, con su selección independiente del perfil de protocolo. El perfil de juego elige la fórmula de XP, las reglas de grupo y las tablas de botín que corresponden. `world.content_settings` reemplaza los valores que declare y hereda los demás. La resolución es por campo en el orden generación, perfil de juego y mundo. El **perfil de protocolo** determina cómo representar la XP y las caídas para el cliente. Dos mundos con la misma generación, perfil de juego y protocolo pueden aplicar tasas distintas.

Estos son valores base de ejemplo para un perfil de juego.

```toml
[rewards.experience]
monster_multiplier = 1.0

[rewards.loot.monsters]
common_chance_multiplier = 1.0
zen_amount_multiplier = 1.0
```

El mundo `Fast` puede declarar estos ajustes.

```toml
[rewards.experience]
monster_multiplier = 5.0

[rewards.loot.monsters]
common_chance_multiplier = 1.5
```

- La fórmula base de XP sigue en Lua e incluye el reparto por daño o grupo. Rust valida las contribuciones y aplica una sola vez el multiplicador fijo resuelto. La contribución individual se limita antes del factor y el producto final se trunca. Los ejemplos esperados son `3 × 1.5 → 4` y `100 × 2500 → 250000`. Se comprueban desbordamientos intermedios y acumulados. La XP otorgada debe caber en almacenamiento. La representación del protocolo es independiente.
- El multiplicador de botín común se aplica a la **probabilidad de una caída ordinaria**. La referencia compara `rand() % max(1, ItemRate) < ItemDropPer`. Con `ItemRate = 100` y `ItemDropPer = 70`, pasan los resultados 0–69 y falla 70. La propuesta normaliza la probabilidad base, la escala y limita a 100% sin redondeo intermedio. Así, `1/7 × 1.5 = 3/14`. El factor neutro conserva la comparación heredada. Superar la prueba de probabilidad no garantiza que exista un ítem válido. La tabla define qué ítem puede salir. Sus pesos relativos, los premios garantizados y los sorteos de cajas, quests y eventos tienen sus propias reglas.
- El multiplicador de Zen modifica el **importe** de una caída de Zen. En la referencia, tras no hallar un ítem válido, la caída de Zen tiene una compuerta separada de `MoneyRate` y requiere `Money > 0`. La tasa de botín común cambia cuántas veces se alcanza esa rama. El importe usa su propio multiplicador y la condición de `MoneyRate` se conserva. La cantidad de ítems por caída pertenece a su tabla y el perfil puede conservar rutas especiales de premios.
- Las tasas son finitas y no negativas. Un valor `1.0` conserva el valor base y `0.0` desactiva la cantidad o probabilidad a la que se aplica.

## Tareas de etapa 4

- [ ] **Resolver las tasas.** Cargar valores en generación, perfil de juego seleccionado por mundo y mundo. Probar dos mundos con igual generación, perfil de juego y protocolo, uno con una tasa reemplazada y otro que la hereda. Comprobar precedencia perfil sobre generación y mundo sobre perfil en campos distintos. Rechazar valores negativos o no finitos con su origen.
- [ ] **Entregar XP por monstruos.** Comparar la fórmula Lua en casos individuales y de grupo. Probar `3 × 1.5 → 4`, `100 × 2500 → 250000`, `0.0`, la XP acumulada y los desbordamientos intermedios. Verificar que la representación del cliente no cambia la XP otorgada.
- [ ] **Sortear el botín ordinario.** Comparar con sorteo controlado `ItemDropPer = 70`, `ItemRate = 100`, donde 69 pasa y 70 falla. Probar `1/7 × 1.5 = 3/14`, sin redondeo intermedio, el tope del 100%, pesos de tabla y la posibilidad de no hallar ítem válido. Verificar la compuerta de Zen y el escalado del importe.
- [ ] **Fijar la resolución por muerte.** Entregar XP una vez por destinatario elegible y sortear botín ordinario una vez por oportunidad elegible. Una repetición de la muerte no vuelve a sortear, incluso si no produjo ítem. Una muerte nueva tras reaparecer puede sortear de nuevo.

## Recarga de tasas

El operador edita los archivos y da la orden `reload` en la consola local de `mu-world` ([tarea 15b](2026-12-22-etapa-4-combate.md#15b-recargar-las-tasas-y-las-reglas-de-muna-sin-reiniciar-el-mundo)). En una tarea aparte, el cargador del arranque resuelve `monster_multiplier`, `common_chance_multiplier` y `zen_amount_multiplier` por campo en el orden generación, perfil de juego y mundo (`world.content_settings`). La misma tarea relee la lista y el código de los módulos de MUna del mundo, los compila, los valida y corre sus pruebas. Si algo falla, siguen vigentes las tasas y las reglas anteriores. La consola da el diagnóstico del arranque para la configuración e indica archivo, línea y motivo para los módulos.

El mundo publica tasas y reglas en un solo paso al comienzo de la vuelta siguiente, antes del combate. Recién entonces el operador ve qué cambió. La consola enumera lo que pide reinicio, incluido el catálogo de ítems o las tiendas si cambiaron. Si cambia `world.game_profile`, `world.generation` o la ruta de `world.content_settings`, todo espera al reinicio. La recarga no desconecta a nadie, no fuerza un guardado ni manda anuncios. Al arrancar rigen los archivos.

Al confirmar la muerte, `Kill.rates` conserva los tres multiplicadores y `mu-world` fija la revisión de MUna de esa muerte. Cada parte de XP, individual o de grupo, se calcula y se valida con esa revisión y esas tasas aunque la propuesta llegue después de la recarga. En la misma vuelta de la muerte se sortea el botín común y, si corresponde, la caída de Zen. Con los valores de la tarea 15b y un umbral de 40 sobre 100, el mismo 50 falla antes del cambio y pasa después (`40 × 1.5 = 60`).

Si toca Zen, se espera la propuesta válida y se usa la XP base de quien dio el último golpe, también en grupo. Con una base de 3, la muerte anterior deja `3 × 1 + 7 = 10` y la nueva `3 × 2500 + 7 = 7507`. Si la muerte queda sin propuesta válida, el Zen sorteado no cae y se cuenta una vez, como la muerte sin XP. Los plazos de prioridad y vida del Zen que cae corren desde que aparece en el piso.

**Leído en el GameServer del repack 1.02i.** La [orden de menú `0x8016`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/0048fd80.c#L142-L145) y el [mensaje `0x62`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/00412e70.c#L43-L44) del JoinServer ([opciones 0 y 3](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/00413bb0.c#L6-L19)) vuelven a leer la [configuración común](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/0048c2e0.c#L243-L252) sin reiniciar. La opción 3 también recarga [monstruos](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/0048ba40.c#L9-L21) y [tiendas](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/00484fa0.c#L9-L28). El integrado ayuda a identificar el [menú](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/integrated/win32-vc6/GameServer.cpp#L226-L237), el [mensaje](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/integrated/win32-vc6/JSProtocol.cpp#L57), sus [opciones](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/integrated/win32-vc6/JSProtocol.cpp#L356-L375) y la [recarga de monstruos](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/integrated/win32-vc6/GameMain.cpp#L737-L752).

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
