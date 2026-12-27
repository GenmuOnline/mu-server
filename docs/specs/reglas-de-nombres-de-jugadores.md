# Nombres de personajes y gremios

**Decidido por el usuario (2026-12-27): cada protocolo puede declarar los fragmentos de nombre que su cliente no puede mostrar. El nivel de personal se asigna al personaje sin depender de su nombre.**

## Reglas
| | |
|---|---|
| **Personaje** | Un patrón configurable: letras y números, de 3 a 10. No se repite, sin distinguir mayúsculas. |
| **Gremio** | No puede estar vacío, hasta 8 letras, y no se repite |
| **Administrador** | **El nombre no da ningún permiso,** sea cual sea. Cómo se dan: [`administradores.md`](administradores.md) |

`content/characters.toml` define el patrón que comparten los protocolos. El protocolo `custom-1.02.09` (también identificado como `webzen-1.02i`) declara `["webzen"]` porque el cliente original descarta esos nombres de su vista. El operador puede reemplazar la lista con `refused_name_parts` en `[client]` del archivo del mundo. Con `[]`, o en un protocolo sin lista, se aplica el patrón compartido.

El mundo lee la lista al iniciar. Cada fragmento debe ser ASCII, tener entre 1 y 10 bytes y contener algún carácter distinto del espacio. Al crear un personaje se busca cada fragmento literal en cualquier posición, sin distinguir mayúsculas y minúsculas ASCII. Si coincide, el servidor registra el rechazo y responde con el resultado 0, como ante un nombre inválido. Los personajes que ya existen conservan su nombre y pueden entrar con él.

**Pruebas que tiene que pasar:** el valor predeterminado rechaza «Webzen», «webzen1» y «xWeBzEn9», y permite «Webze». Con la lista vacía se pueden crear los tres nombres rechazados por defecto. Un personaje que ya se llama «webzen1» puede entrar a jugar.

## De dónde sale
- **OpenMU:** el patrón es `CharacterNameRegex` (`CharacterInitialization.cs:40`). Para gremios, `GuildCreateAction.cs`. Ser administrador es `Character.CharacterStatus`. No tiene ningún filtro de palabras: se buscó en todo el proyecto, incluido el panel web.
- **1.02i:** el GameServer reconstruido concedía autoridad al nombre exacto «Webzen» y a nombres que contienen «webzen» o «Webzen». El cliente original descarta del visor remoto el registro cuyo nombre contiene la subcadena «webzen», distinguiendo mayúsculas. El filtro de creación evita nombres nuevos que pueden quedar invisibles para otros clientes. [Evidencia de la marca y la vista del cliente](https://github.com/GenmuOnline/mu-server/blob/807ad385/docs/specs/evidencia/marca-de-gm.md)
