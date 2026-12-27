# Nombres de personajes y gremios

**Decidido por el usuario (2026-12-27): la generación configura los fragmentos de nombre que hacen que el cliente original descarte al personaje. El nivel de personal se asigna al personaje sin depender de su nombre.**

## Reglas
| | |
|---|---|
| **Personaje** | Un patrón configurable: letras y números, de 3 a 10. No se repite, sin distinguir mayúsculas. Al crear, también debe pasar la lista `unrendered_name_parts` |
| **Gremio** | No puede estar vacío, hasta 8 letras, y no se repite |
| **Administrador** | **El nombre no da ningún permiso,** sea cual sea. Cómo se dan: [`administradores.md`](administradores.md) |

La lista `unrendered_name_parts` está en `content/characters.toml`. Season 1 declara `["webzen"]`. La lista se aplica al iniciar el mundo. Se busca cada parte literal en cualquier posición del nombre, sin distinguir mayúsculas. Si coincide, el servidor responde como ante un nombre inválido. Cada parte debe contener texto. Una lista vacía u omitida desactiva ese filtro y deja que se aplique el patrón. Los personajes que ya existen conservan su nombre y pueden entrar con él.

**Pruebas que tiene que pasar:** con la lista incluida se puede crear «GM» si el patrón lo admite, y se rechazan «Webzen», «webzen1» y una coincidencia de mayúsculas mezcladas en el medio. Con la lista vacía se pueden crear esos nombres. Una cuenta cuyo personaje ya se llama «webzen1» puede entrar a jugar.

## De dónde sale
- **OpenMU:** el patrón es `CharacterNameRegex` (`CharacterInitialization.cs:40`). Para gremios, `GuildCreateAction.cs`. Ser administrador es `Character.CharacterStatus`. No tiene ningún filtro de palabras: se buscó en todo el proyecto, incluido el panel web.
- **1.02i:** el GameServer reconstruido concedía autoridad al nombre exacto «Webzen» y a nombres que contienen «webzen» o «Webzen». El cliente original descarta del visor remoto el registro cuyo nombre contiene la subcadena «webzen», distinguiendo mayúsculas. El filtro de creación evita nombres nuevos que pueden quedar invisibles para otros clientes. [Evidencia de la marca y la vista del cliente](https://github.com/GenmuOnline/mu-server/blob/807ad385/docs/specs/evidencia/marca-de-gm.md)
