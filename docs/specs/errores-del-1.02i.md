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
| 5 | Con más de 32767 en un atributo falla todo el guardado, sin aviso | **Tope de 64.000.** Al llegar no se suma más, ni con el botón ni por comando. [`resets.md`](resets.md) | D | §4 |
| 6 | Morir después de usar un baúl extra escribe su zen en el principal | Cada baúl guarda su propio zen. El baúl extra es el que se elige con `/vault 1`, `/vault 2`… | D | §4 |
| 7 | La pareja, su fondo y el mando del Dark Lord se guardan una sola vez, al salir: un corte los pierde | Se guardan cuando cambian | I | [customdb](servidores/customdb.md) §4 |
| 8 | El castillo no se guarda: tesoro, impuestos y mejoras se pierden al reiniciar | Se guarda en cada cambio | V | §4 |
| 9 | Las señales del asedio se cobran aunque la inscripción falle | Se cobran solo si la inscripción salió bien | I | §4 |
| 10 | Pasar de 65535 en un atributo lo vuelve a 0 | El mismo tope de 64.000 | I | `user.cpp:3537` |

## B. Permiten trampas o abusos

| | Qué pasa | Cómo quedaría | Certeza | Dónde |
|---|---|---|---|---|
| 11 | Cualquier miembro del gremio echa a cualquiera, incluso al maestro | **Como OpenMU:** cada uno puede salir solo, y solo el maestro echa a otro. Si el maestro sale, el gremio se deshace. Pide el código personal | V | [exdb](servidores/exdb.md) §4 |
| 12 | Cualquier miembro mete en el gremio a quien no lo pidió | Hace falta el pedido del jugador y que el maestro acepte | I | §4 |
| 13 | Se puede crear un gremio sin tener el nivel | El servidor lo comprueba. **Configurable, por nivel y por resets** del personaje | I | §4 |
| 14 | Cualquier miembro saca a un gremio de la alianza | Solo el maestro del gremio líder | I | customdb §4 |
| 15 | Un personaje con «webzen» en el nombre tiene permisos de administrador | **No existe.** El nombre no da ningún permiso: [`administradores.md`](administradores.md) | V | `user.cpp:1447-1458` |
| 16 | Quien reusa el nombre de un personaje borrado hereda su gremio y sus teclas | **Como OpenMU:** no se puede borrar un personaje que está en un gremio. Primero sale; el maestro, lo deshace | D | exdb §4 |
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
| 26 | Después de 200 elecciones, la lista puede quedar en «ocupado» para siempre | No existe más, salvo que aparezca una razón | I | [connectserver](evidencia/connectserver.md) |
| 27 | Nadie puede crear gremios mientras otro GameServer está arrancando | No depende de los otros | I | exdb §3 |

## D. Se notan al jugar

| | Qué pasa hoy | Decidido | Certeza |
|---|---|---|---|
| 28 | El Dark Lord nace con los números del Dark Knight (28-20-25-10), un hacha y mando 0 | **Los oficiales: 26 de fuerza, 20 de agilidad, 20 de vitalidad, 15 de energía y 25 de mando** ([Webzen](https://muonline.webzen.com/en/gameinfo/guide/detail/8), y los mismos en OpenMU, `ClassDarkLord.cs:37-41`) | V |
| 29 | Borrar un personaje no lo saca del gremio. **Decidido: como OpenMU, ver el 16.** El cliente 1.02i ya trae el aviso: «no podés borrar un personaje que pertenece a un gremio» | | I |
| 30 | Si se va el gremio líder, la alianza queda sin líder | **La alianza se deshace,** como en OpenMU | I |
| 31 | Un portal puede dejarte en un lugar bloqueado: mira el mapa de salida en lugar del de llegada | **Se corrige:** mira el mapa de llegada | I |
| 32 | Una misión puede cobrar el zen más de una vez, si tiene varias partes para la misma clase | **Se corrige:** cobra una vez | I |
| 33 | Para casarse pide «1 reset», pero compara el nivel: lo cumple cualquiera | **Pide el reset de verdad** | I |
| 34 | Avisa que la alianza salió bien aunque el otro gremio ya esté en otra | **Se corrige:** avisa lo que pasó | I |
| 35 | Un asesino no puede atacar monstruos en un subservidor sin PvP. **Decidido: juega normal** | | V |
| 36 | Al salir alguien del medio del grupo, la lista puede mostrar al siguiente miembro con la barra de quien se fue. [F73 y F74](evidencia/etapa-4.md#grupo) muestran cómo se numeran los avisos. Falta comprobarlo en pantalla | **Se adopta el orden de OpenMU.** Los de atrás suben, se renumeran y los nuevos entran al final. La lista, la vida y las órdenes de salida y expulsión usan el mismo número ([tarea 27](planes/2026-12-22-etapa-4-combate.md#27-compartir-la-vida-y-la-xp-del-grupo), decisión del 26 de diciembre de 2026) | D |

## Qué respondió el usuario (2026-12-16)
- **Del 1 al 27: se corrigen todos,** con los cambios que figuran en el 5, 10, 11, 13, 15, 16 y 26. El 25, como primer paso.
- **Del 28 al 35: decididos,** en la tabla D. No falta ninguno.

**Sobre el 15, revisado otra vez en el código** (`user.cpp:1447-1462`): alcanza con que el nombre contenga «webzen» o «Webzen» para quedar como administrador. Ese permiso evita que le peguen (`ObjAttack.cpp:33`) y que los monstruos lo busquen (`gObjMonster.cpp:2836`), y habilita los comandos de administrador (`GMMng.cpp`). Hoy solo lo frena `badsyntax.txt`, la lista de palabras del DataServer: [detalle](reglas-de-nombres-de-jugadores.md).

Esta lista no está cerrada: cada etapa puede sumar otros, y se preguntan igual.
