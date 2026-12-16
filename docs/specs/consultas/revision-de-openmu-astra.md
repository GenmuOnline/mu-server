# OpenMU: revisión de Astra

2026-12-16, GPT-6.3 Astra en «max», sobre el código de OpenMU `7dd03ea`. Se le dieron solo las preguntas, no lo que ya se había encontrado. **Coincide en todo con lo leído antes.** Leyó el código, no lo corrió.

Lo que agregó:
- En OpenMU, quien administra puede excluir palabras de los nombres de personajes cambiando el patrón desde el panel. Para gremios y chat, no.
- **Su reset puede cobrar y no darse** si algo falla en el medio: descuenta el zen y los ítems antes, y no hay vuelta atrás. Acá se hace todo junto: [`resets.md`](../resets.md).
- El nivel para crear un gremio se controla solo en la charla con el NPC, no al crearlo. Es el mismo error que el 13 del 1.02i.

---

Revisé el commit `7dd03ea` en modo solo lectura. No ejecuté el proyecto ni las pruebas. Las referencias indican archivo y línea de esa versión.

## 1. Nombres

**Personaje.** Comprueba que esté en selección de personajes, exista la cuenta, haya un espacio libre, la clase sea válida y esté habilitada, y su mapa inicial esté activo. La base exige nombre único.

- Por defecto acepta entre 3 y 10 letras inglesas o números, mediante `^[a-zA-Z0-9]{3,10}$`.
- Siempre rechaza `@`, incluso si se desactiva la expresión regular, porque se reserva para Discord.
- El límite inicial es cinco personajes por cuenta.

`CreateCharacterAction.cs:24-94`, `GameConfigurationInitializerBase.cs:56-57`, `CharacterInitialization.cs:40-47`, `BridgedChatSender.cs:18-25`, `ModelBuilder/CharacterExtensions.cs:22-23`.

**Gremio.** El NPC exige nivel 100 y no pertenecer a otro gremio. La acción de creación comprueba que esté dentro del juego, que el nombre no esté vacío ni compuesto únicamente por espacios, que ningún plugin lo rechace y que no exista. Puede exigir pertenecer a Gens. El nombre ocupa hasta 8 bytes en el paquete.

Los controles de nivel y pertenencia están en el diálogo del NPC y no se repiten en la acción de creación.

`TalkNpcAction.cs:305-320`, `GuildCreateAction.cs:25-62`, `GensRelationshipRulesPlugIn.cs:77-84`, `ClientToServerPackets.cs:11862-11865`, `GuildContext.cs:30-31`.

**Palabras prohibidas.** No encontré una lista de insultos, nombres reservados como GM o Admin, ni un filtro de vocabulario instalado. Busqué expresiones como `BadWord`, `ForbiddenWord`, `ReservedName`, `Profanity`, `WordFilter` y sus variantes en todo el repositorio.

Verifiqué especialmente:

- Panel y API. `CharacterCreationForm.razor:110-129`, `CharacterController.cs:16-36`, `AccountRegistration.cs:35-42`.
- Chat, susurros y salas. `ChatMessageNormalProcessor.cs:19-28`, `ChatMessageWhisperProcessor.cs:19-28`, `ChatRoom.cs:257-269`.
- Datos iniciales y plugins. `GameConfigurationInitializerBase.cs:57`, `IChatMessageReceivedPlugIn.cs:12-32`.

**Deducción.** El administrador puede excluir palabras de nombres de personajes modificando `CharacterNameRegex` desde el panel (`GameConfiguration.cs:175`, `ConfigNavMenu.razor:14`). Para chat y gremios no encontré una opción equivalente sin programar o instalar un plugin. El plugin de creación de gremios ni siquiera recibe el nombre (`IGuildCreatingPlugIn.cs:25`).

**GM.** Se identifica mediante `CharacterStatus.GameMaster = 32`. Ese estado habilita comandos y la marca visual. La cuenta tiene además su propio estado administrativo.

`Character.cs:55-70,185`, `ChatMessageCommandProcessor.cs:24-30`, `Player.cs:2722-2728`, `GameMaster.cs:35-38`.

## 2. Vida máxima

Las fórmulas iniciales usan **N = nivel normal + nivel maestro** y **V = vitalidad total**.

| Clase | Vida máxima base | Archivo y líneas |
|---|---|---|
| Dark Knight | 35 + 2N + 3V | `ClassDarkKnight.cs:72-73,113` |
| Dark Wizard | 30 + N + 2V | `ClassDarkWizard.cs:71-72,116` |
| Fairy Elf | 39 + N + 2V | `ClassFairyElf.cs:77-78,125` |
| Magic Gladiator | 57 + N + 2V | `ClassMagicGladiator.cs:75-76,127` |
| Dark Lord | 48,5 + 1,5N + 2V | `ClassDarkLord.cs:74-75,128` |
| Summoner | 39 + N + 2V | `ClassSummoner.cs:92-93,142` |
| Rage Fighter | 57 + 1,3N + 2V | `ClassRageFighter.cs:81-82,99` |

