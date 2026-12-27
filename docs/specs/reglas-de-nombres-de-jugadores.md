# Nombres de personajes y gremios

**Decidido por el usuario (2026-12-27): cada protocolo puede configurar los fragmentos de nombre que hacen que su cliente descarte al personaje. El nivel de personal se asigna al personaje sin depender de su nombre.**

## Reglas
| | |
|---|---|
| **Personaje** | Un patrón configurable: letras y números, de 3 a 10. No se repite, sin distinguir mayúsculas. |
| **Gremio** | No puede estar vacío, hasta 8 letras, y no se repite |
| **Administrador** | **El nombre no da ningún permiso,** sea cual sea. Cómo se dan: [`administradores.md`](administradores.md) |

`content/characters.toml` define el patrón que comparten los protocolos. Un protocolo puede definir un filtro adicional para los nombres que su cliente descarta. Para `custom-1.02.09` (también identificado como `webzen-1.02i`), `[client].unrendered_name_parts` en la configuración de `mu-world` tiene el valor predeterminado `["webzen"]`. Una lista vacía desactiva el filtro. Un protocolo sin esta opción aplica el patrón compartido.

El mundo lee la lista al iniciar. Cada fragmento debe contener al menos un carácter. Al crear un personaje se busca el fragmento literal en cualquier posición, sin distinguir mayúsculas. Si coincide, el servidor responde como ante un nombre inválido. Los personajes que ya existen conservan su nombre y pueden entrar con él.

**Pruebas que tiene que pasar:** con el cliente 1.02i y su lista predeterminada se puede crear «GM» si el patrón lo admite, y se rechazan «Webzen», «webzen1» y una coincidencia de mayúsculas mezcladas en el medio. Con la lista vacía se pueden crear esos nombres. Una cuenta cuyo personaje ya se llama «webzen1» puede entrar a jugar.

## De dónde sale
- **OpenMU:** el patrón es `CharacterNameRegex` (`CharacterInitialization.cs:40`). Para gremios, `GuildCreateAction.cs`. Ser administrador es `Character.CharacterStatus`. No tiene ningún filtro de palabras: se buscó en todo el proyecto, incluido el panel web.
- **1.02i:** el GameServer reconstruido concedía autoridad al nombre exacto «Webzen» y a nombres que contienen «webzen» o «Webzen». El cliente original descarta del visor remoto el registro cuyo nombre contiene la subcadena «webzen», distinguiendo mayúsculas. El filtro de creación evita nombres nuevos que pueden quedar invisibles para otros clientes. [Evidencia de la marca y la vista del cliente](https://github.com/GenmuOnline/mu-server/blob/807ad385/docs/specs/evidencia/marca-de-gm.md)
