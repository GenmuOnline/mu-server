# CustomDB: qué rescatar

**[C]** comprobado en código, base o captura. **[S]** deducción o suposición.

`defs` = `database/evidence/live_2026-10-16/muonline_defs_app.sql`; `tablas` = `out_muonline_schema.txt`; `Core` = `customdb/src/reconstructed/legacy-vc6/MxExCore.cpp`; `D/` = `mydll-research-integrado/clean-mydll/src/`; `docsD/` = `mydll-research-integrado/docs/`; `GS/` = `gameserver/src/integrated/win32-vc6/`; `DS/` = `dataserver/src/reconstructed/mfc-vc6/`

## Qué tan firme es el material
- Las dos copias **tienen el mismo fuente**; `re-muserver-cdb` sólo suma restos compilados. [C]
- Contra el original: 32 de 33 respuestas idénticas y el mismo SQL. F5 y F6 no se ejecutaron (`FIDELITY_AUDIT_2026-10-14.md` §8). [C]
- `customdb/README.md` («2 de 145») quedó viejo; `revision-diseno-fable.md:59` lo repite.
- MyDll se comparó con la original en un emulador. En vivo faltan alianzas, boda y guardar/cargar (`clean-mydll/README.md`, Estado).

## 1. Qué hace
Guarda en SQL Server lo de MyDll. La original manda los 20 comandos (`docsD/customdb-init-matrix-plan.md:70-91`); la limpia, 18: sin F5 ni F6. [C]

| | Para qué y con qué datos | SQL (`defs`) | Cuándo |
|---|---|---|---|
| E5 | Entrar a una alianza: gremio y maestro de cada lado | `MX_Union_Add` :484 | Aceptar |
| E6 | Salir o echar: alianza y gremio | `MX_Union_Del_Member` :564 | Pedido |
| FA, FB | Lista de alianzas; miembros de una | `SELECT`; `MX_Union_Select_Member` :591 | Arranque, entrada |
| F7 | Ocho fechas y dueño | `MX_CW_Apply` :202 | Arranque, fin |
| F8, FD, FC | Inscribir, retirar, consultar | `MX_CW_SignUp` :283, `MX_SingUp_QUIT` :465, `MX_Check_SingUp` :126 | Maestro |
| E7 | Sumar señales | `MX_CW_SaveSign` :272 | Guardia |
| F9, FE | Inscriptos; los tres atacantes | `MX_CW_GuildStatList` :233 | Pedido; agenda |
| F0, E9 | Leer y guardar el castillo: 56 números | `SELECT`/`UPDATE CitySet` | F7; NPC y fin |
| E8 | Cerrar el asedio: gremio y dueño | `MX_CW_End` :220 | Fin |
| F1, F4 | Leer pareja, fondo, puntos y nivel; guardar los tres primeros y el mando | `MX_GetCharacter` :353, `MX_SaveCharacter` :402 | Entrar, salir |
| F2 | Elegir baúl: cuenta y número | `MX_Chang_Warehouse` :112 | `/VAULT` |
| F3 | Divorcio con la pareja ausente | `MX_Divorce` :338 | `/FDR` |
| F5 | Pregunta del concurso | `MX_GetQuestion` :367 | Apagado |
| F6 | Borrar cinco tablas | `DELETE` (`Core:1413-1427`) | Comando oculto |

**Restos**, sin quien los llame en el material: `MX_Union_Del`, los gemelos sin `MX_` y la tabla `UnionGuild`. `MX_CreateCharacter`, `MX_SelectCharacter` y los cuatro de baúl los usa el DataServer (`DS/ds_sql.h:83-89`).

## 2. Reglas que se perderían copiando sólo las tablas
Todo [C], salvo aviso.

**Alianzas**
- Hasta **5 gremios con el líder** (`defs:524-533`), que no puede ser miembro de otra (`defs:509`).
- Con uno o ninguno, se disuelve (`defs:578-581`).
- Si se va el líder y quedan dos o más, la alianza sigue sin él (`defs:574-587`).

**Asedio**
- Calendario en horas desde el inicio: inscripción hasta 72, señales de 72 a 125, atacantes desde 126, batalla a las 163, ciclo hasta 168 (`defs:205-213`, `D/game/castle/registration.cpp:25-32`, `city_war.cpp:15-21`).
- Se inscribe un gremio sin alianza o el líder de una; no el dueño (`defs:304-328`). Las señales cuentan sólo si está inscripto (`defs:277`).
- Atacan los **tres mejores: 5 × señales + miembros** del gremio inscripto (`defs:267`).
- El maestro de cualquier gremio aliado puede retirar la inscripción de todos (`defs:471-476`).
- Al cerrar, vencen todas las inscripciones y el ciclo nuevo empieza **una semana después del inicio anterior** (`defs:226-229`).
- Las reglas de impuestos, puertas y estatuas están en MyDll (`treasury.cpp:24-50`, `structures.cpp`).

