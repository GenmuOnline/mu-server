# Entrada, VIP y cola

2026-12-16. Hechos y opciones. Lo que es opinión va marcado. Lo que empieza con «~» es inferido.

## Qué pidió el usuario
- **`mu-login` administra todos los servidores:** la lista, el reparto de carga y, quizás a futuro, una cola.
- Una cuenta puede pasar de un servidor a otro, y algunos piden un permiso, por ejemplo VIP.
- Para el VIP le gusta la idea de OpenMU, que recuerda como un buff especial.

## Quién sabe qué, y cuándo
Orden del cliente 1.02i. No se puede cambiar sin tocarlo.

| Paso | Con quién habla | Qué se sabe del jugador |
|---|---|---|
| 1. Pide la lista | `mu-login` | Solo su dirección de red |
| 2. Elige uno y recibe IP y puerto | `mu-login` | Solo su dirección de red |
| 3. Manda cuenta y contraseña | `mu-world` | La cuenta: recién acá se sabe si es VIP |
| 4. Elige personaje | `mu-world` | El personaje y su nivel |

**Consecuencia:** la lista es igual para todos. El servidor VIP lo ven todos, y el que no es VIP se entera después de poner la contraseña. En WoW el orden es al revés: primero la contraseña, después la lista.

## Cómo es el VIP de OpenMU
Leído en el código, `7dd03ea`. **No es un buff que se vea.** Por dentro se comporta como uno: suma un valor al personaje mientras dura, y lo saca cuando vence.

- **Está en la cuenta, no en el personaje:** una lista de permisos, cada uno con atributo, valor y fecha de vencimiento opcional (`AccountAttributeGrant.cs`). El ejemplo de sus autores es «un VIP comprado por 30 días».
- **Al entrar al juego,** lo vigente se suma a los atributos del personaje. Un reloj lo saca al vencer, sin desconectar (`AccountAttributeGrantPowerUps.cs`).
- **Abre puertas:** cada servidor puede pedir atributos mínimos (`GameServerDefinition.JoinRequirements`). Se mira después de la contraseña y antes de elegir personaje. Los administradores pasan siempre (`LoginAction.cs:367`).
- **El VIP solo no da experiencia.** `IsVip` sirve para la puerta y para poner un mínimo a dos comandos. La experiencia es otro permiso, sobre otro atributo (`BonusExperienceRate`).
- No encontré que traiga un servidor VIP ni permisos ya cargados. Tampoco un ícono o un aviso de que se es VIP.

**Tres cosas para no copiar sin pensarlo:**
1. Un permiso dado con el jugador adentro no se aplica hasta que vuelva a entrar con un personaje.
2. Los permisos iguales **se suman**: comprar dos veces VIP 1 por 30 días da VIP 2 por 30 días, no VIP 1 por 60.
3. La puerta se mira solo al entrar: si vence adentro, se queda hasta que salga.

## Cómo es en servidores actuales
Cinco guías de servidores privados. **Es una muestra chica,** y son dos familias de textos casi iguales, con números que a veces no coinciden.

- El VIP se presenta como **niveles** (gratis, plata, oro). Dos dicen que es un «nivel de cuenta», que plata dura 30 días y que oro lo da la administración.
- Da experiencia, caída de ítems, reset a menor nivel, mejor mezcla, más baúles, más horas de ataque sin estar conectado y más entradas a eventos.
- Cuatro tienen un **mapa** para VIP («VIP Arena»).
- Ninguna lo describe como un buff, ni habla de un servidor aparte solo para VIP.

Es decir: cuenta con nivel y vencimiento, como OpenMU, coincide con lo que muestran. Que sea un buff visible, no lo encontré.

## Cómo es hoy en nuestro repack
- **Puntos:** el VIP es un byte **del personaje** (`Quest`, byte 49). De fábrica da 6 puntos por nivel en lugar de 5, y 8 en lugar de 7 a Magic Gladiator y Dark Lord, más el valor del byte. No vence, y nadie lo escribe.
- **Puerta:** `ConnectMember.txt`, una lista de hasta 60 cuentas por GameServer. Al que no está le contesta que la cuenta no existe (`protocol.cpp:1318`), antes de mirar la contraseña.
- No están conectados entre sí.

## La cola y el reparto, en los demás

