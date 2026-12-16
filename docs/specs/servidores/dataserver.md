# DataServer

2026-12-15, solo lectura. **Sin marca:** comprobado. ***(deducido)***: sale del código, sin reproducir. ***(supuesto)***: falta probarlo.

Citas: `0x…`, `Dataserver.asm`; `GS/`, `gameserver/src/integrated/win32-vc6/`; `defs` y `tablas`, `muonline_defs_app.sql` y `out_muonline_schema.txt`; `MyDll/`, `clean-mydll/src/`; `esq`, `borrador_esquema.sql`.

## En una línea
Traduce mensajes a SQL. **No se rescata su forma de guardar; sí una docena de reglas escondidas.** Y un error pasajero de la base puede vaciar un baúl.

## 1. Qué hace

| Código | Para qué | Datos | ¿Se usa? |
|---|---|---|---|
| `00` | Presentarse | puerto, nombre, código | Sí |
| `01` | Lista de personajes | cuenta; vuelven hasta 5, con equipo | Sí |
| `04`, `05` | Crear, borrar | cuenta, nombre, clase o gremio | Sí |
| `06` | Entrar | personaje completo y opciones | Sí |
| `07` | Guardar todo | 940 bytes, **sin respuesta** | Sí |
| `08`, `09` | Abrir, guardar baúl | zen, clave, 1200 bytes | Sí |
| `11` | Guardar inventario | 760 bytes | Al cerrar el baúl |
| `12` | Zen del baúl | zen | Al morir |
| `52` | Número de serie | el ítem, ida y vuelta | Sí |
| `60` | Teclas y opciones | 15 bytes | Sí |
| `CF` | Traslado de servidor | cuenta | **No:** apagado por defecto (`GS/GameMain.cpp:1337`) y su procedimiento no existe en la base |
| `20` | Contador de ítems | número | **No:** función vacía (`GS/DSProtocol.cpp:1127`) |
| `02`, `30`–`38`, `40` | Gremios | | **No:** van al ExDB (`GS/EDSProtocol.cpp:108-660`) |

El GameServer define `53` y `FF`, pero nadie los llama.

**Por qué hay dos.** El mismo programa, byte por byte (`dataserver/docs/03_dataserver_updater.md:15`), en 55960 y 55962 (`DYNAMIC_VALIDATION.md:12-13`), con la misma base: uno trabaja y otro es repuesto. El GameServer cambia si falla un envío (`GS/DBSockMng.cpp:87-104`). Lo que iba en camino se pierde sin aviso, y entre los dos no hay orden *(deducido)*.

**Errores de análisis previos:** los gremios sí existen, en el ExDB; no es el único que toca la base (`00_EVIDENCE_PACK.md`, §4); y la reconstrucción corta los nombres a 8 letras en `11` y `60`, cuando el original usa 10 (`0x40c645`, `0x40d6b0`).

## 2. Reglas escondidas

**Crear**
- **Nombre:** sin espacio ni apóstrofo (`0x406820`); sin palabras de `badsyntax.txt` en ninguna parte (`0x401580`); ni igual a un ítem, monstruo o habilidad (`0x404db0`). Distingue mayúsculas. **No hay largo mínimo.** Que no se repita lo cuida la tabla (`tablas:591`).
- **Ese filtro protege el permiso de GM:** el GameServer se lo da a quien tenga «webzen» en el nombre (`GS/user.cpp:1447-1458`). Una copia local de `badsyntax.txt` lo prohíbe; falta comprobar que sea la del servidor.
- **Cantidad:** cinco, en el primer lugar libre (`0x409070`).
- **Nivel mínimo:** Magic Gladiator, con un personaje de 220 en la cuenta. Lo calcula el DataServer (`0x40b776`) y lo exige el GameServer (`GS/protocol.cpp:1491`). **Dark Lord: ningún control.** `Lv01` y `Lv02` solo cambian lo que muestra el cliente (`MyDll/game/account/character_packets.cpp:50`).
- **Valores iniciales** (`0x40bb13`, `vm_evidence/ds_data_statregion_2026-10-14.bin`; fuerza, agilidad, vitalidad, energía; vida; maná): DW 18-18-15-30; 60; 60. DK 28-20-25-10; 110; 20. Elfa 22-25-20-15; 80; 30. MG 26-26-26-26; 110; 60. Equipo (`0x40bbd4`): nada; hacha; arco y flechas; espada y escudo.
- **El Dark Lord nace con números y hacha de DK** (`0x40ba6d`), aunque el GameServer lo calcula como MG (`GS/DefaultClassInfo.cpp:26`).