Son valores anteriores a bonificaciones y multiplicadores de equipo y habilidades. `CharacterClasses/CharacterClassInitialization.cs:96-101,123`, `ElementAggregate.cs:105-116`.

**Cuando supera 65.535:**

- **Cliente original.** La vida actual y máxima se limitan a 65.535 al enviarlas. Por ejemplo, 290.505 se transmite como 65.535. El servidor conserva el valor real. `AttributeValueExtensions.cs:18-23`, `UpdateCharacterStatsPlugIn.cs:52-53`, `UpdateStatsPlugIn.cs:44-62`.
- **Cliente propio, MuMain.** Utiliza enteros de 32 bits para la vida. `VersionSeasonSix/DataInitialization.cs:64-71`, `UpdateCharacterStatsExtendedPlugIn.cs:69-70`, `UpdateStatsExtendedPlugIn.cs:48-65`.

Para 1.02 no encontré una implementación identificada expresamente con esa versión. La implementación antigua 0.97 también limita la vida (`UpdateCharacterStatsPlugIn097.cs:53-54`).

**¿Se manda mal?** No encontré una conversión incorrecta de vida en los envíos revisados, incluyendo subida de nivel, renacimiento, aumento de vitalidad y consumo fallido de objetos.

`UpdateLevelPlugIn.cs:46,74`, `RespawnAfterDeathPlugIn.cs:47`, `StatIncreaseResultPlugIn.cs:52`, `RequestedItemConsumptionFailedPlugIn.cs:39`.

Sí encontré conversiones directas a 16 bits para los **atributos base** del cliente antiguo (`UpdateCharacterStatsPlugIn.cs:48-51`).

**Pruebas.** `AttributeValueExtensionsTest.cs:20-27` verifica negativos, 65.535 y 290.505. `ExtendedBaseStatsRemoteViewTests.cs:42-62` verifica atributos de 70.000. No encontré una prueba integral de vida superior a 65.535 con el cliente real.

## 3. Topes

**Fuerza, agilidad, vitalidad y energía:** vienen sin máximo establecido. Cada definición admite un `MaximumValue` opcional, configurable en la base mediante `config.AttributeDefinition`.

`Stats.cs:17,32,47,62`, `AttributeDefinition.cs:48-51`, `GameConfigurationLoader.Generated.cs:17,431`.

- El botón y `/add` utilizan la misma acción. Si el pedido supera el máximo, agrega únicamente lo que falta y descuenta esos puntos.
- `/add` tiene una restricción adicional durante minijuegos. La cantidad por solicitud es `ushort`.

`CharacterStatIncreasePacketHandlerPlugIn.cs:32-35`, `AddStatChatCommandPlugIn.cs:48-59,76`, `IncreaseStatsAction.cs:35-59`.

**Velocidad de ataque y mágica:** ambas tienen máximo inicial de **200**, configurable. El sistema de atributos aplica el límite. Además existe un control separado de frecuencia de ataques.

`Stats.cs:464-467,503-506`, `AttributeSystem.cs:171-182`, `AttackSpeedModel.cs:23-49,101-104`.

## 4. Gremio

- **Expulsar a otro:** únicamente el Guild Master. Cualquier miembro puede retirarse voluntariamente. Se verifica el código de seguridad o, si está vacío, la contraseña de la cuenta. `GuildKickPlayerAction.cs:50-79`.
- **Si se retira el maestro:** se disuelve el gremio. Si lideraba una alianza, también se disuelve esa alianza. Desconectarse del juego no produce este efecto. `GuildServer/GuildServer.cs:409-425,454-458,856-878`.
- **Borrar un personaje perteneciente a un gremio:** se rechaza con `CantDeleteGuildMember`, independientemente de su cargo. `DeleteCharacterAction.cs:60-64`.

**Salvedad.** En la implementación distribuida Dapr, si falla la consulta de pertenencia, devuelve `Undefined` (`Dapr/ServerClients/GuildServer.cs:288-298`). Deduzco que en ese caso la comprobación de borrado podría dejarlo pasar.

## 5. Resets

El sistema viene **desactivado por defecto**. `ResetFeaturePlugIn.cs:16-22`.

| Configuración | Valor inicial |
|---|---|
| Máximo de resets | Sin límite |
| Nivel requerido | 400 |
| Nivel posterior | 10 |
| Zen | 1 × número del próximo reset |
| Objetos requeridos | Ninguno |
| Reiniciar atributos | Sí |
| Puntos | 1.500 × número del próximo reset |
| Reemplazar puntos disponibles | Sí |
| Volver al mapa inicial y a selección | Sí |

También admite tramos por cantidad de resets para nivel requerido, objetos y puntos. Sin un tramo aplicable puede utilizar puntos específicos de la clase.

`ResetConfiguration.cs:19-119`, `ResetProgressionCalculator.cs:19-109`.

