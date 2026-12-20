# Aparición de jugadores sin lanzar teleport

Cuando un personaje entra al mundo o a la vista de otro, el observador debe
verlo con su clase y equipo sin que lance teleport. El recién llegado también
debe ver normalmente a quienes ya estaban. El bit 15 de la clave sigue
marcando únicamente la llegada al mundo.

En `PlayersAppear` (`C2 12`), el nibble bajo de `class_and_state` debe ser cero
para estas apariciones. El nibble alto conserva la clase. El estado `1` es una
acción especial, no el estado normal de un jugador.

## Evidencia del cliente original

El build de VMXP tiene SHA-256
`c32bbd5f16ca400c7cfc71fa5f4cd573c57f146dd19a6da52fdd1007abaca26a`.
En la decompilación del repack, revisión `7253ea15389320b68883d2711b1ee4d78a7ef161`:

- [`0x004c8860`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/004c8860_FUN_004c8860.c)
  lee el byte en registro + 4, separa la clase y evalúa el estado con `& 0x0f`.
  Sólo los estados 1 a 4 seleccionan una acción especial. El estado 1 llama
  a `0x0053d930`; cero omite ese bloque. El bit 15 se procesa por separado.
- [`0x0053d930`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/0053d930_FUN_0053d930.c)
  selecciona la animación `0x93`, el cuadro `5.0`, el efecto `0x5c6` y el sonido
  `0x76`. La selección de estado y esa función se contrastaron con el assembly
  del mismo ejecutable. El jugador observó el efecto de teleport al conectar
  una segunda cuenta con los clientes originales.

Esto verifica la lectura estática y el síntoma previo. La comprobación visual
después de corregir el servidor requiere repetir la entrada con dos clientes.

## Verificación

La prueba de integración recibe los paquetes reales del hilo del mundo por
TCP. Comprueba que ambos personajes aparecen con clase Dark Knight `0x20` y
estado cero, conservando la marca de recién llegado sólo en el anuncio al
observador. Las pruebas existentes conservan nombre, posición y equipo.
