# Administradores y GM

2026-12-16. **Decidido por el usuario: que se gestionen como en OpenMU y los emuladores de WoW.** Ningún nombre da permisos.

## Cómo lo hacen
| | Dónde está el permiso | Niveles | Quién lo da | Registro |
|---|---|---|---|---|
| **AzerothCore, TrinityCore** | En la **cuenta**, para un reino o para todos (`account_access`) | Jugador, moderador, GM, administrador, y la consola por encima de todos. Además, permisos sueltos por comando (`rbac_*`) | Un comando. **Nadie puede dar un nivel igual o mayor que el suyo,** ni tocar a alguien de su nivel o más (`cs_account.cpp`) | Cada comando de un GM: quién, desde dónde y sobre quién (`LogCommandUsage`) |
| **OpenMU** | En **dos lados:** la cuenta (`AccountState`: entra a cualquier servidor) y el personaje (`CharacterStatus`: usa los comandos y lleva la marca) | Uno solo: GM o no | Desde el panel | En el registro general |
| **1.02i** | En el personaje, **o en el nombre** | Uno solo | La base, o llamarse «webzen» | No se miró |

## Cómo queda
**Los permisos son de la cuenta, como en WoW; la marca es del personaje, como en OpenMU.**

1. **Tres niveles:** moderador, GM y administrador. La consola está por encima.
2. **Se dan para todos los subservidores o para uno.** Alguien puede ser moderador solo en el de PvP.
3. **Qué puede cada nivel está en un archivo,** comando por comando, y se cambia con `reload`:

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

4. **Se entra como jugador común,** y con `/gm on` se prende la marca y los comandos. Con `/gm off` se juega normal. Así un GM puede tener su personaje.
5. **Nadie da un nivel igual o mayor que el suyo,** ni se lo cambia a sí mismo. El primero se da por consola.
6. **Todo comando de un GM queda escrito:** quién, cuál, sobre quién y dónde. También los rechazados.
7. **Sacarle el nivel a alguien vale en el momento,** aunque esté jugando.

En la base, `account_roles`. Crear ítems o editar personajes queda solo para el administrador: son los que pueden arruinar la economía.

## Pruebas que tiene que pasar
- Un personaje «Webzen» sin nivel: los comandos le contestan que no tiene permiso.
- Un GM no puede nombrar a otro GM, ni bajar a un administrador.
- Un moderador del subservidor de PvP es un jugador común en los demás.
- Con `/gm off`, un GM recibe daño y no puede usar comandos.

## Qué falta decidir
Qué comandos tiene cada nivel. Se puede arrancar con los del 1.02i.
