# Errores del 1.02i

2026-12-16. Los que se encontraron leyendo los programas viejos. **Ninguno se reprodujo jugando.** El usuario decide qué se hace con cada uno.

**Certeza.** **V:** visto dos veces en el código. **I:** lo dice un informe, con su cita. **D:** deducido.

## A. Pierden o duplican cosas

| | Qué pasa | Cómo quedaría | Certeza | Dónde |
|---|---|---|---|---|
| 1 | Si falla la consulta al abrir el baúl, lo muestra vacío, y al cerrarlo guarda vacío encima del real | Un baúl que no cargó bien no se abre ni se guarda | V | [dataserver](servidores/dataserver.md) §4 |
| 2 | Un comercio se guarda en dos mensajes sueltos: si se corta en el medio, uno queda guardado y el otro no | Los dos lados se guardan juntos, o ninguno | V | §3 |
| 3 | Tirar, levantar, comprar y mezclar no guardan. Quien tiró un ítem puede recuperarlo, y quedan dos | Cada movimiento de un ítem se guarda en el momento | I | §3 |
| 4 | Si falla la búsqueda de lugar al crear un personaje, tapa a otro | Si la búsqueda falla, no se crea nada y se avisa | D | §4 |
| 5 | Con más de 32767 en un atributo falla todo el guardado, sin aviso | Tope configurable, y la base acepta todo hasta ese tope | D | §4 |
| 6 | Morir después de usar un baúl extra escribe su zen en el principal | Cada baúl guarda su propio zen | D | §4 |
| 7 | La pareja, su fondo y el mando del Dark Lord se guardan una sola vez, al salir: un corte los pierde | Se guardan cuando cambian | I | [customdb](servidores/customdb.md) §4 |
| 8 | El castillo no se guarda: tesoro, impuestos y mejoras se pierden al reiniciar | Se guarda en cada cambio | V | §4 |
| 9 | Las señales del asedio se cobran aunque la inscripción falle | Se cobran solo si la inscripción salió bien | I | §4 |
| 10 | Pasar de 65535 en un atributo lo vuelve a 0 | Se frena en el tope | I | `user.cpp:3537` |

## B. Permiten trampas o abusos

| | Qué pasa | Cómo quedaría | Certeza | Dónde |
|---|---|---|---|---|
| 11 | Cualquier miembro del gremio echa a cualquiera, incluso al maestro | Solo el maestro expulsa, y nadie expulsa al maestro | V | [exdb](servidores/exdb.md) §4 |
| 12 | Cualquier miembro mete en el gremio a quien no lo pidió | Hace falta el pedido del jugador y que el maestro acepte | I | §4 |
| 13 | Se puede crear un gremio sin tener el nivel | El servidor comprueba el nivel al crear | I | §4 |
| 14 | Cualquier miembro saca a un gremio de la alianza | Solo el maestro del gremio líder | I | customdb §4 |
| 15 | Un personaje con «webzen» en el nombre tiene permisos de administrador | Es un dato que solo se cambia por consola | I | `user.cpp:1447-1458` |
| 16 | Quien reusa el nombre de un personaje borrado hereda su gremio y sus teclas | Gremio y teclas van con el personaje, no con el nombre | D | exdb §4 |
| 17 | El maestro puede meter órdenes en la base desde el aviso del gremio | El texto nunca se mezcla con la consulta | I | exdb §4 |
| 18 | Contraseñas en texto plano | Argon2id | V | [joinserver](servidores/joinserver.md) §3 |
| 19 | Sin la contraseña se averigua qué cuentas existen y quién está jugando | La misma respuesta si falla la cuenta o la contraseña; «ya conectada», solo con la contraseña correcta | I | §3 |
| 20 | Reconectar da más intentos de contraseña | Se cuentan por cuenta y por dirección | I | §3 |
| 21 | El control de movimiento compara contra un valor que nunca se actualiza | Control nuevo, de distancia y velocidad | I | `MoveCheck.cpp:40` |
| 22 | Un comando oculto borra cinco tablas. **Decidido: no existe** | No existe | V | customdb §4 |

## C. Traban algo

| | Qué pasa | Cómo quedaría | Certeza | Dónde |
|---|---|---|---|---|
| 23 | Saltearse un asedio frena el calendario hasta corregir la base a mano | La próxima fecha se calcula con el reloj | I | customdb §4 |
| 24 | El segundo asedio sin reiniciar usa los atacantes del primero | Se arma de nuevo en cada asedio | D | §4 |
| 25 | Una conexión muerta ocupa la cuenta 60 segundos. Se trata en [`reconexion.md`](reconexion.md) | [`reconexion.md`](reconexion.md) | V | `user.cpp:9846` |
| 26 | Después de 200 elecciones, la lista puede quedar en «ocupado» para siempre | No existe más | I | [connectserver](evidencia/connectserver.md) |
| 27 | Nadie puede crear gremios mientras otro GameServer está arrancando | No depende de los otros | I | exdb §3 |

## D. Se notan al jugar: hay que elegir uno por uno

| | Qué pasa hoy | Opciones | Certeza |
|---|---|---|---|
| 28 | El Dark Lord nace con los números del Dark Knight (28-20-25-10), un hacha y mando 0 | Igual; 26-26-26-26, lo que tiene cargado el GameServer; o los oficiales, que hay que buscar | V |
| 29 | Borrar un personaje no lo saca del gremio | No dejar borrar al maestro, y sacar solo al miembro; no dejar a ninguno; o permitirlo siempre | I |
| 30 | Si se va el gremio líder, la alianza queda sin líder | Se disuelve, como en OpenMU; asciende otro; o el líder no puede irse | I |
| 31 | Un portal puede dejarte en un lugar bloqueado: mira el mapa de salida en lugar del de llegada | Corregir o dejar | I |
| 32 | Una misión puede cobrar el zen más de una vez, si tiene varias partes para la misma clase | Corregir o dejar | I |
| 33 | Para casarse pide «1 reset», pero compara el nivel: lo cumple cualquiera | Nivel, resets, o sin requisito | I |
| 34 | Avisa que la alianza salió bien aunque el otro gremio ya esté en otra | Corregir o dejar | I |
| 35 | Un asesino no puede atacar monstruos en un subservidor sin PvP. **Decidido: juega normal** | | V |

## Propuesta
**Corregir A, B y C.** Nadie los va a extrañar, y en el servidor nuevo no cuesta más hacerlo bien. En los que cambian algo visible (10, 13, 15, 20) se anota en `docs/differences.md`. De D, elegir.

Esta lista no está cerrada: cada etapa puede sumar otros, y se preguntan igual.
