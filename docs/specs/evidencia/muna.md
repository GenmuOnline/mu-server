# MUna · Qué tomar de los motores de Lua

**Revisión del 18 de diciembre de 2026.** Se leyeron las revisiones enlazadas. La prueba local se hizo con Rust, Luau y el contenido de MU. No se ejecutaron servidores de WoW, Neovim ni Factorio. Las decisiones de diseño están en la [propuesta](../muna.md) y la secuencia en el [plan](../planes/2026-12-18-muna.md).

## De un ejemplo de WoW a un kit de MU

En el [ejemplo de chat de Eluna](https://github.com/ElunaLuaEngine/Scripts/blob/fe808b329b94fba11d23cf58d592ef6e0795f86e/Example%20Scripts/example_player_chat_command.lua#L1-L9) el autor registra una función y recibe un jugador con métodos. En [Transmogrifier](https://github.com/ElunaLuaEngine/Scripts/blob/fe808b329b94fba11d23cf58d592ef6e0795f86e/Custom/Transmogrifier.lua#L349-L365) la función consulta el objeto que ocupa una casilla del personaje. Los dos muestran por qué resulta cómodo recibir objetos con nombres del juego.

En el adaptador de TrinityCore, [`Player` hereda los métodos de `Unit`](https://github.com/ElunaLuaEngine/Eluna/blob/f7fa5d8a026da767ed960098ed7ab3df91b6b228/methods/TrinityCore/PlayerMethods.h#L17-L20). [`GetClass()`](https://github.com/ElunaLuaEngine/Eluna/blob/f7fa5d8a026da767ed960098ed7ab3df91b6b228/methods/TrinityCore/UnitMethods.h#L932-L941) devuelve el identificador de la clase. En MU, [el jugador del mundo](../../../crates/game/src/world.rs) también lleva una clave de clase. Su identificador de jugador dura hasta que sale del mundo. La [propuesta de nombres](../muna.md#una-clase-y-dos-momentos-del-juego) usa la clase de la generación para evitar que los módulos dependan del número que viaja al cliente.

El primer caso de MU tiene una diferencia de tiempo importante. Al preparar el equipo inicial todavía no existen el personaje ni sus objetos persistidos. El administrador trabaja con definiciones y una propuesta de entrega. Este es el ejemplo que se probó.

```luau
MUna.on_starter(function(kit, items, classes)
    if kit.class == classes.dark_lord then
        kit:add(items.ring_of_warrior_40)
        kit:add(items.ring_of_warrior_80)
    end
end)
```

El módulo se evalúa al armar la configuración de las clases. La entrega efectiva queda en el alta transaccional. Cambiar el módulo después del alta deja intactos los objetos de ese personaje.

## Qué aporta Eluna

Eluna es un [motor comunitario para varios emuladores](https://github.com/ElunaLuaEngine/Eluna/blob/f7fa5d8a026da767ed960098ed7ab3df91b6b228/README.md). La [variante de TrinityCore con Eluna](https://github.com/ElunaLuaEngine/ElunaTrinityWotlk/blob/57147cb0e39484aed3870caa67ec32bac36dafbe/.gitmodules) y [MaNGOS Zero](https://github.com/mangoszero/server/blob/b7fface6b1bd3b036211dcde1bff39cc6da503e4/.gitmodules#L13-L15) integran revisiones del motor como submódulo. Conviene identificar qué distribución y revisión se estudia antes de atribuirle un comportamiento al proyecto original.

| Pregunta | Evidencia | Criterio para MU |
|---|---|---|
| ¿Qué ve un script? | Eluna registra [tipos y metatablas](https://github.com/ElunaLuaEngine/Eluna/blob/f7fa5d8a026da767ed960098ed7ab3df91b6b228/ElunaTemplate.h#L194-L229). Hay adaptadores para [TrinityCore](https://github.com/ElunaLuaEngine/Eluna/blob/f7fa5d8a026da767ed960098ed7ab3df91b6b228/methods/TrinityCore/ItemMethods.h#L693-L708) y [MaNGOS](https://github.com/MangosServer/Eluna/blob/092881ea8b220ee439370aae545edfcd7300d3b2/methods/Mangos/ItemMethods.h#L345-L371). | El adaptador publica una lista explícita de propiedades y métodos. Una propiedad nueva en Rust sigue siendo interna hasta tener un contrato de script. |
| ¿Cuándo vence el objeto? | La [guía](https://github.com/ElunaLuaEngine/Eluna/blob/f7fa5d8a026da767ed960098ed7ab3df91b6b228/docs/IMPL_DETAILS.md#L36-L44) advierte sobre guardar objetos del anfitrión. El [código](https://github.com/ElunaLuaEngine/Eluna/blob/853c720e9b39b5ccb679d6bb3d3035ae9ac61d0a/ElunaTemplate.h#L89-L126) distingue referencias débiles sujetas al mapa e identificadores de la llamada según la compilación. | En MUna la regla propuesta es única. La referencia prestada vence al salir de la función, incluso con error. Rust conserva las claves y los valores que ya validó. |
| ¿Una referencia acotada aísla el script? | El motor [abre las bibliotecas de Lua](https://github.com/MangosServer/Eluna/blob/092881ea8b220ee439370aae545edfcd7300d3b2/LuaEngine.cpp#L114-L129) y ofrece [opciones independientes para métodos y recarga](https://github.com/ElunaLuaEngine/Eluna/blob/f7fa5d8a026da767ed960098ed7ab3df91b6b228/ElunaConfig.cpp#L34-L49). | Son dos garantías distintas. Restringir las funciones del anfitrión, controlar los recursos y aislar el estado de cada evaluación requieren pruebas propias. |
| ¿Qué ocurre al recargar? | La [guía de Eluna](https://github.com/ElunaLuaEngine/Eluna/blob/f7fa5d8a026da767ed960098ed7ab3df91b6b228/docs/IMPL_DETAILS.md#L14-L29) reserva la orden para desarrollo. La [implementación](https://github.com/ElunaLuaEngine/Eluna/blob/853c720e9b39b5ccb679d6bb3d3035ae9ac61d0a/LuaEngine.cpp#L32-L52) borra eventos temporizados, cierra el estado, lo abre y ejecuta scripts. ALE para AzerothCore ofrece [recarga automática desactivada de fábrica](https://github.com/azerothcore/mod-ale/blob/a186f5997d953b6ccaf7861d6ab4472db4ef8d52/conf/mod_ale.conf.dist#L41-L70). | Preparar aparte, mostrar diferencias y publicar solo la revisión aprobada. Si algo falla, mantener íntegros los kits activos. El cambio rige para altas futuras. |

### Objetos prestados y acceso nativo

Eluna [registra métodos en una metatabla](https://github.com/ElunaLuaEngine/Eluna/blob/853c720e9b39b5ccb679d6bb3d3035ae9ac61d0a/ElunaTemplate.h#L194-L229). La implementación de [`GetOwner` en TrinityCore con Eluna](https://github.com/ElunaLuaEngine/Eluna/blob/f7fa5d8a026da767ed960098ed7ab3df91b6b228/methods/TrinityCore/ItemMethods.h#L311-L320) usa un puntero en C++ y devuelve el propietario a través del motor. Desde Lua se usa el objeto mediante los miembros registrados. La posibilidad de invocar código nativo arbitrario depende además del intérprete y del entorno que habilite el anfitrión.

Neovim documenta por separado [`vim.api`](https://github.com/neovim/neovim/blob/692c6f8ffc29e80e5a5fed88bbfc42f2e97a0037/runtime/doc/lua.txt#L603-L610) y [`ffi` como extensión de LuaJIT](https://github.com/neovim/neovim/blob/692c6f8ffc29e80e5a5fed88bbfc42f2e97a0037/runtime/doc/lua.txt#L36-L48). El diseño de MUna toma la idea de una API explícita con nombres del juego y usa Luau. En las pruebas del adaptador habrá que comprobar tanto el vencimiento de los objetos como la ausencia de acceso a bibliotecas nativas.

## Configuración modular

- **Neovim.** [`vim.opt`](https://github.com/neovim/neovim/blob/692c6f8ffc29e80e5a5fed88bbfc42f2e97a0037/runtime/lua/vim/_core/options.lua#L357-L370) traduce una lectura o escritura a llamadas de su API. La [caché de módulos](https://github.com/neovim/neovim/blob/692c6f8ffc29e80e5a5fed88bbfc42f2e97a0037/runtime/doc/lua.txt#L204-L221) explica por qué releer el archivo principal puede reutilizar código anterior. En MU, `items.kris` consulta la definición vigente durante la evaluación. Un candidato se prepara sin la caché de la revisión anterior.
- **NixOS.** El [sistema de módulos](https://github.com/NixOS/nixpkgs/blob/abee065617c5ca81234a465c3b3b0e6e22d5ce94/nixos/doc/manual/development/writing-modules.chapter.md#L70-L80) distingue importaciones, declaración de opciones y valores. [Prioridad y orden](https://github.com/NixOS/nixpkgs/blob/abee065617c5ca81234a465c3b3b0e6e22d5ce94/nixos/doc/manual/development/option-def.section.md#L87-L114) son conceptos separados. Para MUna alcanza una lista explícita de módulos, con procedencia de cada aporte y reglas declaradas de composición. No hace falta ejecutar Nix ni incorporar prioridades numéricas.
- **Factorio.** En sus [datos públicos](https://github.com/wube/factorio-data/blob/593e49b8f91e68af33956524241fa31968f44194/base/prototypes/item.lua) se declaran tipos de objetos. La [copia del contrato de API 2.1.25](https://github.com/GlassBricks/typed-factorio/blob/17d8f11067fa74d14a9498930ad760b236ce1488/generator/input/runtime-api-2.1.25.json) distingue `LuaItemPrototype` de `LuaItemStack`. Una referencia al contenido de una casilla puede seguir siendo válida aunque esta se vacíe. En MU una casilla indica ubicación. El ejemplar conserva su identidad al cambiar de lugar.

## Qué pautas adaptar para colaboradores y agentes

En la revisión de [Eluna](https://github.com/ElunaLuaEngine/Eluna/tree/f7fa5d8a026da767ed960098ed7ab3df91b6b228) no se encontró `AGENTS.md` ni `CLAUDE.md`. Sus guías sí dan criterios verificables.

1. Las [contribuciones](https://github.com/ElunaLuaEngine/Eluna/blob/f7fa5d8a026da767ed960098ed7ab3df91b6b228/docs/CONTRIBUTING.md) incluyen documentación y ejemplos. Su [generador](https://github.com/ElunaLuaEngine/Eluna/blob/f7fa5d8a026da767ed960098ed7ab3df91b6b228/docs/DOC_GEN.md#L19-L40) exige tipos y nombres de argumentos y resultados. En MUna cada miembro público debería llevar además su alcance, vigencia, efecto, errores y un ejemplo ejecutable. La guía y el autocompletado deben describir la misma API.
2. La [matriz de Eluna](https://github.com/ElunaLuaEngine/Eluna/blob/f7fa5d8a026da767ed960098ed7ab3df91b6b228/.github/workflows/build.yml#L8-L24) incluye compilaciones con el motor activado y desactivado. [ALE](https://github.com/azerothcore/mod-ale/blob/a186f5997d953b6ccaf7861d6ab4472db4ef8d52/docs/CONTRIBUTING.md#L176-L185) pide casos normales, entradas inválidas y regresiones. En MU también se comprueba que funcione el servidor con el contenido TOML previo.
3. [MaNGOS Zero](https://github.com/mangoszero/server/blob/b7fface6b1bd3b036211dcde1bff39cc6da503e4/CLAUDE.md#L50-L69) prioriza la autoridad del servidor y los cambios pequeños. Su ejemplo es el servicio de subastas. Aplicado a MU, el adaptador vuelve a validar cada propuesta y el servidor conserva la escritura de los datos.

## Prueba ejecutada fuera de los dos repositorios

Rust 1.97.1, `mlua` 0.12.3 con Luau y [contenido del PR de entregas](https://github.com/GenmuOnline/mu-server/tree/3523591433362af55d17c217137d98686c980020). Se registraron [tipos externos](https://github.com/mlua-rs/mlua/blob/cbd45a79ffdcf424314eaf43b51dcb6807ef5297/src/state.rs#L1743-L1764) y [referencias prestadas](https://github.com/mlua-rs/mlua/blob/cbd45a79ffdcf424314eaf43b51dcb6807ef5297/src/scope.rs#L108-L129). Se probó el ejemplo anterior con cinco clases.

| Caso | Resultado observado |
|---|---|
| Dark Lord y las otras cuatro clases | Conservó espada y escudo en 0 y 1, recibió los anillos en 12 y 13. Las otras cuatro conservaron su equipo. |
| Consulta y modificación | La fórmula Rust de la Kris +3 pidió fuerza 35. La durabilidad base del anillo 80 fue 32. Escribir sobre la definición produjo un error. |
| Tres módulos en orden | Al sumar los otros dos ejemplos del diseño, las cinco clases recibieron dos cajas. El Dark Lord las recibió en 14 y 15, después de los anillos. El Dark Knight recibió además la Kris +3 en 14, con durabilidad 9 y suerte 1. |
| Vigencia | Leer las propiedades de una clase o un ítem retenidos después de la llamada falló. Un indicador local usado en una clase empezó limpio en cada una de las cuatro siguientes. |
| Candidato inválido | Se conservó el equipo anterior ante un error de sintaxis, una clave inexistente de clase o de ítem, una cantidad fraccionaria, falta de espacio, una escritura indebida o texto en lugar de una definición. |
| Retiro de la propuesta | Una recarga válida sin entregas restauró el equipo base de las cinco clases. |

La prueba expone cuatro definiciones y usa un TOML temporal para invocar el cargador real. El adaptador propuesto entregaría valores tipados en memoria. La prueba simula un cambio de configuración en un proceso local. Quedan por verificar la recarga concurrente en un mundo real, los límites bajo carga, los diagnósticos del editor y la publicación entre versiones de ambos repositorios.