**Borrar.** Exige que el personaje sea de la cuenta (`0x4093f0`). El código personal lo pide el GameServer (`GS/protocol.cpp:1540`). No hay nivel mínimo ni se rechaza por gremio. Contesta «bien» aunque falle. No limpia opciones ni gremio (`0x40bca0`). **Quien cree otro con el mismo nombre hereda teclas y gremio** *(deducido)*.

**Entrar.** Comprueba que el personaje sea de la cuenta (`0x409850`). El GameServer no lo hace.

**Baúl.** Se crea al abrirlo. La base recuerda cuál eligió el jugador y cuál está abierto (`defs:433-446`); el mensaje de guardar no lo dice. Cada extra tiene su zen y su clave. MyDll permite nueve (`artifacts/mx_config.ini:173`).

**Números de serie.** Un contador en la base, bien hecho (`defs:969`), pero solo para lo que cae y lo que sale de mezclas. Lo comprado lleva 0 (`GS/user.cpp:6430`, `6235`). **No identifica un ítem.**

**Opciones.** Diez teclas de habilidad, Q, W, E, opciones y chat. El primer guardado pierde las de habilidad (`0x40aad0`).

**Mando del Dark Lord.** Vale `Leaderpoint`, que al entrar pisa los bytes 47 y 48 de `Quest` (`0x430ef0`). Lo guarda CustomDB, solo al salir (`MyDll/game/account/character_session.cpp:76`); desde 65000 vuelve a 0 (`defs:413`).

**`07` no escribe bloqueos ni GM** (`0x4096b0`): un bloqueo puesto con el jugador adentro no se pierde.

**Tienda personal:** no existe, ni en el GameServer ni en MyDll.

## 3. Cómo guarda

El GameServer manda el personaje entero cada 10 minutos, al subir de nivel, comerciar y salir (`GS/user.cpp:9862`, `3505`, `8425`, `2567`). **Tirar, levantar, comprar y mezclar no guardan.**

**Solo el número de serie usa una transacción** (`defs:969`). Lo demás son sentencias sueltas:

| Operación | Sentencias | Si se corta en el medio |
|---|---|---|
| Crear | 5 (`0x4094d0`) | Nombre ocupado, personaje invisible |
| Guardar | 4 (`0x4096b0`) | Nivel y zen nuevos, inventario viejo |
| Cerrar baúl | 2 (`0x40ade0`), más `11` (`GS/protocol.cpp:5731`) | Ítem duplicado o perdido |
| Comercio | dos `07` (`GS/user.cpp:8425`) | Un lado guardado, el otro no |
| Ítem por el piso | ninguna | Quien lo levantó guarda; quien lo tiró lo recupera |

**El orden importa:** guardar antes de volver a cargar, baúl antes que inventario. Hoy sale gratis, con un solo hilo; se rompe al cambiar de DataServer.

## 4. Qué está mal

1. **Confunde «falló la consulta» con «no hay nada»** (`0x401eb0`). Si falla al abrir el baúl, contesta «es nuevo» (`0x40bec0`). *(Deducido:)* al cerrarlo, se guarda vacío encima del real; alcanza con reiniciar SQL Server, porque la primera consulta falla y no se reintenta (`0x402120`); sin clave única (`tablas:655`), queda además una fila doble.
2. Lo mismo al crear: si falla la búsqueda de lugar, usa el primero y tapa a otro personaje (`0x409070`) *(deducido)*.
3. **`11` podría no guardar nunca:** antes ejecuta un texto que en el programa está vacío (`0x43b540`). Si eso da error, el inventario no se guarda al cerrar el baúl *(supuesto)*.
4. **Morir después de usar un baúl extra** escribe su zen en el principal (`GS/user.cpp:4433-4455`, `0x40b040`) *(deducido)*.
5. **Más de 32767 en un atributo:** no entra en la columna (`tablas:135`), el GameServer no pone tope (`GS/user.cpp:3537`) y falla todo el guardado, sin aviso *(deducido)*.
6. **Puntos de mando perdidos:** `07` guarda la resta; el mando, recién al salir (sección 2) *(deducido)*.
7. Un candado para red y SQL (`0x402da0`): una consulta lenta detiene a todos. Con la cola llena, descarta en silencio (`0x405a46`).
8. Quien llegue al puerto guarda lo que quiera sobre cualquiera (`0x40b190`).

