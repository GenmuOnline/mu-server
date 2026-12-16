# Entrada y VIP: consulta a Astra

2026-12-16, GPT-6.3 Astra en «max». Se le dieron los hechos y las ideas que ya habían aparecido, sin decirle cuál prefería nadie. La hizo antes de conocer lo que el usuario decidió después: seguir a OpenMU y un programa por subservidor. **Es una opinión, no una decisión.**

**Sus citas, comprobadas aparte:**

| Cita | Resultado |
|---|---|
| RosarioMU 0.99b | Es así: sala 1 con PK, sala 2 sin, «mismo personaje y misma economía». El VIP se compra por 30 días en la cuenta |
| MuGNN 97d/97j | Es así: una sala VIP sin PvP. Los resets son un tope por sala |
| MUCA Brasil S2.5 | En parte: se elige la sala antes de la contraseña. No dice qué le pasa al que no es Premium |
| Webzen, por horas | La guía de 2004 habla de cobro por hora. Leído en un resumen, no en el texto |
| OpenMU #818 | **No es lo que dice:** trata de compartir mapas de eventos entre servidores |
| MSPro | **No es lo que dice:** es una lista de cuentas y personajes permitidos |
| Las demás | No se comprobaron |

---

**Elegiría E1 con reparto de carga en `mu-login` y un VIP por cuenta que guarde solamente la fecha de vencimiento.** Dejaría E3 como experimento hasta comprobar que realmente funciona.

Los antecedentes que enlazo están documentados. La compatibilidad con tu 1.02i es una inferencia basada en tus hallazgos. No hice pruebas en juego.

## 1. Otras alternativas de entrada

