# Perfil `custom-1.02.09`

Perfil del repack 1.02i con versión anunciada 10209. Los ejecutables de referencia son los dos `main.exe` 1.02 del laboratorio, `c32bbd5f` y `2f16a9c6`.

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/`. No se edita a mano.

El código de mundo más alto que el cliente sabe mostrar: **499** (comprobado).

**112 mensajes descritos · 50 comprobados.**

## connect

| Código | Mensaje | Sentido | Estado |
|---|---|---|---|
| `C1 00` | [Hello](connect/hello.md) | servidor a cliente | comprobado |
| `C1 02` | [LauncherAccepted](connect/launcher-accepted.md) | servidor a cliente | comprobado |
| `C1 05` | [LauncherVersion](connect/launcher-version.md) | cliente a servidor | comprobado |
| `C1 F4 03` | [SelectWorld](connect/select-world.md) | cliente a servidor | comprobado |
| `C1 F4 03` | [WorldAddress](connect/world-address.md) | servidor a cliente | comprobado |
| `C1 F4 02` | [WorldListRequest](connect/world-list-request.md) | cliente a servidor | comprobado |
| `C2 F4 06` | [WorldList](connect/world-list.md) | servidor a cliente | comprobado |

## game

| Código | Mensaje | Sentido | Estado |
|---|---|---|---|
| `C1 18` | [ActionRequest](game/action-request.md) | cliente a servidor | deducido |
| `C1 18` | [ActionShown](game/action-shown.md) | servidor a cliente | deducido |
| `C1 F3 06` | [AddStatPointResult](game/add-stat-point-result.md) | servidor a cliente | deducido |
| `C1 F3 06` | [AddStatPoint](game/add-stat-point.md) | cliente a servidor | comprobado |
| `C1 10` | [AreaSkillHits](game/area-skill-hits.md) | cliente a servidor | deducido |
| `C1 1E` | [AreaSkillShown](game/area-skill-shown.md) | servidor a cliente | comprobado |
| `C1 1E` | [AreaSkill](game/area-skill.md) | cliente a servidor | comprobado |
| `C1 D7` | [AttackResult](game/attack-result.md) | servidor a cliente | deducido |
| `C1 D7` | [Attack](game/attack.md) | cliente a servidor | deducido |
| `C1 32` | [BuyItemResult](game/buy-item-result.md) | servidor a cliente | comprobado |
| `C1 32` | [BuyItem](game/buy-item.md) | cliente a servidor | comprobado |
| `C1 F3 00` | [CharacterListRequest](game/character-list-request.md) | cliente a servidor | comprobado |
| `C1 F3 00` | [CharacterList](game/character-list.md) | servidor a cliente | comprobado |
| `C1 00` | [Chat](game/chat.md) | cliente a servidor | comprobado |
| `C1 F3 30` | [ClientSettings](game/client-settings.md) | servidor a cliente | comprobado |
| `C1 F1 02` | [CloseRequest](game/close-request.md) | cliente a servidor | deducido |
| `C1 F1 02` | [CloseResult](game/close-result.md) | servidor a cliente | deducido |
| `C1 31` | [CloseShop](game/close-shop.md) | cliente a servidor | deducido |
| `C1 82` | [CloseVault](game/close-vault.md) | cliente a servidor | deducido |
| `C2 31` | [ContainerItems](game/container-items.md) | servidor a cliente | comprobado |
| `C1 F3 01` | [CreateCharacterResult](game/create-character-result.md) | servidor a cliente | deducido |
| `C1 F3 01` | [CreateCharacter](game/create-character.md) | cliente a servidor | deducido |
| `C1 F3 02` | [DeleteCharacterResult](game/delete-character-result.md) | servidor a cliente | deducido |
| `C1 F3 02` | [DeleteCharacter](game/delete-character.md) | cliente a servidor | deducido |
| `C1 23` | [DropItemResult](game/drop-item-result.md) | servidor a cliente | comprobado |
| `C1 23` | [DropItem](game/drop-item.md) | cliente a servidor | comprobado |
| `C1 F3 03` | [EnterWorld](game/enter-world.md) | servidor a cliente | comprobado |
| `C1 25` | [EquipmentShown](game/equipment-shown.md) | servidor a cliente | comprobado |
| `C1 16` | [ExperienceGained](game/experience-gained.md) | servidor a cliente | comprobado |
| `C2 20` | [GroundItemsAppear](game/ground-items-appear.md) | servidor a cliente | comprobado |
| `C2 21` | [GroundItemsDisappear](game/ground-items-disappear.md) | servidor a cliente | comprobado |
| `C1 F1 00` | [Hello](game/hello.md) | servidor a cliente | comprobado |
| `C2 F3 10` | [Inventory](game/inventory.md) | servidor a cliente | comprobado |
| `C1 2A` | [ItemDurability](game/item-durability.md) | servidor a cliente | comprobado |
| `C1 28` | [ItemRemoved](game/item-removed.md) | servidor a cliente | deducido |
| `C1 0E` | [Keepalive](game/keepalive.md) | cliente a servidor | comprobado |
| `C1 F3 05` | [LevelUp](game/level-up.md) | servidor a cliente | deducido |
| `C1 26` | [Life](game/life.md) | servidor a cliente | comprobado |
| `C1 F1 01` | [LoginResult](game/login-result.md) | servidor a cliente | comprobado |
| `C1 F1 01` | [Login](game/login.md) | cliente a servidor | comprobado |
| `C1 27` | [Mana](game/mana.md) | servidor a cliente | comprobado |
| `C1 1C` | [MapChange](game/map-change.md) | servidor a cliente | comprobado |
| `C1 24` | [MoveItemResult](game/move-item-result.md) | servidor a cliente | comprobado |
| `C1 24` | [MoveItem](game/move-item.md) | cliente a servidor | comprobado |
| `C1 D3` | [Moved](game/moved.md) | servidor a cliente | comprobado |
| `C1 0D` | [Notice](game/notice.md) | servidor a cliente | comprobado |
| `C1 30` | [NpcWindow](game/npc-window.md) | servidor a cliente | deducido |
| `C2 13` | [NpcsAppear](game/npcs-appear.md) | servidor a cliente | deducido |
| `C1 17` | [ObjectDied](game/object-died.md) | servidor a cliente | deducido |
| `C1 DF` | [ObjectPosition](game/object-position.md) | servidor a cliente | deducido |
| `C1 14` | [ObjectsDisappear](game/objects-disappear.md) | servidor a cliente | comprobado |
| `C1 41` | [PartyAnswer](game/party-answer.md) | cliente a servidor | deducido |
| `C1 43` | [PartyEnded](game/party-ended.md) | servidor a cliente | deducido |
| `C1 40` | [PartyInvitation](game/party-invitation.md) | servidor a cliente | deducido |
| `C1 43` | [PartyLeave](game/party-leave.md) | cliente a servidor | deducido |
| `C1 44` | [PartyLife](game/party-life.md) | servidor a cliente | deducido |
| `C1 42` | [PartyListRequest](game/party-list-request.md) | cliente a servidor | deducido |
| `C1 42` | [PartyList](game/party-list.md) | servidor a cliente | deducido |
| `C1 40` | [PartyRequest](game/party-request.md) | cliente a servidor | deducido |
| `C1 41` | [PartyResult](game/party-result.md) | servidor a cliente | deducido |
| `C1 22` | [PickUpItem](game/pick-up-item.md) | cliente a servidor | comprobado |
| `C1 22` | [PickUpResult](game/pick-up-result.md) | servidor a cliente | comprobado |
| `C1 71` | [PingReply](game/ping-reply.md) | cliente a servidor | deducido |
| `C1 71` | [Ping](game/ping.md) | servidor a cliente | deducido |
| `C2 12` | [PlayersAppear](game/players-appear.md) | servidor a cliente | deducido |
| `C1 A0` | [QuestStateRequest](game/quest-state-request.md) | cliente a servidor | comprobado |
| `C1 A0` | [QuestState](game/quest-state.md) | servidor a cliente | comprobado |
| `C1 34` | [RepairItem](game/repair-item.md) | cliente a servidor | deducido |
| `C1 34` | [RepairResult](game/repair-result.md) | servidor a cliente | deducido |
| `C1 F3 08` | [ReputationChanged](game/reputation-changed.md) | servidor a cliente | deducido |
| `C1 F3 04` | [Respawn](game/respawn.md) | servidor a cliente | deducido |
| `C1 F3 30` | [SaveClientSettings](game/save-client-settings.md) | cliente a servidor | deducido |
| `C1 F3 03` | [SelectCharacter](game/select-character.md) | cliente a servidor | comprobado |
| `C1 33` | [SellItemResult](game/sell-item-result.md) | servidor a cliente | comprobado |
| `C1 33` | [SellItem](game/sell-item.md) | cliente a servidor | comprobado |
| `C1 B2 1A` | [ShopTax](game/shop-tax.md) | servidor a cliente | comprobado |
| `C1 19` | [SkillAttack](game/skill-attack.md) | cliente a servidor | deducido |
| `C1 1B` | [SkillCancelled](game/skill-cancelled.md) | servidor a cliente | deducido |
| `C1 F3 11` | [SkillList](game/skill-list.md) | servidor a cliente | comprobado |
| `C1 19` | [SkillShown](game/skill-shown.md) | servidor a cliente | deducido |
| `C1 F3 20` | [SummonLife](game/summon-life.md) | servidor a cliente | deducido |
| `C2 1F` | [SummonsAppear](game/summons-appear.md) | servidor a cliente | deducido |
| `C1 30` | [TalkToNpc](game/talk-to-npc.md) | cliente a servidor | deducido |
| `C1 1C` | [Teleport](game/teleport.md) | cliente a servidor | deducido |
| `C1 37` | [TradeAnswerResult](game/trade-answer-result.md) | servidor a cliente | deducido |
| `C1 37` | [TradeAnswer](game/trade-answer.md) | cliente a servidor | deducido |
| `C1 3D` | [TradeCancel](game/trade-cancel.md) | cliente a servidor | deducido |
| `C1 3C` | [TradeConfirm](game/trade-confirm.md) | cliente a servidor | deducido |
| `C1 3C` | [TradeConfirmation](game/trade-confirmation.md) | servidor a cliente | deducido |
| `C1 36` | [TradeInvitation](game/trade-invitation.md) | servidor a cliente | deducido |
| `C1 36` | [TradeInvite](game/trade-invite.md) | cliente a servidor | deducido |
| `C1 39` | [TradeItemAdd](game/trade-item-add.md) | servidor a cliente | deducido |
| `C1 38` | [TradeItemRemove](game/trade-item-remove.md) | servidor a cliente | deducido |
| `C1 3B 00` | [TradePeerZen](game/trade-peer-zen.md) | servidor a cliente | deducido |
| `C1 3D` | [TradeResult](game/trade-result.md) | servidor a cliente | deducido |
| `C1 3A 00` | [TradeZenOffer](game/trade-zen-offer.md) | cliente a servidor | deducido |
| `C1 3A 01` | [TradeZenResult](game/trade-zen-result.md) | servidor a cliente | deducido |
| `C1 26` | [UseItem](game/use-item.md) | cliente a servidor | comprobado |
| `C1 82` | [VaultClosed](game/vault-closed.md) | servidor a cliente | deducido |
| `C1 83` | [VaultPinAction](game/vault-pin-action.md) | cliente a servidor | deducido |
| `C1 83` | [VaultPinResult](game/vault-pin-result.md) | servidor a cliente | deducido |
| `C1 81` | [VaultZenRequest](game/vault-zen-request.md) | cliente a servidor | deducido |
| `C1 81` | [VaultZenResult](game/vault-zen-result.md) | servidor a cliente | deducido |
| `C1 D3` | [Walk](game/walk.md) | cliente a servidor | comprobado |
| `C1 22 FE` | [ZenBalance](game/zen-balance.md) | servidor a cliente | comprobado |