## 5. Cómo lo hacen otros (versiones en `estudio-openmu-y-wow.md`)

| | AzerothCore | TrinityCore | OpenMU |
|---|---|---|---|
| Guarda cada | 15 min; correo, comercio, salir | 90 s; correo, comercio, salir | 1 min; **tirar, levantar**, comercio, salir |
| Qué | Ítems que cambiaron (`PlayerStorage.cpp:7447`) | Igual (`Player.cpp:21032`) | Lo que cambió |
| Comercio | Los dos, una transacción (`TradeHandler.cpp:710`) | Igual (`:544`) | Ítems en una; zen después (`TradeExchange.cs:171`) |
| Identificador | Memoria, desde el máximo + 1 (`ObjectMgr.cpp:7690`) | Igual (`:7381`) | UUID v7 (`GuidV7.cs`) |
| Duplicados | Un ítem, una fila | Igual | Igual, y un candado por jugador |
| Crear | Contesta con la base confirmada (`CharacterHandler.cpp:623`) | Igual (`:1020`) | Igual |
| Borrar con gremio | Rechaza al jefe (`:677`) | Igual (`:1063`) | Rechaza a cualquiera |
| Base caída | 5 intentos y **se apaga** (`MySQLConnection.cpp:667`) | Igual (`:569`) | Cancela el tirar; al salir, se pierde (`GameServer.cs:652`) |

En el comercio, solo OpenMU espera a la base.

## 6. Qué hacer

| Qué | Decisión | Por qué |
|---|---|---|
| Nombres, cinco lugares, 220 para el MG, valores iniciales | **Rescatar** en los datos de la generación | Cambian con la season |
| Que el personaje sea de la cuenta | **Rescatar** | Solo lo cuida el DataServer |
| Baúl elegido, teclas | **Rescatar** | El jugador lo nota |
| Guardar solo lo propio | **Rescatar** | No pisa un bloqueo |
| Orden por personaje | **Rehacer:** la fila del diseño | Ya no sale gratis |
| Guardado | **Rehacer:** una transacción, con respuesta | Sección 3 |
| Error de la base | **Rehacer:** no guardar lo que no se cargó bien | Vacía baúles |
| Borrado con gremio | **Rehacer:** rechazar | Evita herencias |
| Número de serie | **Rehacer:** identificador en todo ítem | Hoy falta en muchos |
| GM por nombre | **Descartar** | Agujero de seguridad |
| Segundo DataServer, traslado, gremios de acá, `20`, `53`, `FF` | **Descartar** | No hacen falta |
| Dark Lord con base de DK | **Decidir** | Parece un error, pero es lo de hoy |

## 7. Qué corregir en el diseño y el borrador

1. **Faltan tirar y levantar.** «Guardado» cubre mezcla, comercio, compra y baúl; por el piso se duplica igual. En el borrador, un ítem en el piso no existe: se borra, se crea y pierde su historia.
2. **`items.id` lo pone la base** (`esq:103`), y el mundo no espera. Decidir: bloques reservados o UUID v7.
3. **Falta escribir** que un baúl o personaje cargado con error no se guarda.
4. **`zs_count` como `reset_count` no está probado:** todos nacen con 5 (`defs:197`) y ningún código revisado lo lee.
5. **Mando:** `base-de-datos.md` lo ubica en `Quest`; manda `Leaderpoint`. El importador debe avisar si difieren.
6. **`characters.name`** (`esq:44`) cuenta letras y exige 3; el paquete lleva 10 bytes y hoy no hay mínimo. Usar `octet_length` e informar los cortos.
7. **Faltan** opciones del cliente y baúl elegido.
8. **Clave del baúl:** 0 es «sin clave»; importarla como `NULL`.
9. **Importador:** informar baúles con fila doble, y opciones o gremios sin personaje.

## Sin comprobar
En la máquina virtual: puntos 1 a 6 de la sección 4. En el cliente: si exige largo mínimo o impide borrar con gremio.
