# Documentos del servidor

**Estado (2026-12-16): diseño aprobado.** Del código solo existe el armado del proyecto. Para seguir el trabajo desde otra sesión: [HANDOFF.md](HANDOFF.md).

## Empezar por acá
1. [Diseño](2026-12-15-servidor-rust-design.md): qué se hace y cómo. Dice quién decidió cada cosa.
2. [Decisiones, con sus opciones](decisiones-abiertas.md).
3. [Subservidores](subservidores.md): PvP, sin PvP y otros. Y [la entrada](entrada-y-vip.md): qué administra `mu-login`, VIP y cola.
4. [Resets y tope de puntos](resets.md), [nombres de jugadores](reglas-de-nombres-de-jugadores.md), [errores del 1.02i](errores-del-1.02i.md) y [reconexión](reconexion.md): decidido.
5. [Etapa 1: la lista de mundos](planes/2026-12-15-etapa-1-lista-de-mundos.md): el plan paso a paso.

## Por tema

| Tema | Documento |
|---|---|
| Arquitectura elegida, y las que se compararon | [arquitecturas.md](arquitecturas.md) |
| Por qué dos programas | [programas.md](programas.md) |
| Conexiones: el original, OpenMU, TrinityCore y AzerothCore | [conexiones.md](conexiones.md) |
| Paquetes del 1.02i | [paquetes.md](paquetes.md) |
| Motor de Lua | [motor-de-lua.md](motor-de-lua.md) |
| Administradores y GM | [administradores.md](administradores.md) |
| Ítems | [items.md](items.md) |
| Base de datos y nombres | [base-de-datos.md](base-de-datos.md), [nombres.md](nombres.md), [`sql/`](sql) |
| Qué se toma del 1.02i y qué no | [que-se-rescata.md](que-se-rescata.md) |
| Qué trajo cada versión de MU | [historia-de-las-versiones.md](historia-de-las-versiones.md) |
| Cómo lo resolvieron OpenMU y los emuladores de WoW | [estudio-openmu-y-wow.md](estudio-openmu-y-wow.md) |

## Evidencia
- [`servidores/`](servidores): qué hacía cada programa viejo.
- [`evidencia/`](evidencia): qué contesta el ConnectServer original, la prueba de carga y el PvP de OpenMU.
- [`consultas/`](consultas): respuestas de Fable y Astra, a ciegas.

## De dónde salen las citas
Las citas como `user.cpp:8404` o `0x401eb0` son del servidor viejo, que no está en este repositorio.

**Programas del servidor viejo,** en `EmaNLJN/mu-server-repack-research-102i` (privado). Cada carpeta empieza por su `README.md`.

| Programa | Rama | Carpeta |
|---|---|---|
| GameServer, integrado con MyDll y las reglas del repack | `gameserver/integrado-reglas` | `gameserver/src/integrated` |
| GameServer, fiel al ejecutable | `gameserver/reconstruction-vc6` | `gameserver/src/reconstructed` |
| ConnectServer | `connectserver/reconstruction` | `connectserver` |
| JoinServer | `joinserver/decompilacion-completa` | `joinserver` |
| DataServer | `dataserver/mfc-reconstruction` | `dataserver` |
| ExDB | `exdb/decompilacion-completa` | `exdb` |
| CustomDB | `customdb/fidelity-audit` | `customdb` |

- **No mirar `master` para estos programas:** tiene versiones anteriores.
- **Con más evidencia:** `gameserver/receive-fidelity` (red del GameServer), `feature/connectserver-cs-reload` (`Reload.exe`), `customdb/item2-dynamic-validation` y `customdb/completeness-audit`.
- **Sin descompilar:** los servidores de eventos y de ranking. [No hacen nada con la configuración de hoy](servidores/eventos-y-ranking.md).

**Lo demás:**

| Cita | Dónde está |
|---|---|
| `clean-mydll/` | `EmaNLJN/MyDLL-Research`, [PR #27](https://github.com/EmaNLJN/MyDLL-Research/pull/27) |
| Plan de octubre de la base | `database/docs/01_RECOMENDACION.md`, en la rama `master` del primero |
| `om/`, `ac/`, `tc/` | OpenMU `7dd03ea`, AzerothCore `557c5d4`, TrinityCore `e9ad13b` |