**Matrimonio**
- Forzar el divorcio con la pareja ausente le paga a ella su fondo y la deja soltera (`defs:345`), gratis para quien lo pide; si está presente, le cuesta el doble (`D/game/chat/marriage.cpp:273-286`).

**Baúl extra**
- `/VAULT 0` a `9` (`artifacts/mx_config.ini:173`), con el baúl ya guardado (`D/game/items/warehouse.cpp:8-12`).
- La elección vale desde la próxima apertura y **sobrevive a la sesión** (`defs:122`, `defs:442-446`).
- El extra se crea al abrirlo, con zen y clave propios (`defs:452-457`, `defs:616-620`).

**Personaje**
- Nace con `zs_count` 5, `zs_point` 1500, mando 0 y sin VIP (`defs:193-197`).
- Mando de 65000 o más vuelve a 0 (`defs:413`). **Sólo F4 lo guarda**: el DataServer lo carga, pero no lo escribe (`DS/ds_sql.h:30-34`, `ds_handlers.cpp:1042`).

**Resets, VIP y puntos: no hay reglas acá.** Ningún procedimiento suma resets. El VIP es el byte 49 de `Quest`, lo lee el GameServer (`GS/user.cpp:3465-3475`) y nadie lo escribe. Los puntos sólo salen del concurso. Resets y VIP se harían por fuera. [S]

## 3. Columnas de `Character`
De estos nombres, en 148 binarios y volcados sólo aparece `Leaderpoint`, en el DataServer.

| Columna | Significado | Certeza |
|---|---|---|
| `Couple` | Nombre de la pareja | [C] `D/customdb/customdb_replies.cpp:161-167` |
| `mr_value` | Fondo: negativo el marido, positivo la mujer; su tamaño es el costo del divorcio | [C] `D/game/events/wedding.cpp:210-218` |
| `Leaderpoint` | Mando del Dark Lord | [C] `GS/ObjAttack.cpp:565` |
| `pt_score` | Puntos del concurso | [C] `docsD/chat-commands-module.md:136-151` |
| `zs_count` | Cantidad de resets (转生) | [S] fuerte: `GetCharacter` lo mandaba donde MyDll espera resets (`defs:93`) |
| `zs_point` | Puntos regalados por esos resets | [S] `defs:65`; hoy no se suman (`defs:196`) |
| `banl` | Pareja (伴侣), versión anterior de `Couple` | [S] por nombre y largo |
| `shiji` | Fecha; por defecto, la de creación | [C] `tablas:163`; uso desconocido |
| `bs_count`, `bs_point` | Par igual a `zs_*` | Desconocido |
| `loadtime`, `lasttime` | Enteros en 0 | Desconocido: ningún procedimiento los nombra |

`shiji`, `banl` y `bs_*` sólo están en `proc_JF2MX`, que copia desde una base que no existe (`defs:664`).

## 4. Qué está mal

| Problema | Consecuencia |
|---|---|
| **F6 borra personajes, baúles, baúles extra, cuentas y `VI_CURR_INFO`, sin `WHERE`** [C] | Lo manda **sólo el comando oculto `//THISGOOD`** de la MyDll original: dos números fijos, sin exigir ser GM (`docsD/customdb-init-matrix-plan.md:95`, `thisgood-f775-devirtualization.md`). Avisa «reparación exitosa». Sólo visto en código. La MyDll limpia no puede mandarlo (`customdb_client.cpp:101-105`); CustomDB lo sigue aceptando |
| Escucha en todas las direcciones, sin clave, y arma SQL pegando texto (`Core:140`, `:783-795`) [C] | Quien llegue al puerto cambia todo. No sé si está expuesto |
| **El castillo no se guarda en esta instalación** [C] | E9 escribe columnas que no existen y no avisa: antes y después, F0 da lo mismo (`dynval/orig/resp.txt:1,19,20`; `tablas:197-249`). Tesoro, impuestos y mejoras se pierden al reiniciar. F0 lee 56 campos de 53, corridos: impuestos en 0, estructuras con 1 de vida |
| F1 manda **nivel** donde MyDll espera resets (`defs:360`) [C] | Con «1 reset» pedido, el nivel mínimo para casarse no frena (`marriage.cpp:176-180`) |
| F4 va una vez, al salir, y contesta `01` aunque falle (`Core:1268-1311`) [C] | Un corte pierde pareja, fondo y mando; CustomDB reinicia cada 30 minutos (`docsD/live-server.md:16`) |
| Las señales se borran antes de avisar, inscripto o no (`registration.cpp:203-211`) [C] | Se pierden ítems |
| Sólo el fin de un asedio pone la fecha siguiente (`defs:228`, `siege_battle.cpp:117`) [C] | Saltearse uno lo traba hasta corregir la base a mano. Seguía en 2006 (`resp.txt:3`) |
| Los atacantes se piden una vez por arranque (`city_war.cpp:49-58`) [C] | El segundo asedio usa los viejos [S] |
| Da «éxito» aliar un gremio que está en **otra** alianza (`defs:526-540`), o inscribirse sin ser líder (`customdb_replies.cpp:296-298`) [C] | El jugador cree que entró |
| Todo se une por nombre, sin claves foráneas (`tablas:657`) [C] | Un gremio nuevo con nombre viejo hereda la alianza [S] |
| Cada arranque del GameServer gasta uno de los 20 lugares (`Core:241-246`, `win_adapter.h:15`) [C] | Sin reiniciar CustomDB, termina rechazando a todos |
| Cualquier miembro echa a un gremio (`alliance_requests.cpp:169`) [C] | Abuso |

