# Motor de Lua

2026-12-16. Datos de crates.io y GitHub de ese día.

| | Qué es | Descargas en 90 días | Estado |
|---|---|---|---|
| **[mlua](https://github.com/mlua-rs/mlua)** | Usa el Lua oficial (5.1 a 5.5), LuaJIT o Luau | 3.672.000; lo usan 577 crates | Activo: versión 0.12.3, noviembre de 2026 |
| rlua | El anterior de los mismos autores | 41.000 | Archivado: pasa a `mlua` |
| [piccolo](https://github.com/kyren/piccolo) | Lua escrito entero en Rust | 48.000 | Su autor lo llama experimental |
| [rilua](https://github.com/wowemulation-dev/rilua) | El Lua 5.1 del cliente de WoW, en Rust | no se miró | Muy nuevo, 49 estrellas |
| [rhai](https://github.com/rhaiscript/rhai) | **No es Lua:** un lenguaje propio para Rust | 5.702.000 | Activo |

**`mlua` es el popular, y el único de Lua que está maduro.** Lo usa [Yazi](https://github.com/sxyazi/yazi), con 44.000 estrellas, para sus plugins.

## Qué Lua
**Propuesta: Luau,** el de Roblox. Es libre (MIT) y casi igual a Lua. Con `mlua` trae lo que hace falta para que un script no pueda tirar el servidor:

| Protección | En `mlua` |
|---|---|
| No puede cambiar las funciones comunes ni pisar a otro script | `sandbox` (solo Luau) |
| No puede colgar el servidor con un bucle infinito | `set_interrupt` (solo Luau) |
| No puede comerse la memoria | `set_memory_limit` |

Además permite tipos, y revisar un script antes de cargarlo.

**Diferencia con los emuladores de WoW:** AzerothCore y TrinityCore usan Lua común, con Eluna. Los scripts de ahí no se pueden copiar tal cual, aunque el lenguaje se lee igual.

## Qué cuesta
- Compila código en C++: hace falta un compilador de C++ para armar el servidor, no para usarlo.
- `unsafe` sigue prohibido en nuestro código; `mlua` lo usa por dentro.
- Los números son decimales de doble precisión: exactos hasta 9 mil billones. Rust convierte y comprueba el zen y la experiencia.

## Cuándo
En la etapa que lo necesite, la 4. Ahí se mide si alcanza para la fórmula de cada golpe; si no, esa fórmula queda en Rust.
