# ¿Muchos programas o uno?

**Decidido por el usuario (2026-12-15): dos programas, como los emuladores de WoW. `mu-login` para entrar y `mu-world` para el mundo, con PostgreSQL al lado.** Por dentro, los dos se dividen en módulos.

## Qué hacen los demás

| Proyecto | Programas | Comentario |
|---|---|---|
| MU Online, hoy | 9: Connect, Join, dos DataServer, ExDB, CustomDB, eventos, ranking y GameServer con MyDll | más uno que los abre en orden |
| AzerothCore | 2: `authserver` y `worldserver` | `src/server/apps` |
| TrinityCore | 2: `bnetserver` y `worldserver` | `src/server` |
| OpenMU | **1 recomendado** («all-in-one») | el modo repartido existe, pero lo marcan experimental |

OpenMU explica por qué recomienda uno solo (`docs-website/docs/deployment/overview.md`): instalación más simple, menos memoria, sin comunicación entre procesos, y más fácil de observar y depurar. En contra: si se cae, cae
todo, y para crecer hace falta una máquina más grande. Para un servidor de laboratorio eso no pesa.

**El detalle importante:** OpenMU es uno o muchos con el mismo código. `IGuildServer`, `ILoginServer` e `IFriendServer` son interfaces; en un proceso se llaman directo (`src/Startup/Program.cs:427`) y en el modo repartido, por red
(`src/Dapr`). Separar en módulos es una decisión de código; separar en procesos se puede decidir después.

## Cómo se hablan el logon y el mundo
**En WoW no se hablan: comparten la base.** El `authserver` comprueba la contraseña y guarda una clave de sesión en la cuenta (`LOGIN_UPD_LOGONPROOF`, `AuthSession.cpp:550`). El cliente va al mundo, y el `worldserver` lee esa
clave (`LOGIN_SEL_ACCOUNT_INFO_BY_NAME`, `WorldSocket.cpp:623`). La lista de mundos también está en la base: cada mundo se marca encendido o apagado (`worldserver/Main.cpp:385,432`).

**El cliente 1.02 de MU entra distinto.** Primero pide la lista al ConnectServer, y después manda usuario y contraseña **al GameServer** (`CSPJoinIdPassRequest`, `protocol.cpp:1269`), que le pregunta al JoinServer. Con los programas nuevos, la
lista la da `mu-login` y la contraseña la comprueba `mu-world`, contra la misma base. Una cuenta no puede estar dos veces: lo asegura una fila única en la base, que vale mientras su mundo esté vivo.

## Por qué dos y no uno
- Se reinicia o se cae el mundo, y la entrada sigue atendiendo y muestra el mundo como apagado.
- Se pueden abrir varios mundos (normal, de prueba, con otras reglas) con las mismas cuentas.

## Qué cuesta
- No mejora la seguridad: con el cliente original la contraseña llega al mundo.
- Hay dos programas para instalar y mantener en la misma versión, y la sesión compartida puede quedar vieja: por eso cada mundo borra las suyas al arrancar.
- Con un solo mundo y pocos jugadores, uno solo (lo que recomienda OpenMU) es más simple. Conviene tener dos si va a haber más de un mundo, o si se lo va a reiniciar seguido.

## Qué pasa con cada programa viejo
Está en [`que-se-rescata.md`](que-se-rescata.md).

Los subservidores (PvP, sin PvP) no necesitan más programas: las opciones están en [`subservidores.md`](subservidores.md).