## 5. Cómo lo resuelven otros
- **OpenMU.** Alianza: cada gremio apunta al líder; si el líder sale, se disuelve (`GuildServer.cs:482-590`). Tope 5 como dato; sólo el maestro decide y sólo el líder echa (`GuildRelationshipChangeAction.cs:88,150,234`). Asedio: fases por día y hora, calculadas con el reloj (`CastleSiegeSchedule.cs`), sin trabarse. La marca se guarda **antes** de gastar el ítem (`CastleSiegeRegisterMarkAction.cs:62`). Puntaje igual, más el nivel del maestro, y desempate por orden (`CastleSiegeGuildSelector.cs:26,103`). Una fila por puerta. Resets configurables. Sin matrimonio.
- **AzerothCore** guarda dueño, estado y reloj de la batalla cada minuto (`ac/…/Zones/BattlefieldWG.cpp:247-253`); **TrinityCore**, en cada cambio (`tc/…/scripts/Battlefield/BattlefieldWG.cpp:553-556`). Retoman al reiniciar. AzerothCore borra gremios en una transacción (`Guild.cpp:1127-1160`) y deja marcas para aplicar al entrar (`Player.h:576`). No les vi alianzas entre gremios ni matrimonio.

## 6. Qué hacer

| Tema | Decisión | Por qué |
|---|---|---|
| Tope de 5, disolución, inscripción, fórmula, tres atacantes | **Rescatar** | Es el juego |
| Duración de las fases | **Rescatar** como archivo | Hoy fija en SQL |
| Baúles 0–9, zen y clave propios, último elegido; fondo y costos del matrimonio | **Rescatar** | El jugador lo ve |
| Próximo asedio | **Rehacer**: calculado con el reloj | No se traba |
| Castillo | **Rehacer**: una fila por estructura, guardar en cada cambio | Hoy se pierde |
| Señales, divorcio, mando | **Rehacer**: una transacción | Ítems y zen |
| Permisos y respuestas de alianza | **Rehacer** y anotarlo | Agujeros |
| Salida del líder | **Rehacer**: disolver | Queda sin cabeza |
| Red propia, F6, `//THISGOOD` | **Descartar** | Peligro |
| Concurso, `shiji`, `banl`, `bs_*`, `loadtime`, `lasttime`, `UnionGuild` | **Descartar**; avisar si traen datos | Sin uso |

## 7. Qué contradice o falta
1. **`zs_count` → `reset_count`** (en una versión anterior de `base-de-datos.md`): todos nacen con 5. Importarlo regala cinco resets.
2. **«Igual al de hoy»** y «manda el ejecutable» no alcanzan cuando el ejecutable y la base se contradicen (castillo, resets para casarse). Propongo seguir la intención y anotarlo.
3. **Faltan tablas:** alianzas, matrimonio, castillo (dueño, tesoro, impuestos, estructuras), inscripciones y ciclos.
4. **Faltan columnas:** VIP por personaje y último baúl elegido en la cuenta.
5. **Desde la etapa 2**, el importador debe traer pareja, fondo y VIP, y tomar `command` de `Leaderpoint`, no de `Quest`, con la regla de 65000.
6. **Varios mundos con la misma base:** falta decir de cuál es el castillo.
7. El divorcio toca a un ausente, o a alguien en otro mundo: tiene que pasar por su fila de guardados.
8. **Bien resuelto:** `vaults`, con posición, zen y clave.
