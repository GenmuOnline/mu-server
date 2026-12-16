# Qué se rescata del servidor 1.02i

El servidor nuevo es **una recreación, no una copia** (aclarado por el usuario el 2026-12-15). Del 1.02i se toma lo que el jugador ve y juega. Los errores, los agujeros y los comandos ocultos no se copian.

## A dónde va cada programa viejo

| Programa viejo | Qué hacía | Dónde queda | Detalle |
|---|---|---|---|
| ConnectServer | Lista de servidores | `mu-login` | [evidencia](evidencia/connectserver.md) |
| JoinServer | Contraseña y doble ingreso | `mu-world`, al entrar | [informe](servidores/joinserver.md) |
| DataServer, dos copias | Traducir mensajes a SQL | `storage` | [informe](servidores/dataserver.md) |
| ExDB | Repetir los gremios a todos los servidores | sistema `guild` | [informe](servidores/exdb.md) |
| CustomDB | Alianzas, asedio, matrimonio, baúles extra | un sistema cada uno | [informe](servidores/customdb.md) |
| Eventos y ranking | Nada, con la configuración de hoy | afuera | [informe](servidores/eventos-y-ranking.md) |
| GameServer | El juego | núcleo y sistemas | |
| MyDll | Sistemas nuevos, reglas y traducción de paquetes | sistemas, reglas, `protocol` y `obfuscation` | [arquitecturas](arquitecturas.md) |

Ocho programas que se hablaban por red, sin contraseña, pasan a ser dos y una base.

## Reglas escondidas que hay que llevar
Estaban en procedimientos de la base o en programas auxiliares. Copiando solo las tablas se perdían.

| Regla | Etapa | Dónde va |
|---|---|---|
| Nombre: sin espacio ni apóstrofo, sin palabras prohibidas, distinto de ítems, monstruos y habilidades | 2 | regla de la generación |
| Cinco personajes por cuenta, en el primer lugar libre | 2 | datos |
| Magic Gladiator: hace falta un personaje de nivel 220 | 2 | datos |
| Con qué números y equipo nace cada clase | 2 | datos |
| Cuarto intento de contraseña: corta | 2 | `mu-world` |
| El personaje tiene que ser de la cuenta: hoy solo lo controla el DataServer | 2 | `storage` |
| Teclas y opciones del cliente | 2 | `characters.client_settings` |
| Baúles 0 a 9, cada uno con su zen y su clave; se recuerda el último elegido | 3 | `vaults`, `accounts.selected_vault_position` |
| Gremio: nivel para crear, de 3 a 8 bytes de nombre, tope de nivel del maestro ÷ 5, aviso de hasta 58 | 5 | sistema `guild` |
| Guerra: 1 punto por muerte, 2 por el maestro, gana quien llega a 20 | 5 | sistema `guild` |
| Alianza: hasta 5 gremios con el líder; con uno o ninguno se disuelve | 5 | sistema `alliance` |
| Asedio: inscripción hasta la hora 72, señales hasta la 125, batalla a la 163; atacan los tres mejores por 5 × señales + miembros | 5 | datos del sistema `castle_siege` |
| Matrimonio: fondo común y costo del divorcio | 5 | sistema `marriage` |

## Errores que no se copian
**Dos veces:** lo encontró un informe y lo comprobé después en el código. **Informe:** lo dice el informe, con su cita; no lo volví a mirar. Nada de esto se reprodujo jugando. Para el servidor nuevo no hace falta: se hace bien desde el principio.

| En el 1.02i | En el nuevo | De dónde sale |
|---|---|---|
| Si falla la consulta al abrir el baúl, contesta «es nuevo», y al cerrarlo guarda vacío encima | «No hay» y «falló» son respuestas distintas. Lo que no se cargó bien no se puede guardar | dos veces |
| Cualquier miembro del gremio echa a cualquiera, incluso al maestro | Cada pedido comprueba el cargo | dos veces |
| Un comando oculto borra cinco tablas | No existe | dos veces |
| El castillo nunca se guarda: escribe columnas que no existen | Una fila por estructura, guardada en cada cambio | dos veces |
| Un comercio se guarda en dos mensajes sueltos | Una transacción | dos veces |
| Contraseñas en texto plano | Argon2id | dos veces |
| Saltearse un asedio traba el calendario | La próxima fecha se calcula con el reloj | informe |
| Tirar y levantar no guardan: se duplica | El ítem es una fila que cambia de dueño | informe |
| Permiso de GM por tener «webzen» en el nombre | Una columna que solo cambia la consola | informe |
| «Ya conectada» se mira antes que la contraseña | Primero la contraseña | informe |
| Quien reusa el nombre de un personaje borrado hereda su gremio y sus teclas | Todo se une por clave | informe, deducido |
| El aviso del gremio se pega sin filtrar en la consulta | Consultas con parámetros | informe |

Cada diferencia, cuando se construya, va a `docs/differences.md` del proyecto, con la prueba que la muestra.

## Casos en que el 1.02i no es claro
El Dark Lord, borrar un personaje con gremio, y la alianza que se queda sin líder están abiertos: [`errores-del-1.02i.md`](errores-del-1.02i.md), del 28 al 30. El borrador del esquema hoy rechaza borrar al maestro y saca del gremio al miembro; se ajusta a lo que se elija.
