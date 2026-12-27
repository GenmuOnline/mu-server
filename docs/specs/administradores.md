# Administradores y GM

2026-12-16. **Decidido por el usuario: que se gestionen como en OpenMU y los emuladores de WoW.** Ningún nombre da permisos.

2026-12-26. **Decidido por el usuario: el nivel de personal se asigna al personaje, como en OpenMU.** La cuenta conserva la excepción de admisión VIP de administrador.

## Cómo lo hacen
| | Dónde está el permiso | Niveles | Quién lo da | Registro |
|---|---|---|---|---|
| **AzerothCore, TrinityCore** | En la **cuenta**, para un reino o para todos (`account_access`) | Jugador, moderador, GM, administrador, y la consola por encima de todos. Además, permisos sueltos por comando (`rbac_*`) | Un comando. **Nadie puede dar un nivel igual o mayor que el suyo,** ni tocar a alguien de su nivel o más (`cs_account.cpp`) | Cada comando de un GM: quién, desde dónde y sobre quién (`LogCommandUsage`) |
| **OpenMU** | En **dos lados:** la cuenta (`AccountState`: entra a cualquier servidor) y el personaje (`CharacterStatus`: usa los comandos y lleva la marca) | Uno solo: GM o no | Desde el panel | En el registro general |
| **1.02i** | En el personaje, **o en el nombre** | Uno solo | La base, o llamarse «webzen» | No se miró |

## Cómo queda
**Cada personaje tiene su propio nivel de personal.** Los otros personajes de la cuenta necesitan su propia asignación.

1. **Tres niveles:** moderador, GM y administrador. La consola está por encima.
2. **El nivel vale en todos los subservidores** donde juega ese personaje.
3. **Qué puede cada nivel está en un archivo,** comando por comando. Hoy se configura `player.move` al iniciar el mundo. Queda pendiente aplicar cambios de permisos con `reload`. El ejemplo muestra los permisos previstos.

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

4. **Hoy el traslado de personal sigue usando `/gm on` y `/gm off`.** Al entrar o volver al mundo, solo `game_master` activa el trato de GM ante los monstruos. En la segunda entrega, el nivel estará siempre activo, el cliente dibujará la marca para GM y administradores, y se agregarán `/hide` y `/unhide`. Los GM visibles podrán recibir golpes de jugadores. Los monstruos los atacarán según la regla del perfil. El de 1.02i usará `[monsters] hunt_game_masters = false`.
5. **Pendiente:** dar y sacar niveles desde la consola. Nadie podrá dar un nivel igual o mayor que el suyo ni cambiar el propio. Hasta entonces se asignan [por SQL](traslados.md#configuración-del-mundo).
6. **Se registran `/gm` y los traslados de personal**, incluidos los rechazos.
7. **Pendiente:** registrar todos los comandos de personal, incluidos los rechazados, y cada cambio de nivel. También falta aplicar la revocación en el momento, aunque el personaje esté jugando.

En la base, `characters.staff_role`. Solo las filas `administrator` de `account_roles` se usan para la [admisión VIP](entrada-y-vip.md). Crear ítems o editar personajes queda solo para el administrador: son los que pueden arruinar la economía.

## Pruebas que tiene que pasar
- Un personaje «Webzen» sin nivel: los comandos le contestan que no tiene permiso.
- Solo el personaje con nivel puede usar sus comandos. Volver a la selección o reutilizar la plaza de un personaje borrado no da permisos.
- El mismo personaje conserva su nivel al entrar en otro subservidor.
- Al volver al mundo se lee el nivel actual del personaje.
- Una cuenta con la excepción de administrador puede entrar al mundo VIP antes de elegir personaje.
- Pendientes de la segunda entrega: un GM visible recibe golpes según las reglas del mundo y un GM escondido desaparece de la vista de los demás.
- Pendiente de la gestión de niveles: un GM no puede nombrar a otro GM ni bajar a un administrador.

## Qué falta decidir
Qué comandos tiene cada nivel. Se puede arrancar con los del 1.02i.