**Cómo se configura.** Desde el panel de plugins. La configuración se serializa como JSON y se guarda en `config.PlugInConfiguration.CustomConfiguration`.

`Plugins.razor:48-57`, `PlugInController.cs:229-266`, `PlugInConfigurationExtensions.cs:72-77`, `GameConfigurationLoader.Generated.cs:86`.

No encontré archivos específicos de resets ni un lenguaje de scripts para estas reglas. La compilación de código personalizado está comentada en `PlugInManager.cs:533-539`.

**Cómo lo pide el jugador:**

- `/reset` — `ResetChatCommandPlugIn.cs:21-33`.
- NPC configurable, inicialmente Leo the Helper, número 371 — `ResetCharacterNpcPlugin.cs:21-33`.
- `/resetinfo` consulta costes y premios — `ResetInfoChatCommandPlugIn.cs:21-71`.
- `/resetstats` redistribuye atributos mediante otro sistema — `ResetStatsChatCommandPlugIn.cs:20-39`.

**Orden observado** en `ResetCharacterAction.cs:65-107,148-173,207-224`:

1. Comprueba requisitos, objetos y dinero.
2. Descuenta Zen.
3. Destruye los objetos.
4. Incrementa resets y modifica nivel y experiencia.
5. Reinicia atributos y entrega puntos.
6. Actualiza el cliente o vuelve a selección.

El guardado ocurre al salir o periódicamente. Existe un bloqueo que evita que el guardado periódico se intercale con el procesamiento del paquete.

`LogoutAction.cs:19-35`, `Player.cs:1492-1499`, `PeriodicSaveProgressPlugIn.cs:49-51`, `RemotePlayer.cs:194-211`, `PlayerPersistence.cs:60-69`.

**Deducción.** Sí existe riesgo de cobro sin reset si ocurre una excepción después del descuento y antes de completar los cambios. No encontré una reversión conjunta. Un guardado posterior podría conservar ese estado parcial.

Las pruebas cubren requisitos insuficientes y cobro correcto, pero no encontré una que provoque un fallo intermedio (`ResetCharacterActionTest.cs:27-82`).

## 6. PvP apagado

**Conclusión de la lectura: en un mapa común, fuera de eventos y de zonas seguras, el jugador puede recibir daño de otro aunque `PvpEnabled` sea falso.**

Los tres recorridos llegan a `Player.AttackByAsync`:

| Ataque | Recorrido |
|---|---|
| Normal | `HitHandlerPlugInBase.cs:34-48` → `HitAction.cs:25-46` |
| Habilidad directa | `TargetedSkillHandlerPlugIn.cs:47-56` → `TargetedSkillDefaultPlugin.cs:77-110,259-271` |
| Mascota, Dark Raven | `PetCommandRequestHandlerPlugIn.cs:40-46` → `SetPetBehaviourRequestAction.cs:20-33` → `RavenCommandManager.cs:105-119,139-160` |

El cuervo utiliza un representante de su dueño (`AttackerSurrogate.cs:17-31`).

La comprobación central está en `Player.cs:867-870`:

```csharp
if (!this.GameContext.PvpEnabled
    && this.CurrentMap?.Definition.BattleZone == null
    && this.CurrentMiniGame?.AllowPlayerKilling is false)
{
    return null;
}
```

**El problema:** fuera de un minijuego, `CurrentMiniGame` es `null`. Por eso la última expresión no cumple `is false` y el bloqueo no se ejecuta.

`Player.cs:609`, `MiniGameContext.cs:608`, `GameServerContext.cs:122`.

Después se calcula el daño, se descuenta escudo y vida, y se procesa la muerte si corresponde.

`Player.cs:879-907,2144-2180`, `AttackableExtensions.cs:88-99`, `PlayerVitals.cs:64-82`.

Hay controles independientes de zona segura y plugins (`Player.cs:860-865,2769-2780`). Las habilidades de área también tienen su propia selección de objetivos, con `AreaSkillHitsPlayer` desactivado inicialmente (`GameConfigurationInitializerBase.cs:47`, `AttackableExtensions.cs:601-629`, `AreaSkillTargetSelector.cs:48-79,181-189`).

No encontré en `tests/MUnique.OpenMU.Tests` una prueba específica del golpe entre jugadores con `PvpEnabled = false` fuera de eventos.

## Qué no copiaría en un servidor nuevo

1. **La condición PvP actual.** Centralizaría el permiso de daño entre jugadores y probaría expresamente el caso sin evento.
2. **Los resets sin reversión conjunta.** Cobro, objetos, nivel, puntos y guardado deberían resolverse como una operación atómica.
3. **Los controles de gremio separados del alta definitiva.** Revalidaría todos los requisitos al crear y rechazaría el borrado si no puedo verificar la pertenencia.
4. **Las conversiones inconsistentes a 16 bits.** Definiría límites compatibles con cada cliente y probaría los paquetes completos.
5. **La falta de filtros administrables.** Incorporaría listas configurables para personajes, gremios y chat, incluyendo nombres administrativos reservados.
