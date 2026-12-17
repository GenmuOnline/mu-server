# Cortes de conexión y doble ingreso

2026-12-16. El usuario: el cliente es endeble y pierde la conexión seguido; quiere un sistema de reintentos, **rudimentario en el cliente y sólido en el servidor**. Opiniones a ciegas: [Fable](consultas/hilos-y-reconexion-fable.md) y [Astra](consultas/hilos-y-reconexion-astra.md). Coinciden en casi todo.

## Qué hace el cliente 1.02i
Leído en el ejecutable original. **No se probó jugando.**

- **Si se corta adentro del juego, no se cierra:** sigue abierto, sin conexión, con una ventana que vuelve a aparecer (`0x638657`). En el login y en la selección, aceptar el aviso lo cierra.
- **No reintenta solo.**
- **Contesta siempre y al instante el mensaje `0x71`** (`0x4d5910`). Sirve para saber si sigue vivo.
- **Sabe reconectarse sin contraseña** (`B1`, con un código de 16 bytes), pero solo si se lo pide el servidor. Con la conexión ya cortada, nadie se lo pide.
- Rechaza exactamente `127.0.0.1`; otras direcciones de la misma máquina, no.

## Cómo lo hacen los demás
| | Si se corta | Si entra otro con la misma cuenta |
|---|---|---|
| **AzerothCore** | El personaje queda 60 s en el mundo, vulnerable; se cancela el comercio. El que vuelve lo retoma donde estaba, sin cargarlo de la base (`CharacterHandler.cpp`) | Gana el nuevo |
| **OpenMU** | Sale y se guarda. Conserva el lugar en el grupo. Su propio cliente reintenta solo; el original no | Gana el viejo |
| **Hoy** | Tarda hasta 60 s en darse cuenta, y mientras tanto no se puede volver | Gana el viejo |

## Primero, el servidor
Anda con el cliente original, sin tocar nada.

1. **El personaje y la conexión son cosas separadas.** Si se corta, el personaje queda en el mundo 60 segundos, configurable. En zona segura, 10.
2. **El que vuelve lo retoma** donde estaba, con la vida y el lugar que tenga en ese momento. Nunca se carga otra copia de la base: así no se duplica nada.
3. **Si llega otro ingreso con la contraseña correcta,** se le pregunta al viejo con `0x71`, dos veces, 3 segundos cada una:
   - no contesta: entra el nuevo, y retoma el personaje;
   - contesta: gana el viejo. Al nuevo se lo rechaza y al viejo se le avisa.
4. **Vale entre todos los subservidores,** por la sesión única en la base. Un guardado atrasado de la sesión vieja no entra.
5. **El personaje conserva su lugar durante la espera.** Si ocupaba el último, el mundo sigue lleno. Si el jugador vuelve a `mu-world` a tiempo, retoma ese mismo lugar. Si vence el plazo sin que vuelva, se libera el lugar.
   - Por defecto, `mu-login` muestra una carga de 100 y no entrega la dirección de un mundo lleno. Solo puede volver quien se conecte directamente a `mu-world`.
   - Con `allow_full_world_selection = true` en `[worlds]` de `mu-login`, todos los mundos llenos que siguen aceptando jugadores muestran 99 y entregan su dirección. Así el [cliente 1.02i](entrada-y-vip.md#qué-permite-el-cliente-102i) permite elegirlos. La lista todavía no conoce la cuenta. Cualquiera puede obtener la dirección e intentar entrar dentro de los límites de conexión del mundo. Incluso sin personajes retenidos, esos intentos pueden sumar verificaciones de contraseña con Argon2 antes de comprobar el cupo. Al verificar la cuenta, `mu-world` conserva el límite real y rechaza con 4 a quien necesite un lugar nuevo si sigue lleno.
   - La consola sigue indicando que el mundo está lleno. Los mundos ocultos siguen fuera de la lista. Los cerrados o sin renovación vigente siguen inaccesibles. El plazo sigue corriendo mientras se espera la consulta y entre dos lecturas de la lista.
6. **Al anunciar el apagado se cierran los ingresos.** Tampoco se puede tomar el lugar de otra conexión. Si el anuncio llega mientras se espera una respuesta o un bloqueo de la base, se conserva la sesión anterior y el nuevo ingreso recibe 4.

| Mientras está sin conexión | |
|---|---|
| Combate | Le pueden pegar y puede morir. No ataca ni se mueve. Desenchufar no salva |
| Comercio, baúl, tienda, mezcla | Se cancelan en el momento |
| Grupo y evento | Se le guarda el lugar |
| Asedio | Sigue ahí, pero deja de sostener la corona o las palancas |

## Después: el cliente
| Opción | Se gana | Cuesta |
|---|---|---|
| **Nada** | Con lo de arriba ya vuelve a su personaje | Cerrar, abrir y poner la contraseña |
| **Un programa chico en la PC del jugador,** entre el cliente y el servidor, que mantiene viva la conexión del cliente y rehace la otra | Un corte corto no se nota | Es lo más largo de hacer: acordar qué se perdió y seguir el cifrado donde quedó. Puede molestarle a FoxAnti |
| **Una DLL propia** que, al cortarse, use la reconexión que el cliente ya trae | Vuelve solo, sin contraseña | Convivir con FoxAnti. El código de 16 bytes pasa a valer como una contraseña |

**Antes de elegir hay que saber por qué se corta.** Lo marcaron Fable y Astra: si el que corta es el servidor, o FoxAnti, reintentar lo tapa y no lo arregla. Por eso `mu-world` anota en cada corte quién cerró, cómo y cuál fue el último mensaje.

## Estado
El usuario aprobó lo del servidor como primer paso (2026-12-16). Lo del cliente se decide después, con los datos de por qué se corta.

El 2026-12-17 el usuario aprobó el reintento configurable desde la lista de mundos llenos. La opción queda desactivada por defecto.
