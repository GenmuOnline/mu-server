# Documentos del servidor

**Etapa 4 en curso.** En [`main` en `23587d2c`](https://github.com/GenmuOnline/mu-server/commit/23587d2cc98f24def0e1feb2750c90c19c110d42) se puede formar un grupo de hasta cinco personas, luchar contra monstruos en Lorencia y Noria, ganar XP, subir de nivel, repartir puntos y recoger Zen. El mundo ejecuta habilidades con un blanco, de área y de apoyo, Teleport y las invocaciones de la elfa cuando el personaje ya las conoce. Para aprender Teleport, las mejoras y las invocaciones jugando, faltan los pergaminos y orbes de E9. El [relevo](planes/2026-12-22-stage-4-handoff.md#por-dónde-seguir) reúne los PR y las comprobaciones pendientes. Desde #213 llegaron avisos de vida del grupo y reparto de XP ([#214](https://github.com/GenmuOnline/mu-server/pull/214)), animaciones de muerte de monstruos completas ([#215](https://github.com/GenmuOnline/mu-server/pull/215)), orientación del monstruo hacia su blanco antes del golpe ([#217](https://github.com/GenmuOnline/mu-server/pull/217)), demora configurable de aparición del Zen ([#218](https://github.com/GenmuOnline/mu-server/pull/218)), registros globales del juego y trazas de protocolo por sesión ([#219](https://github.com/GenmuOnline/mu-server/pull/219)) y prioridad de recogida para los miembros actuales del grupo ([#220](https://github.com/GenmuOnline/mu-server/pull/220)). La [tarea 29](planes/2026-12-22-etapa-4-combate.md#29-pegarle-a-otro-jugador) incorpora el combate entre jugadores a partir del nivel 6 en el perfil inicial. Cada mundo declara `pvp` al arrancar. Atacar una invocación ajena queda para la [tarea 29b](planes/2026-12-22-etapa-4-combate.md#29b-atacar-una-invocación-ajena).

Quedan habilidades por incorporar y las listas de equipo que dejan los monstruos siguen vacías. El [catálogo de datos](planes/2026-12-24-catalogo-de-datos.md#las-unidades) prevé publicar ítems y habilidades en PostgreSQL, cargar los datos en E9 y habilitar la caída de ítems en E10.

El [cierre de la etapa 3](planes/2026-12-17-etapa-3-items-y-guardado.md#e-cierre) sigue pendiente. Quedan comprobaciones de la matriz de fallas y las pruebas con dos clientes originales de las etapas [2](evidencia/etapa-2-windows.md) y [3](evidencia/etapa-3-windows.md).

## Empezar por acá
1. [Diseño](2026-12-15-servidor-rust-design.md): qué se hace y cómo. Dice quién decidió cada cosa.
2. [Decisiones, con sus opciones](decisiones-abiertas.md).
3. [Subservidores](subservidores.md): PvP, sin PvP y otros. Y [la entrada](entrada-y-vip.md): qué administra `mu-login`, VIP y cola.
4. [Resets y tope de puntos](resets.md), [nombres de jugadores](reglas-de-nombres-de-jugadores.md), [errores del 1.02i](errores-del-1.02i.md) y [reconexión](reconexion.md): decidido.
5. [Etapa 1: la lista de mundos](planes/2026-12-15-etapa-1-lista-de-mundos.md): el plan paso a paso.
6. [Etapa 2: entrar y caminar](planes/2026-12-16-etapa-2-entrar-y-caminar.md): plan aprobado el 2026-12-16.
7. [Etapa 3 · Ítems y guardado](planes/2026-12-17-etapa-3-items-y-guardado.md) y [primeras referencias de 1.02i](evidencia/etapa-3.md).
8. [Actualización y diagnóstico del listado](planes/2026-12-18-listado.md).
9. [Etapa 4 · Combate](planes/2026-12-22-etapa-4-combate.md) y [relevo de la etapa](planes/2026-12-22-stage-4-handoff.md).
   - Las tareas 1 a 3 reúnen la [evidencia del 1.02i](evidencia/etapa-4.md), el azar y los perfiles con las tasas de [recompensas](planes/stage-4-monster-rewards.md) y los plazos del [botín](planes/botin-de-monstruos.md).
   - Las tareas 4 a 6 cubren los catálogos, las apariciones, la visibilidad y el movimiento. El [editor visual](planes/2026-12-23-editor-de-zonas.md) publica especies y zonas por versión en PostgreSQL.
   - Las tareas 7 a 13 cubren [combate y supervivencia](planes/2026-12-22-etapa-4-combate.md#c-pelear), incluida la [pérdida de Zen al morir](perdida-de-zen.md).
   - El [catálogo de datos](planes/2026-12-24-catalogo-de-datos.md) ordena los [ítems](items.md) y las [habilidades](habilidades.md) y reemplaza la tarea 17.

## Prioridades

- **[MUna](muna.md).** `mu-world` lo usa en cada mundo para calcular la experiencia por baja. Cada mundo puede sumar reglas de viajes, [comisiones de retiro](comision-de-baul.md) y [pérdida de Zen al morir](perdida-de-zen.md). El mundo prepara los kits y la tabla de puntos por nivel al arrancar. La [recarga](planes/2026-12-22-etapa-4-combate.md#15b-publicar-las-tasas-y-las-reglas-en-caliente) aplica tasas y reglas sin desconectar jugadores. Quedan la vista previa de kits y el reset.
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
| Comisión de retiro del baúl | [Diseño](comision-de-baul.md) · [Plan](planes/2026-12-21-comision-de-baul.md) |
| Zen que se pierde al morir | [Reglas y configuración](perdida-de-zen.md) |
| Limpieza del historial de ítems | [Spec](caidas-y-respaldos.md#8-poder-reparar-a-mano) · [Plan](planes/2026-12-22-limpieza-del-historial.md) |
| Librerías que ahorran trabajo, por etapa | [librerias.md](librerias.md) |
| Administradores y GM | [administradores.md](administradores.md) |
| Ítems | [items.md](items.md) · [Plan del catálogo](planes/2026-12-24-catalogo-de-datos.md) · [Chaos Mix](chaos-mix.md) · [Plan de mezclas](planes/chaos-mix.md) |
| Habilidades | [habilidades.md](habilidades.md) |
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
