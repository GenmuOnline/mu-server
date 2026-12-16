# JoinServer: qué hace y qué se rescata

2026-12-15. Solo lectura. `0x…`: función del JoinServer (`ghidra/out/all/`, `disasm/`). Archivo suelto: GameServer (`gameserver/src/integrated/win32-vc6/`). **~** = supuesto; lo demás, comprobado en el código o la evidencia guardada.

**En una línea:** comprueba la clave, impide el doble ingreso y cobra. Este GameServer usa seis códigos; lo demás es cobro, administración o restos.

## 1. Mensajes

TCP 55970. → va, ← vuelve.

| Código | Para qué | ¿Se usa? |
|---|---|---|
| `00` →← | Presentarse: puerto, tipo, nombre | Sí. `JSProtocol.cpp:65`, `0x407f34` |
| `01` → | Ingreso: cuenta, clave, lugar, IP | Sí. `protocol.cpp:1337` |
| `01` ← | Resultado, lugar, cuenta, número de cuenta, código personal | Sí. `JSProtocol.cpp:104`, `0x408d1e` |
| `02` → | Entró, pero ya se fue: liberar | Sí. `JSProtocol.cpp:159` |
| `05` → | Salió: cuenta | Sí. `user.cpp:2497`, `2628` |
| `06` ← | Cobro y vencimiento; el jugador ve un aviso | Sí. `0x40941b`, `user.cpp:2376` |
| `08` ← | Otro intentó entrar con tu cuenta | Sí. `0x40c3bd`, `JSProtocol.cpp:249` |
| `07` ← | Se acabó lo pago: expulsar | Solo cuentas pagas. `0x40cf46` |
| `31` → | Contar un corazón (evento) | Se manda; su tabla no existe. `gObjMonster.cpp:3444` |
| `09`, `40`, `41` ← | Expulsar, avisar a todos, avisar a uno | ~Los pide otra herramienta con `A0`–`A4`; `41` también avisa vencimientos |
| `20`, `60`–`62` ← | Cerrar en 3 minutos, eventos, recargar | Botones de su ventana. `0x409da7`, `0x409e07`, `0x409dd8` |
| `04`, `06`, `11`, `30` → | Bloqueo, consulta, prueba, corazones | Restos: nadie llama esas funciones |
| UDP `02` | Cada segundo, al ConnectServer: paquetes sin atender | Sí. `0x41325f` |

**Errores en los docs de la rama:** el doble ingreso manda `08`, no `09`; `A2` muestra un texto, no desconecta; el envío UDP existe; lo que llama «ServerCode» es la IP (`protocol.cpp:1341`). La inyección SQL no está en la cuenta, que se filtra (`0x411975`), sino en la IP y en el nombre del GameServer (`0x402e8a`).

## 2. Las reglas

| Resultado | Qué lo provoca |
|---|---|
| 1 | Entró |
| 15 | Entró con los ítems bloqueados (`bloc_code` = `F`). Al cliente le llega 1 (`JSProtocol.cpp:141`) |
| 0 | Clave mala o vacía |
| 2 | No existe; comilla o espacio; **falló la consulta** (`0x401cea`); o no está en `ConnectMember.txt`, lista opcional (`protocol.cpp:1295`) |
| 3 | Ya conectada |
| 4 | Mundo lleno, al conectar y salvo IP de `Iplist.dat` (`user.cpp:2027`); o JoinServer sin lugar |
| 5 / 14 | Cuenta bloqueada: `bloc_code` mayor que `0` / igual a `A` |
| 6 | Otra versión de cliente; corta (`protocol.cpp:1276`) |
| 8 | Cuarto intento en la misma conexión; corta **aunque la clave sea buena** (`JSProtocol.cpp:147`) |
| 9 | Sin fila en `VI_CURR_INFO` |
| 17 | Menor de 15 años; solo en coreano (`JSProtocol.cpp:115`) |
| 208 / 209 | Venció / sin puntos |

El cliente distingue todos menos el 14, que muestra el texto genérico (según MuRet, `Notices.cpp:119`).

- **Ya conectada:** el que llega recibe 3; el de adentro sigue y ve un aviso. La lista vive en la memoria del JoinServer, que escribe `MEMB_STAT` y no la lee.
- **Se cae el GameServer:** al cortarse el TCP, libera todas sus cuentas (`0x407a95`, `0x40a876`). Si la máquina desaparece, quedan trabadas: sin latido.
- **Se cae el JoinServer:** el GameServer pregunta en una ventana si cerrar (`GameMain.cpp:895`) y no se reconecta. Al volver, la lista está vacía: ~quien seguía jugando puede entrar por otro mundo.
- **Salir:** el `05` sale pegado al guardado, sin esperar que se grabe (`user.cpp:2494-2497`). ~Reingresar rápido puede cargar datos viejos.
- **Cobro** (`0x403377`): gratis, por fecha o por puntos. Puntos no puede renovar: falta una columna (`database/docs/00_EVIDENCE_PACK.md` §4).
- **Código personal:** hoy se exige para borrar un personaje (`protocol.cpp:1540`); el repack lo quitó del baúl y del gremio (`:4802`, `:5780`). Se compara un pedazo según el idioma: con 0 o 3, siete letras desde la séptima (`user.cpp:2761`).
- **Cola:** no hay. El ConnectServer contesta «ocupado» si el JoinServer tiene más de 150 paquetes pendientes.
- **Límites:** 45.000 cuentas, 201 conexiones, 50.000 paquetes; dos pedidos en menos de 300 ms cortan (`protocol.cpp:1301`); 30 s para ingresar y 60 callado (`user.cpp:9881`). El de 30 s por IP no corre: nadie llama a `AcceptSocket`.

