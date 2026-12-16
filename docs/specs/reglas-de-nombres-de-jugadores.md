# Nombres de personajes y gremios

**Decidido por el usuario (2026-12-16): como OpenMU, sin filtro de palabras. Y «webzen» no puede ser administrador.**

## Reglas
| | |
|---|---|
| **Personaje** | Un patrón configurable: letras y números, de 3 a 10. No se repite, sin distinguir mayúsculas |
| **Gremio** | No puede estar vacío, hasta 8 letras, y no se repite |
| **Administrador** | **El nombre no da ningún permiso,** sea cual sea. Cómo se dan: [`administradores.md`](administradores.md) |

**Pruebas que tiene que pasar:** un personaje llamado «Webzen», uno «webzen1» y uno «GM» entran como jugadores comunes. Los comandos de administrador les contestan que no tienen permiso.

## De dónde sale
- **OpenMU:** el patrón es `CharacterNameRegex` (`CharacterInitialization.cs:40`). Para gremios, `GuildCreateAction.cs`. Ser administrador es `Character.CharacterStatus`. No tiene ningún filtro de palabras: se buscó en todo el proyecto, incluido el panel web.
- **1.02i:** el GameServer hace administrador a quien tenga «webzen» o «Webzen» en el nombre (`user.cpp:1447-1462`). Lo único que lo evita es `badsyntax.txt`, una lista de palabras del DataServer. **Los dos se sacan:** sin el primero, el segundo no hace falta para eso.
- **Si algún día se quiere prohibir una palabra:** alcanza con cambiar el patrón, como en OpenMU. Para algo más completo, AzerothCore tiene dos listas, reservados y groserías, que se recargan sin reiniciar (`ObjectMgr.cpp:9418`).
