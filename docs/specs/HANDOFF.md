# Handoff

2026-12-16. Para seguir el trabajo en otra sesión, que solo ve este repositorio.

## Dónde estamos
- **El usuario aprobó el diseño y empezar a programar la etapa 1** (2026-12-16), con **un PR por tarea**.
- No hay código del servidor. Está hecha la tarea 1: proyecto, controles y CI.
- **Sigue la tarea 2** del [plan de la etapa 1](planes/2026-12-15-etapa-1-lista-de-mundos.md): cortar el flujo en paquetes.

## Qué leer, en orden
1. [`AGENTS.md`](../../AGENTS.md): reglas y comandos. Mandan sobre cualquier skill.
2. [El diseño](2026-12-15-servidor-rust-design.md).
3. [El plan de la etapa 1](planes/2026-12-15-etapa-1-lista-de-mundos.md), entero: cada tarea dice archivos, firmas y pruebas.
4. [Qué contesta el original](evidencia/connectserver.md) y [las conversaciones grabadas](evidencia/connectserver-wire.json).

Lo demás, por tema, en el [índice](README.md). No hace falta para la etapa 1.

## Cómo trabajar cada tarea
1. Rama nueva desde `main`. Si el PR anterior no está mergeado y la tarea lo necesita, la rama sale de ese, y el PR lo dice.
2. La prueba primero, y verla fallar. Después el código mínimo.
3. Todos los comandos de `AGENTS.md` en verde, también sin `obfuscation`.
4. PR a `main`. **No mergear: lo hace el usuario.** No subir directo a `main`.
5. Marcar la tarea en el plan, en el mismo PR.

**Las tareas 2 a 8 se pueden hacer enteras con lo que hay acá. La 9, no:** necesita la máquina virtual del usuario, su cliente original y permiso para cambiar `ConnectIp`. De la 9, acá solo se puede el paso 1, la prueba de carga.

## Cómo quiere trabajar el usuario
- **Responder en español,** corto y claro, con el resultado primero. Sin irse por las ramas.
- **Sin sesgos:** hechos, opciones, qué cuesta cada una. La opinión propia, marcada como propia.
- **Comprobar antes de afirmar.** No contestar de memoria sobre OpenMU, los emuladores de WoW ni el 1.02i.
- **Si no se sabe, preguntar.** Es un desarrollo crítico. Lo que se pueda decidir con criterio, decidirlo y decirlo.
- **Español solo en specs y planes.** Todo lo demás, en inglés: código, comentarios, SQL, commits y PR.
- **Comentarios de un renglón, y pocos.** Nada que lo haga todo, nada ingenioso, nada de pruebas tautológicas.
- **Nada se crea hasta que haga falta.**
- Para decisiones de diseño grandes, consulta a Fable y Astra por separado, con los hechos y sin decirles la conclusión propia.

## En la nube
- **Vienen instalados** Rust, Docker, Node y `gh`, según [la documentación](https://code.claude.com/docs/en/cloud-environments). `rust-toolchain.toml` pide Rust 1.97.1: la primera vez se descarga.
- **`cargo-deny` hay que instalarlo.** Si no se puede, alcanza con que pase en el CI, y se dice en el PR.
- **El plugin Superpowers puede no estar.** El plan lo nombra; sin él, se siguen los pasos igual, en orden.
- **No llega nada de la máquina del usuario:** ni memoria, ni configuración, ni máquina virtual. Lo que otra sesión necesite saber se escribe en este repositorio.

## Qué decidió
Todo está en sus documentos. Lo que más se olvida:

| Tema | Decisión |
|---|---|
| GameServer viejo | No se usa, ni para probar |
| Subservidores | El mismo `mu-world` abierto aparte, sobre la misma base. Los mensajes privados, de gremio y de alianza cruzan |
| Hilos | Uno solo del juego por `mu-world` |
| Base | Empieza vacía, sin importador |
| Lua | Decide; Rust hace. El daño de cada golpe, en Rust |
| Ítems | Con nombre propio, definidos en TOML. [Modelo](items.md) |
| Resets | Todo en Lua, con un [contrato probado](resets.md) |
| GM | [Por niveles en la cuenta](administradores.md). El nombre no da permisos |
| VIP | [Como OpenMU](entrada-y-vip.md): un permiso con vencimiento en la cuenta |
| Ofuscación | Capa opcional. No llamarla «foxanti» en el código |
| Errores del 1.02i | [Los 35, decididos](errores-del-1.02i.md) |

## Qué no está acá

| Qué | Dónde | Cuándo hace falta |
|---|---|---|
| El servidor viejo reconstruido y sus análisis | `EmaNLJN/mu-server-repack-research-102i`, privado. El GameServer, en la rama `gameserver/integrado-reglas`. DataServer, JoinServer, CustomDB y ExDB, en ramas que todavía están solo en la máquina del usuario | Desde la etapa 2. **No hace falta para la 1** |
| MyDll, lo que reescribe paquetes en el juego | `EmaNLJN/MyDLL-Research`, privado, [PR #27](https://github.com/EmaNLJN/MyDLL-Research/pull/27) | Desde la etapa 2 |
| El cliente original, la máquina virtual y la base vieja | En la máquina del usuario | Tarea 9, y al cerrar cada etapa |

Las citas como `user.cpp:8404` o `0x401eb0` son de ahí. **Antes de la etapa 2** hay que traer a este repositorio la evidencia que use, limpia, como se hizo con las conversaciones.

## Lo que falta afuera del código
- **Bloquear `main`:** las reglas están en [`main.json`](../../.github/rulesets/main.json), sin aplicar. GitHub las rechaza hasta que la organización pase al plan Team. Con el plan activo: `gh api -X POST repos/GenmuOnline/mu-server/rulesets --input .github/rulesets/main.json`.
- **CI:** en un PR solo corren los controles de los archivos que cambiaron. El usuario no quiere que arranque por documentos.

## Nunca
- Escribir contraseñas, direcciones reales, datos de jugadores ni archivos del juego. Los ejemplos usan `192.0.2.10`.
- Pedirle al usuario los paquetes de parche (`C1 A8`) ni el volcado (`11`) del original para usarlos de prueba: llevan una contraseña.