## 3. Qué está mal

| Práctica | Consecuencia |
|---|---|
| El puerto atiende a cualquiera, sin clave (`0x40a9c0`) | Cualquiera pasa por GameServer: prueba claves sin límite, libera cuentas en uso e inyecta SQL |
| Claves en texto plano; si falla la consulta, van al registro (`0x401cea`) | Una copia las entrega todas |
| Mira «ya conectada» antes que la clave (`0x408ecd`); 0 y 2 son distintos | Sin la clave se averigua qué cuentas existen y quién juega, y se lo molesta |
| Los fallos se cuentan por conexión (`user.cpp:2059`) | Reconectar da más intentos |
| Base caída = «no existe» | Engaña al jugador |
| Un hilo espera a SQL con el candado global (`0x4069a8`) | Una consulta lenta frena a todos |
| Copia el paquete a 1024 bytes sin mirar el largo (`0x40624d`) | ~Uno más largo pisa la pila |
| `05` cierra por nombre, venga de quien venga (`0x40cb2f`) | ~Un aviso atrasado cierra la sesión nueva |
| Disparador `MEMB_STAT_U` roto (`00_EVIDENCE_PACK.md:109`) | Cada cambio se deshace |
| Historial en una tabla por día que no está, con el error silenciado (`0x4026ca`) | ~No queda registro de ingresos |

## 4. Los otros

| | AzerothCore | TrinityCore | OpenMU |
|---|---|---|---|
| **Ya conectada** | Entra la nueva y echa a la vieja (`WorldSessionMgr.cpp:342`) | Igual (`World.cpp:361`) | Como hoy: rechaza y avisa (`GameServer.cs:414`). **Reserva antes de cargar**, para no duplicar (`LoginAction.cs:282`) |
| **Claves fallidas** | Al tope, bloquea dirección o cuenta 10 minutos. Apagado de fábrica (`AuthSession.cpp:601`) | Igual (`LoginRESTService.cpp:327`) | No encontré tope. Contesta lo mismo si la cuenta no existe (`LoginAction.cs:162`) |
| **Sesión huérfana** | Cada mundo borra las suyas al arrancar y al apagar (`Main.cpp:381`, `486`) | Igual (`Main.cpp:323`, `415`) | Repartido: las borra al arrancar el mundo o al darlo por caído (`LoginStateCleanup.cs:65`, `83`) |
| **Cola** | Con posición; el recién caído la saltea (`WorldSessionMgr.cpp:410`) | Igual (`World.cpp:407`) | No: «lleno» |
| **Bloqueos** | Dirección, antes de leer; cuenta, con vencimiento (`AuthSession.cpp:206`, `402`) | Igual (`IpBanCheckConnectionInitializer.cpp:30`, `WorldSocket.cpp:810`) | Cuenta, fijo o temporal (`LoginAction.cs:200`) |

El cliente 1.02 no tiene una pantalla de cola. ~Podría mostrar la posición como un mensaje en el login: [`entrada-y-vip.md`](../entrada-y-vip.md).

## 5. Qué hacer

| Qué | Decisión | Por qué |
|---|---|---|
| Resultados 0 a 6 y 8; 300 ms, 30 s y 60 s | Rescatar | Los nota el cliente |
| Rechazar con 3 y avisar | Rescatar, con la clave primero | Como hoy, sin espiar |
| Cuarto intento | Rescatar, y contar por cuenta y dirección | Hoy no frena |
| Ítems bloqueados y código personal | Rescatar | Reglas vigentes |
| Liberar la cuenta | Rehacer: después del último guardado | Evita duplicados |
| Mundo caído | Rehacer con latido | Hoy puede trabar cuentas |
| Base caída, historial de ingresos | Rehacer: mensaje propio y una tabla | Hoy engaña y no queda |
| Expulsar, avisar, cerrar, recargar | Rehacer en consola | Hoy, sin clave |
| Aviso UDP | Atenderlo hasta la etapa 6, solo para el mundo viejo | No dice nada de `mu-world` |
| Cobro, edad, corazones, `A0`–`A4`, `MEMB_STAT` | Descartar | Sin uso o rotos |
| Cifrado XOR entre servidores | Descartar; el del cliente queda | `mu-world` debe deshacerlo (`protocol.cpp:1287`) |

## 6. Contra el diseño

**Contradice:** nada de fondo. La clave en `mu-world` y la sesión única coinciden con hoy.

**Falta**
1. **Quién gana un doble ingreso.** Hoy pierde el que llega. Propongo mantenerlo, salvo que el mundo de la sesión vieja esté muerto.
2. **Cuándo se borra la sesión:** junto con el último guardado, no antes.
3. **Un mundo que no vuelve:** el esquema no dice cómo se vence su sesión. Al ingresar, descartar la de un mundo con `last_seen_at` viejo u otro `run_id` (la sesión no lo guarda).
4. **Bloqueos:** `banned_until` no distingue 5 de 14; falta bloquear direcciones y contar fallos.
5. **Código personal:** `personal_code_hash` solo sirve con el pedazo exacto que se compara, según `Language` en `commonserver.cfg`.
6. **Importador:** traducir `bloc_code` y decidir sobre las cuentas sin fila de cobro, que hoy no entran.
7. **Plan de la etapa 1, paso 4:** cambia a quién avisa el GameServer, no el JoinServer (`/ca` y `/cp`, `0x4058ee`): `mu-login` no sabrá que está cargado.
8. **Avisos a todos los mundos:** hoy salen de un solo lugar; después, de cada consola.
9. **El aviso de cobro** que el jugador ve al entrar desaparece: anotarlo como diferencia.