| | Reparto | Cola | Permiso |
|---|---|---|---|
| **AzerothCore, TrinityCore** | No hay: el jugador elige su reino | **La tiene el mundo, no el login** (`AddQueuedPlayer`), en memoria, con posición. La saltean los que tienen permiso y, en AzerothCore, el que se cayó hace menos de 60 s | Nivel mínimo por reino. El login muestra el candado y el mundo lo exige |
| **OpenMU repartido** | No hay. Un programa central sabe qué servidores están vivos y cuánta gente tienen (`GameServerRegistry.cs`, 20 s sin señal y sale) | No hay: contesta «lleno» | `JoinRequirements` |
| **[ToCloud9](https://github.com/walkline/ToCloud9)**, agregado para AzerothCore y TrinityCore | Sí: reparte mapas entre varios mundos, y todo el tráfico pasa por un programa intermedio | Las páginas no lo dicen | [AzerothCore](https://www.azerothcore.org/wiki/cluster-mode) lo llama experimental, y avisa que el mundo deja de comprobar contraseña, bloqueos y dueño del personaje: confía en el intermediario |

## Qué permite el cliente 1.02i
Leído en el cliente, a través de MuRet. **Nada de esto se probó jugando.**

- **La lista lleva un número de carga por servidor.** Menos de 100 se puede elegir; de 100 a 127 muestra un aviso de lleno y no entra; 128 o más no hace nada, útil para mantenimiento. Los textos del `Text.bmd` que tenemos para esos tres son «Conecte», «Firewall» y «Preparando».
- **`mu-login` contesta con la IP y el puerto que quiera:** así puede repartir a los que eligen la misma entrada.
- **Una cola con posición se podría mostrar.** El aviso `0D` de tipo 1 no mira si ya se entró, y la pantalla de login dibuja el área de mensajes (`0x5554e0`). Alcanzaría con demorar la respuesta a la contraseña y mandar «Estás en la cola: 12». Los renglones suben y se van, así que hay que repetirlo. No se encontró un tiempo máximo de espera; falta confirmarlo.
- **El rechazo por no ser VIP** usa un número, y el texto está en `Text.bmd`:

| Código | Uso en OpenMU | Texto de nuestro `Text.bmd` |
|---|---|---|
| 9 | Nunca fue VIP | «Nenhuma alteracao»: no sirve |
| 10 | Se le venció | «Sua assinatura acabou» |
| 4 | Lleno | «Servidor esta cheio - MuLords Power ^^» |

  Además del código se puede mandar antes un `0D` con un texto propio, sin tocar el cliente.
- **Iconos de buff:** no encontré que el 1.02i los tenga. Los estados que manda el servidor (`07`) se dibujan como un efecto sobre el personaje.

## Opciones: cómo administra `mu-login`

| Opción | Se gana | Cuesta |
|---|---|---|
| **1. Por la base.** `mu-login` y los mundos no se hablan: leen y escriben la misma base | Lo más simple. Si `mu-login` se cae, los que juegan no se enteran | La cola queda en cada mundo, como en WoW. Los avisos entre mundos necesitan otra vía |
| **2. Conectados.** Cada mundo mantiene una conexión con `mu-login`, le pregunta si alguien puede entrar, y por ahí pasan los avisos entre mundos | Un solo lugar decide permisos, cola y reparto. Resuelve lo que cuesta tener varios mundos | Un protocolo interno que escribir y proteger. Si `mu-login` se cae, no entra nadie nuevo y se cortan los avisos |
| **3. `mu-login` toma la contraseña.** En el paso 2 da **su propia** dirección. El cliente le manda la cuenta, y cuando le toca, `mu-login` lo pasa al mundo con `B1 00` y un código de un solo uso | Como WoW: la contraseña no llega al mundo, y hay una sola puerta para permisos, cola y reparto, que además sabe quién es | Usa un mecanismo del cliente pensado para el asedio, con el jugador ya adentro. ~Desde el login debería terminar en la selección de personajes. Puede no andar, y FoxAnti lo puede trabar |
| **4. Todo pasa por `mu-login`,** como ToCloud9 | Mueve gente entre mundos sin que el cliente lo note | Cada paquete hace un paso más, y si se cae se desconectan todos |

La 3 se puede sumar a la 1 o a la 2.

**Opinión:** probar primero la 3 con el cliente original, porque es lo que describió el usuario y la prueba es chica: un programa descartable que conteste esos pocos paquetes. Si anda, 3 sobre la base (1). Si no anda, 1, y pasar a 2 cuando haya más de un `mu-world`. Cambiaría si se quieren varios mundos desde el principio: ahí la 2 hace falta igual.

## Opciones: cómo se guarda el VIP

| Opción | Se gana | Cuesta |
|---|---|---|
| **A. Como OpenMU:** un permiso por cada atributo, en la cuenta | Se puede dar cualquier cosa a cualquiera | Cambiar lo que da el VIP obliga a tocar cada cuenta |
| **B. La cuenta guarda el nivel y la fecha; qué da cada nivel está en un archivo** | Se cambia para todos con `reload` | Un caso único (experiencia para uno solo) necesita otro nivel |
| **C. Por personaje,** como hoy | Igual que el repack | No sirve para la puerta: se elige personaje después |

**Opinión:** B, con la idea de OpenMU (cuenta, vencimiento y puerta). Muestra de cómo quedaría:

```toml
# Datos de muestra
[vip.1]
name       = "Plata"
experience = 1.25
drop       = 1.10

[[channel]]
name         = "VIP"
required_vip = 1
```

En la base, una fila por cada vez que se dio o compró: cuenta, nivel, desde, hasta, quién lo dio y por qué. Nunca se pisa, así queda el historial. **No se agrega al esquema hasta que se decida.**

## Qué falta decidir
1. Si esto es lo que se quería del VIP, o si tiene que verse en pantalla.
2. Qué da: solo la puerta, o también experiencia, caída, puntos por nivel o comandos.
3. Si es un servidor aparte, un mapa, o ninguno de los dos.
4. Renovar antes de que venza: suma días o sube de nivel.
5. Si vence adentro del servidor VIP: se lo saca, o se queda hasta que salga.
6. Repartir gente entre copias iguales puede separar amigos. Con la 1 y la 2, al elegir no se sabe quién es.
7. Qué opción de administración, después de la prueba.
