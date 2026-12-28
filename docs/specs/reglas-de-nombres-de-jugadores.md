# Nombres de personajes y gremios

**Decidido por el usuario (2026-12-27): cada protocolo puede declarar los fragmentos de nombre que su cliente no puede mostrar. El nivel de personal se asigna al personaje sin depender de su nombre.**

## Reglas
| | |
|---|---|
| **Personaje** | Un patrón configurable: letras y números, de 3 a 10. No se repite, sin distinguir mayúsculas. |
| **Gremio** | No puede estar vacío, hasta 8 letras, y no se repite |
| **Administrador** | **El nombre no da ningún permiso,** sea cual sea. Cómo se dan: [`administradores.md`](administradores.md) |

`content/characters.toml` define el patrón compartido. Hoy `mu-world` solo sirve el protocolo `custom-1.02.09`, que también acepta el identificador `webzen-1.02i`. Su lista predeterminada es `["webzen"]`. El operador puede reemplazarla con `refused_name_parts` en `[client]` del archivo del mundo. Con `[]` se aplica el patrón compartido sin el filtro de fragmentos.

El mundo lee la lista al iniciar y un cambio requiere reiniciar. Cada fragmento debe contener entre 1 y 10 bytes ASCII, sin caracteres de control, y al menos un carácter distinto del espacio. Puede contener espacios al principio, en el medio o al final. Los espacios forman parte del fragmento literal. Al crear un personaje se busca cada fragmento literal en cualquier posición, sin distinguir mayúsculas y minúsculas ASCII. Si coincide, el servidor registra el rechazo y responde con el mismo paquete que ante un nombre fuera del patrón, con resultado 0. Los personajes que ya existen conservan su nombre y pueden jugar con él.

**Pruebas que tiene que pasar:** el valor predeterminado rechaza «Webzen», «webzen1» y «xWeBzEn9», y permite «Webze». Con la lista vacía se pueden crear los tres nombres rechazados por defecto. El servidor admite a un personaje existente llamado «webzen1» en un mundo que rechaza la creación de ese nombre, y acepta sus pedidos de caminar y atacar. Un personaje «Webzen» sin nivel recibe el mismo rechazo de permisos que cualquier jugador.

## De dónde sale
- **OpenMU:** el patrón es `CharacterNameRegex` (`CharacterInitialization.cs:40`). Para gremios, `GuildCreateAction.cs`. Ser administrador es `Character.CharacterStatus`. No tiene ningún filtro de palabras: se buscó en todo el proyecto, incluido el panel web.
- **1.02i:** el GameServer reconstruido concedía autoridad al nombre exacto «Webzen» y a nombres que contienen «webzen» o «Webzen». El cliente original descarta del visor remoto el registro cuyo nombre contiene la subcadena «webzen», distinguiendo mayúsculas. El cliente también dibuja la marca de GM cuando encuentra esa subcadena. El filtro es deliberadamente más amplio que la regla de la vista del cliente: también cubre «Webzen», que daba autoridad en el servidor reconstruido, y aplica esa decisión a cualquier combinación de mayúsculas ASCII. [Evidencia de la marca y la vista del cliente](evidencia/marca-de-gm.md)
