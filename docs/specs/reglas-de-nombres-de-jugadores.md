# Nombres de personajes y gremios

2026-12-16. El usuario pidió un filtro de palabras. Vale para personajes y para gremios.

## Cómo lo hacen los demás
| | Qué comprueba |
|---|---|
| **OpenMU** | **Ningún filtro de palabras.** Solo un patrón configurable: letras y números, de 3 a 10 (`CharacterInitialization.cs:40`). No lo necesita para los permisos: ser administrador es un dato del personaje (`Character.CharacterStatus`), no sale del nombre |
| **AzerothCore** | Dos listas en la base, reservados y groserías, que se recargan sin reiniciar. Comparan **el nombre entero**. Además, no puede terminar en «gm» ni repetir tres letras seguidas (`ObjectMgr.cpp:9140`, `:9418`) |
| **Hoy, el DataServer** | Sin espacio ni apóstrofo. **Ninguna palabra de `badsyntax.txt`, en ninguna parte del nombre.** Ni igual a un ítem, monstruo o habilidad. Distingue mayúsculas ([dataserver](servidores/dataserver.md) §2) |

**Corrección sobre «webzen»:** hoy lo frena ese archivo de texto, y la copia que hay lo incluye. El GameServer da el permiso igual: si alguien borra esa línea, o crea el personaje por otro camino, queda como administrador. En el servidor nuevo el nombre no da ningún permiso.

## Propuesta
Un archivo que se cambia con `reload`:

```toml
# names.toml: sample data
pattern  = "^[a-zA-Z0-9]{4,10}$"
contains = ["webzen", "admin", "gamemaster"]   # rejected anywhere in the name
exact    = ["gm", "staff", "soporte"]          # rejected only as the whole name
```

- **Dos listas, porque una sola falla para algún lado.** «gm» en cualquier parte prohibiría «Sigmar»; «webzen» solo como nombre entero dejaría pasar «webzen1».
- **No distingue mayúsculas, y lee los números como letras:** `W3bz3n` se lee como `webzen`.
- **Tampoco puede ser igual a un ítem, un monstruo o una habilidad,** como hoy. Sale solo de los datos del juego.
- **Se controla al crear.** Los nombres que ya existen no cambian; un comando de consola lista los que no cumplirían.

## Qué falta decidir
Las palabras. Se puede arrancar con las de `badsyntax.txt`.