| Alternativa | Funcionamiento, ventajas y costos | ¿Anda? |
|---|---|---|
| **E7. Servidor virtual** | El jugador elige «Sin PvP» y `mu-login` devuelve la dirección de la instancia menos cargada de ese tipo. Reparte automáticamente, aunque puede separar amigos. | Sí |
| **E8. Varias salas en un proceso** | Un `mu-world` escucha varios puertos y mantiene mundos independientes. Facilita los cambios internos, pero una caída afecta a todos. [OpenMU lo discutió](https://github.com/MUnique/OpenMU/issues/818). | Sí |
| **E9. Entregar la conexión abierta** | `mu-login` autentica y entrega la conexión TCP al mundo, incluyendo el estado del protocolo. Evita B1 y el intermediario permanente. Exige compartir máquina y coordinar ambos procesos. [Mecanismo de Linux](https://man7.org/linux/man-pages/man7/unix.7.html). | En principio |
| **E10. Cupos reservados** | Reservar algunas plazas para determinados permisos. Más sencillo que una cola, aunque pueden quedar plazas ociosas. [SourceMod](https://wiki.alliedmods.net/Reserved_slots) lo implementa. | Sí, con carga inferior a 100 |
| **E11. Acceso en dos etapas** | Primero validar cuenta, después personaje, nivel o resets. Permite salas de principiantes y veteranos. El rechazo llega más tarde. [MSPro](https://wiki.muserverpro.com/?id=38). | Sí |
| **E12. Gracia de reconexión** | Una cuenta desconectada recientemente conserva prioridad durante unos segundos. Evita castigar cortes breves, requiere recordar sesiones. [TrinityCore](https://github.com/TrinityCore/TrinityCore/blob/master/src/server/worldserver/worldserver.conf.dist). | Sí |

E10–E12 son políticas combinables con las demás arquitecturas.

**Antecedentes concretos de MU**

- [MuGNN 97d/97j](https://mugnn.games/guide/lista-de-servidores-mugnn) tiene sala VIP PvE y salas diferenciadas por resets.
- [RosarioMU 0.99b](https://rosariomu.com.ar/info) ofrece dos salas con distinto PvP, mismos personajes y economía.
- [MUCA Brasil S2.5](https://guia.mucabrasil.com.br/docs/iniciante/entrando-no-jogo/) permite elegir la sala Premium antes de ingresar la contraseña.
- [MuEmu de Yomalex](https://github.com/Yomalex/MuEmu) registra automáticamente los mundos y comunica su carga al ConnectServer.

No pude confirmar que alguno utilice E3 antes de seleccionar personaje.

## 2. Qué elegiría y qué descartaría

**E1 + E7.** Cada mundo informa periódicamente su dirección, disponibilidad y ocupación. `mu-login` administra la lista y distribuye conexiones entre mundos equivalentes. El mundo valida contraseña, permiso, cupo efectivo y sesión única en PostgreSQL.

Usaría el mismo ejecutable, una configuración común y diferencias por instancia. Para cambiar de servidor, inicialmente volvería a la lista.

- **E2:** la incorporaría si necesito coordinar admisiones o una cola central.
- **E3:** interesante si necesito decidir el destino según la identidad.
- **E4:** demasiado tráfico y dependencia de un proceso central.
- **E5:** el lanzador puede cambiar la lista, pero sigue faltando transmitir la identidad autenticada al cliente.
- **E6:** buena si alcanza con ofrecer mapas exclusivos.
- **E8/E9:** complejidad innecesaria inicialmente.

Un detalle importante: **si querés cola, mostrar 100 de carga impide llegar a ella**. Tendrías que mostrar, por ejemplo, 99 y admitir la espera después de autenticar.

## 3. Qué puede salir mal con E3

Hay un problema anterior a B1. Si todos los botones devuelven la misma IP y puerto de `mu-login`, ¿cómo sabe la segunda conexión qué servidor eligió el jugador? Usaría un puerto por destino lógico. Asociarlo por IP falla con conexiones compartidas.

**Seguridad y consistencia**

- Código aleatorio criptográfico de 128 bits, opaco, de un solo uso, asociado a cuenta, destino y sesión. Vencimiento breve desde su emisión. [Criterios de OWASP](https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html).
- La transformación de la DLL no garantiza confidencialidad. Un código interceptado sigue siendo una credencial.
- Una sola sesión por cuenta, con estados `esperando → transfiriendo → conectada`. Reservar plaza y consumir el código atómicamente.
- Si se corta antes del canje, vencen la reserva y el código. Si se corta después, el mundo libera la sesión. Una desconexión vieja nunca debe liberar una sesión nueva.

**Probaría en este orden**

1. B1 con la DLL activa, antes de aceptar la cuenta y sin personaje seleccionado.
2. Recepción íntegra de los 16 bytes y llegada efectiva a selección de personajes.
3. Espera prolongada con avisos y posterior transferencia.
4. Dos ingresos simultáneos, código vencido, reutilizado o presentado en otro mundo.
5. Cortes y reinicios en cada etapa de la transferencia.

Si falla el primer punto, abandonaría E3.

## 4. VIP y otras alternativas

Hay antecedentes interesantes además de V1–V4.

- **V5. Solo vencimiento por cuenta.** Un único VIP, sin niveles. Es mi elección por simplicidad.
- **V6. Saldo de horas jugadas.** Webzen ofrecía acceso por horas ya en 2004. Favorece al jugador ocasional, exige contabilizar tiempo y recuperar cortes. [Informe de Webzen](https://www.sec.gov/Archives/edgar/data/1266467/000095010305001663/webzen_20f.htm).
- **V7. Objeto equipado.** Beneficio mientras se lleva puesto. [MU Next S6](https://wiki.munext.online/) usa mascotas y anillos con experiencia adicional. Ocupa equipamiento y complica el comercio.
- **V8. Beneficio por pertenencia.** Se deriva del gremio o grupo. Tiene precedente en el acceso a Land of Trials del [gremio ganador](https://mu-reber.lgplay.net/info/). Complica las altas y bajas colectivas.
- **V9. Beneficio por cantidad de usos.** Por ejemplo, veinte entradas bonificadas. Similar a los [potenciadores por partidas de War Thunder](https://wiki.warthunder.com/awards/5028-boosters). Exige descontar usos sin duplicarlos.

Todos son posibles desde el servidor. V7 requiere un objeto que el cliente pueda representar. V7–V9 sirven mejor para beneficios específicos que para autorizar un servidor entero.

### Comportamiento en caliente

| Modelo | Renovación anticipada | Vence jugando | Alta jugando |
|---|---|---|---|
| V1. Permisos | Extender cada permiso | Retirar cada efecto | Recalcular |
| V2. Nivel | Extender, definir cambios de nivel | Volver a normal | Recalcular |
| V3. Consumible | Acumular duración o impedir uso | Retirar efecto | Al consumir |
| V4. Personaje | Requiere agregar vencimiento | El byte actual no vence | Actualizar personaje |
| V5. Solo fecha | Sumar tiempo restante | Retirar beneficios | Actualizar cuenta |
| V6. Horas | Sumar saldo | Al agotarse | Sumar saldo |
| V7. Equipado | Reparar o extender duración | Desequipar o desactivar | Al equipar |
| V8. Grupo | Renovar pertenencia | Al perderla | Al incorporarse |
| V9. Usos | Sumar usos | Al agotarse | Sumar usos |

**Todos permiten recarga de beneficios** si TOML/Lua define las reglas y se recalculan los efectos activos. Los puntos ya otorgados al subir de nivel requieren una decisión aparte.

[X-Team S6](https://www.xteamdev.com/features) documenta beneficios configurables por nivel de cuenta. [IGCN](https://www.igcn.mu/apps/server/feature-list/) permite definir tipos VIP y restringir mapas.

Para V5 usaría `vip_hasta` y renovaría con `máximo(ahora, vencimiento) + duración`. Sin tarea diaria. El mundo detecta el vencimiento y recibe o consulta periódicamente las altas. En servidor exclusivo, avisaría y devolvería al jugador a la lista al vencer.

Pasaría a V2 cuando exista un segundo plan real, y a V1 cuando se vendan beneficios independientes.

## 5. Qué está mal planteado

- **«Que mu-login administre todo»** mezcla administración, distribución, autenticación y transporte. Son responsabilidades separables.
- **«VIP por tabla»** es ambiguo. Rechazar una lista manual tiene sentido. Rechazar toda persistencia obliga a encontrar otra fuente durable para las compras.
- **«Buff especial»** mezcla el derecho adquirido con su representación. Podés guardar el vencimiento en la cuenta y generar el buff al entrar, mostrarlo mediante texto y retirarlo automáticamente.
- **«Quizás una cola»** está empujando una arquitectura que todavía no necesitás.

Mi recomendación final es **E1 + E7 + V5**. Probaría B1 por separado, porque puede resultar muy útil para futuros cambios de servidor sin contraseña, incluso si nunca lo usás para el ingreso inicial.
---

<details><summary>La consulta completa</summary>

Contestá en español, claro y corto. No edites archivos. No hace falta que coincidas con nada de lo que leas acá: si algo está mal planteado o falta una opción, decilo.

# Contexto
Servidor nuevo de MU Online en Rust, para un cliente original 1.02i (Season 1) que no se puede modificar por dentro, aunque sí se puede distribuir con archivos de datos propios. El cliente corre con una DLL antitrampas de terceros que transforma los paquetes. Lo mantiene una persona. PostgreSQL. Reglas y números en archivos TOML y Lua que se recargan sin reiniciar. Dos programas: `mu-login` (hoy: da la lista de servidores) y `mu-world` (el juego, uno o varios). Regla del dueño: no crear nada hasta que se necesite.

# Qué quiere el dueño
- Que `mu-login` administre todos los servidores: lista, reparto de carga y, quizás más adelante, una cola de espera.
- Subservidores (con PvP, sin PvP, VIP...) sin duplicar programas ni datos. Una cuenta puede pasar de uno a otro, y algunos piden un permiso.
- VIP. Le atrae la idea de un "buff especial" para la cuenta VIP. No le gusta lo que llama "VIP por tabla". No aclaró qué entiende por eso: puede ser una lista de cuentas cargada a mano, o una columna o tabla en la base.

# Hechos del cliente 1.02i
Leídos en el desensamblado del ejecutable original. No se probaron jugando.
1. Orden fijo: se conecta al servidor de lista; recibe la lista; el jugador elige; recibe IP y puerto; se conecta ahí; recién entonces manda cuenta y contraseña. Al elegir no manda ninguna identidad.
2. La lista es código de servidor + un byte de carga. Menos de 100: se puede elegir. De 100 a 127: aviso de lleno y no entra. 128 o más: no hace nada. El nombre del grupo sale de un archivo de datos del cliente.
3. Después de mandar la contraseña espera sin límite de tiempo. Mientras espera, la pantalla muestra renglones de texto, y el servidor puede agregar los suyos con un paquete de aviso.
4. Hay un paquete servidor→cliente (`B1 00`: IP, puerto y 16 bytes de código) que hace que el cliente cierre, se conecte a otra dirección y se presente con `B1 01` (cuenta, personaje si lo hay, y esos 16 bytes), sin volver a pedir la contraseña. Se creó para el asedio al castillo, con el jugador adentro. En el código solo exige que ya se haya mandado la cuenta; no mira en qué pantalla está. Si después recibe "cuenta aceptada", pasa a la selección de personajes.
5. No se sabe si la DLL antitrampas deja pasar `B1`.
6. El servidor puede mandar al cliente de vuelta a la lista; ahí se desconecta y tiene que poner la contraseña otra vez.
7. La dirección del servidor de lista la toma de una clave del registro de Windows que lee la DLL. Un lanzador puede escribirla.
8. No se encontraron íconos de buff en esta versión. Hay estados que se dibujan como efecto sobre el personaje, y mensajes de texto.
9. El rechazo de la contraseña es un número; el texto de cada número está en un archivo de datos del cliente.

# Hechos de otros proyectos
- AzerothCore y TrinityCore: la contraseña va antes que la lista. El servidor de login muestra población y un candado por nivel de permiso. La cola la lleva el mundo, en memoria.
- OpenMU: mismo orden que el punto 1 para todas las versiones de cliente. La cuenta tiene "permisos" (atributo, valor, vencimiento opcional) guardados en la base; se suman al personaje al entrar y se quitan al vencer; un servidor puede exigir un mínimo, y lo mira después de la contraseña. Varios permisos iguales se suman. Aparte, para clientes modificados, acepta un ticket de un solo uso emitido por una web. En Season 6 tiene ítems ("sellos") que dan un buff con ícono; terminan al salir del juego.
- MU oficial (Webzen, guía de 2010, otra versión de cliente): un "canal dorado" pago. Ticket de 7 días que no queda en el inventario, tiempo restante a la vista en la selección de personajes, más experiencia y más entradas a eventos; al vencer, desconecta; no se puede comprar otro con uno vigente.
- Servidores privados de MU: es común una columna de nivel y otra de vencimiento en la tabla de cuentas, y una tarea diaria que baja los vencidos.
- El servidor del que se parte: VIP por personaje (un byte sin vencimiento que solo da más puntos por nivel), y una lista en un archivo con hasta 60 cuentas para entrar a un servidor.

# Ideas que ya aparecieron
El orden es al azar. No se eligió ninguna.

Entrada:
- E1. `mu-login` solo da lista y dirección. El mundo recibe la contraseña y decide permiso y cupo leyendo la base.
- E2. Igual, pero el mundo mantiene una conexión con `mu-login` y le pregunta.
- E3. `mu-login` da su propia dirección en el paso 4 del orden, recibe la contraseña, decide permiso, cola y destino, y pasa al jugador con `B1`.
- E4. Todo el tráfico del juego pasa por `mu-login`.
- E5. Un lanzador pide la contraseña antes de abrir el cliente.
- E6. No hay servidor VIP en la lista: se entra igual que todos, y desde adentro se pasa a un mapa o canal VIP.

VIP:
- V1. Un permiso por atributo en la cuenta, con vencimiento.
- V2. La cuenta guarda nivel y vencimiento; qué da cada nivel está en un archivo.
- V3. Un ítem que se consume y da el beneficio por un tiempo.
- V4. Por personaje.

# Qué te pido
1. **Enumerá otras alternativas** que conozcas para la entrada y para el VIP, aparte de esas. Incluí las que usan o usaron servidores de MU (0.97, 0.99b, Season 1 a 6, MuEmu, IGCN, X-Team u otros) y otros juegos, si las conocés. Para cada una: cómo funciona en dos o tres renglones, qué se gana, qué cuesta, y si anda con un cliente que cumple los hechos de arriba. Marcá qué sabés con seguridad y qué es de memoria o inferido. No inventes para llenar la lista.
2. De las que ya aparecieron y las tuyas, ¿cuáles descartarías y por qué? ¿Cuál elegirías para la entrada y cuál para el VIP? ¿Qué dato te haría cambiar?
3. ¿Qué puede salir mal con E3? Seguridad del código de 16 bytes, doble ingreso, qué pasa si el jugador se cae en el medio, y qué probarías primero, en orden.
4. ¿Cómo se lleva cada opción del VIP con: renovar antes de que venza, que venza con el jugador adentro, dar VIP mientras juega, y cambiar los beneficios sin reiniciar?
5. ¿Hay algo mal planteado en esta consulta, o alguna frase que empuje hacia una respuesta?

</details>
