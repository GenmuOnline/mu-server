# Documentos del servidor

**Etapa 3 en curso.** Se probaron el guardado de posición, el equipo inicial y los movimientos de inventario con clientes TCP de prueba. El próximo bloque empieza con los objetos del piso. Sigue pendiente la [prueba con dos clientes originales de la etapa 2](evidencia/etapa-2-windows.md).

## Empezar por acá
1. [Diseño](2026-12-15-servidor-rust-design.md): qué se hace y cómo. Dice quién decidió cada cosa.
2. [Decisiones, con sus opciones](decisiones-abiertas.md).
3. [Subservidores](subservidores.md): PvP, sin PvP y otros. Y [la entrada](entrada-y-vip.md): qué administra `mu-login`, VIP y cola.
4. [Resets y tope de puntos](resets.md), [nombres de jugadores](reglas-de-nombres-de-jugadores.md), [errores del 1.02i](errores-del-1.02i.md) y [reconexión](reconexion.md): decidido.
5. [Etapa 1: la lista de mundos](planes/2026-12-15-etapa-1-lista-de-mundos.md): el plan paso a paso.
6. [Etapa 2: entrar y caminar](planes/2026-12-16-etapa-2-entrar-y-caminar.md): plan aprobado el 2026-12-16.
7. [Etapa 3 · Ítems y guardado](planes/2026-12-17-etapa-3-items-y-guardado.md) y [primeras referencias de 1.02i](evidencia/etapa-3.md).
8. [Actualización y diagnóstico del listado](planes/2026-12-18-listado.md).

## Prioridades

- **Trabajo inmediato · [MUna](https://github.com/GenmuOnline/mu-server/pull/116).** Empezar por [S1](https://github.com/GenmuOnline/mu-server/blob/6050171ca1990987aa18d0c0d4944ba0816155f7/docs/specs/planes/2026-12-18-muna.md#s1--resolver-en-memoria-los-premios-de-todas-las-clases), la validación de entregas en memoria en `mu-server`. El motor y su repositorio quedan para un paso posterior.
- **[Backlog de generaciones](backlog.md).** Temporadas originales de Webzen y mundos personalizados que combinan contenido de distintas temporadas, con [extensiones para un cliente propio](backlog.md#cliente-propio-con-extensiones-dentro-de-una-generación).

## Por tema

| Tema | Documento |
|---|---|
| Arquitectura elegida, y las que se compararon | [arquitecturas.md](arquitecturas.md) |
| Por qué dos programas | [programas.md](programas.md) |
| Conexiones: el original, OpenMU, TrinityCore y AzerothCore | [conexiones.md](conexiones.md) |
| Paquetes del 1.02i | [paquetes.md](paquetes.md) |
| Protocolos por versión: un perfil por cliente, y el código sale de sus archivos | [protocolos-por-version.md](protocolos-por-version.md) |
| Codificación del texto: qué manda el cliente, UTF-8 y una página por servidor | [codificacion-del-texto.md](codificacion-del-texto.md) |
| Motor de Lua | [motor-de-lua.md](motor-de-lua.md) |
| MUna · Reglas por mundo | [Decisiones y estado](muna.md#decisiones-y-estado) · [Diseño](muna.md) · [Plan por PR](planes/2026-12-18-muna.md) · [Fuentes y pruebas](evidencia/muna.md) · [Resets en varios mundos](evidencia/resets-mundos-rapidos.md) |
| Librerías que ahorran trabajo, por etapa | [librerias.md](librerias.md) |
| Administradores y GM | [administradores.md](administradores.md) |
| Ítems | [items.md](items.md) |
| Propuesta de reglas de ítems por servidor | [contratos-lua-items.md](contratos-lua-items.md) |
| Base de datos y nombres | [base-de-datos.md](base-de-datos.md), [nombres.md](nombres.md), [`sql/`](sql) |
| Qué se toma del 1.02i y qué no | [que-se-rescata.md](que-se-rescata.md) |
| Qué trajo cada versión de MU | [historia-de-las-versiones.md](historia-de-las-versiones.md) |
| Cómo lo resolvieron OpenMU y los emuladores de WoW | [estudio-openmu-y-wow.md](estudio-openmu-y-wow.md) |
| Caídas, apagado y respaldos | [caidas-y-respaldos.md](caidas-y-respaldos.md) |
| Consola y autocompletado | [Uso y temas](registro.md#la-consola) · [Diseño](2026-12-17-paleta-de-consola.md) |
| Registro: qué se anota, dónde y qué no | [registro.md](registro.md) |

## Evidencia
- [`servidores/`](servidores): qué hacía cada programa viejo.
- [`evidencia/`](evidencia): qué contesta el ConnectServer original, qué manda y espera el GameServer (con sus ejemplos en `tests/fixtures/gameserver`), la prueba de carga y el PvP de OpenMU.
- [`consultas/`](consultas): respuestas de Fable y Astra, a ciegas.

## De dónde salen las citas
Las citas como `user.cpp:8404` o `0x401eb0` son del servidor viejo, que no está en este repositorio.

**Programas del servidor viejo,** en `EmaNLJN/mu-server-repack-research-102i` (privado). Cada carpeta empieza por su `README.md`.

| Programa | Carpeta | Rama | Estado |
|---|---|---|---|
| GameServer, fiel al ejecutable | `gameserver/src/reconstructed` | `master` | Reconstruido |
| GameServer, con MyDll y las reglas del repack | `gameserver/src/integrated` | `gameserver/integrado-reglas`, [PR #42](https://github.com/EmaNLJN/mu-server-repack-research-102i/pull/42) | Reconstruido |
| DataServer | `dataserver` | `master` | Reconstruido |
| CustomDB | `customdb` | `master` | Reconstruido |
| JoinServer | `joinserver` | `master` | Descompilado |
| ExDB | `exdb` | `master` | Descompilado |
| ConnectServer | `connectserver` | `connectserver/reconstruction`, [PR #25](https://github.com/EmaNLJN/mu-server-repack-research-102i/pull/25) | Analizado y probado en vivo |
| Eventos y ranking | | | Sin descompilar. [No hacen nada con la configuración de hoy](servidores/eventos-y-ranking.md) |

**Lo demás:**

| Cita | Dónde está |
|---|---|
| `clean-mydll/` | `EmaNLJN/MyDLL-Research`, [PR #27](https://github.com/EmaNLJN/MyDLL-Research/pull/27) |
| Plan de octubre de la base | `database/docs/01_RECOMENDACION.md`, en la rama `master` del primero |
| `om/`, `ac/`, `tc/` | OpenMU `7dd03ea`, AzerothCore `557c5d4`, TrinityCore `e9ad13b` |
