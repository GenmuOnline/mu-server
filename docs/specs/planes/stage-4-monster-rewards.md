# Recompensas de monstruos en la etapa 4

El servidor calcula la experiencia y el botín de una muerte confirmada con las reglas del perfil de juego. La etapa 4 incorpora XP de monstruos y botín ordinario con tasas fijas configurables. La [etapa 5 de sistemas y eventos](../2026-12-15-servidor-rust-design.md#etapas) incorpora ventanas de tasas y condiciones de MUna cuando se trabaje el conjunto de eventos del juego.

Una caída generada se entrega al [sistema de botín en el piso](botin-de-monstruos.md), que aplica la prioridad, el vencimiento y la recogida. Las cajas conservan sus [probabilidades por servidor](../muna.md#probabilidades-de-las-cajas-por-servidor).

## Referencias y unidades

- **GameServer del repack 1.02i.** La experiencia base depende del monstruo, del nivel y de la participación. El GameServer aplica `AddExperience` como multiplicador después de calcular la parte del jugador. La VM consultada declara `2500`. Para el sorteo ordinario usa `rand() % max(1, ItemRate) < ItemDropPer`. `ItemRate` viene del monstruo y `ItemDropPer` es un umbral global, con valor `70` en esa VM. Los premios de evento y quest pueden resolverse antes del sorteo ordinario. Estos valores describen la referencia comprobada y sirven para preparar casos de paridad. [Configuración de la VM](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mu-golden/servidor-en-uso-vm2003/commonserver.cfg#L10) · [XP individual](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/user.cpp#L5387-L5421) · [XP en grupo](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/user.parts/u5.cpp#L122-L143) · [Sorteo](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/gObjMonster.cpp#L3209-L3263)
- **OpenMU.** Separa la tasa global de XP, la maestra, los atributos del personaje y el multiplicador por mapa. El botín tiene grupos asociados a mapas, monstruos y personajes, con grupos garantizados y otros sujetos a sorteo. [Cálculo de XP](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/PlayerExperience.cs#L72-L91) · [Grupos de botín](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/DefaultDropGenerator.cs#L82-L103)
- **TrinityCore y AzerothCore.** Separan las tasas de XP por fuente y las de caída por calidad. AzerothCore distingue la probabilidad de una caída de la cantidad que se entrega. [Configuración de TrinityCore](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/worldserver/worldserver.conf.dist#L2319-L2367) · [Configuración de AzerothCore](https://github.com/azerothcore/azerothcore-wotlk/blob/3cc54445b02aca42bcae0478f572e47406bc5d33/src/server/apps/worldserver/worldserver.conf.dist#L2940-L2985)

## Configuración de etapa 4

La **generación** aporta la base. El **perfil de juego** elige la fórmula de XP, las reglas de grupo y las tablas de botín que corresponden. El **mundo** reemplaza los valores que declare y hereda los demás. La resolución es por campo y en ese orden. El **perfil de protocolo** determina cómo representar la XP y las caídas para el cliente. Dos mundos con `custom-1.02.09` pueden aplicar tasas distintas.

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

- La XP por monstruos parte del cálculo del perfil, incluido el reparto por daño o grupo. Rust aplica una sola vez el multiplicador de XP resuelto. Con 100 XP de base, `Fast` otorga 500 XP. Para probar la VM de referencia se carga su `2500` como valor resuelto del caso de prueba.
- El multiplicador de botín común se aplica a la **probabilidad de una caída ordinaria**. Con una probabilidad base del 10%, `Fast` llega al 15%. Se limita al 100% y luego se usa la tabla correspondiente para elegir el ítem. Los pesos relativos de esa tabla, los premios garantizados y los sorteos de cajas, quests y eventos tienen sus propias reglas.
- El multiplicador de Zen modifica el **importe** de una caída de Zen. La regla del perfil sigue decidiendo cuándo cae Zen y cómo se relaciona con la caída de ítems. La cantidad de ítems por caída también pertenece a su tabla.
- Las tasas son finitas y no negativas. Un valor `1.0` conserva el valor base y `0.0` desactiva la cantidad o probabilidad a la que se aplica. Las recompensas se limitan a los rangos que el servidor puede guardar y el perfil puede comunicar.

## Tareas de etapa 4

- [ ] **Resolver las tasas.** Cargar valores en generación, perfil y mundo. Probar que un campo de mundo reemplaza al heredado y que otro campo sigue heredado. Abrir dos mundos con el mismo perfil de protocolo y verificar tasas diferentes. Rechazar valores negativos o no finitos con el origen del ajuste.
- [ ] **Entregar XP por monstruos.** Comparar la fórmula de referencia en casos individuales y de grupo. Probar que 100 XP de base producen 100 con `1.0` y 500 con `5.0`. Probar `0.0`, el redondeo de la fórmula y los límites de representación del cliente.
- [ ] **Sortear el botín ordinario.** Usar entradas de monstruos y un sorteo controlado para comparar la referencia, por ejemplo `ItemDropPer = 70` con `ItemRate = 100`. Comprobar que una tasa personalizada cambia la probabilidad, conserva el peso de cada ítem dentro de la tabla y se limita al 100%. Probar que variar el importe de Zen conserva el criterio de caída del perfil y verificar la entrega al piso con su destinatario y sus plazos.

## Eventos de tasas y MUna en etapa 5

Durante la entrega conjunta de eventos se podrá declarar una ventana que aplique un bono temporal sobre la tasa resuelta de un mundo. TOML alcanza para un evento general. El ejemplo usa una ventana con inicio incluido y fin excluido, evaluada con la hora del servidor.

```toml
[[rewards.events]]
key = "xp_doble"
starts_at = 2026-12-26T00:00:00-03:00
ends_at = 2026-12-28T00:00:00-03:00
monster_xp_multiplier = 2.0
```

`Fast` pasa de ×5 a ×10 durante la ventana y vuelve a ×5 al terminar. La XP que se entrega por **completar** un evento se define en el premio de ese evento. La ventana también puede declarar un ajuste de botín. Las tasas de un mundo y las tablas de premios de los eventos siguen siendo configuraciones distintas.

MUna puede proponer condiciones más específicas, por ejemplo XP adicional en Lorencia para un VIP Gold durante un evento, o un ajuste al grupo de botín común para quien ganó Blood Castle ese día. El servidor expone el contexto comprobado de la recompensa. Para botín compartido, se usa el destinatario de la caída asignado por Rust. Rust decide qué bonos permite acumular el mundo, aplica los topes y confirma una sola recompensa. Los scripts proponen ajustes y el servidor conserva el control del sorteo. [Eventos y premios en MUna](../muna.md#eventos-y-premios-en-muna)

- [ ] **Integrar las ventanas de tasas con el calendario de eventos.** Probar el instante inicial, el instante final, la vuelta a la tasa base y que el premio de completar un evento mantiene su propia configuración. Definir la prioridad o acumulación de ventanas que coincidan antes de habilitarlas.
- [ ] **Integrar las condiciones de MUna.** Probar un caso permitido y uno que falla por fecha, mundo o elegibilidad. Comprobar que los límites del mundo se aplican al resultado y que el ajuste se evalúa una vez por recompensa, incluso si se repite el pedido de recogida.
