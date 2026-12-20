# Giro en reposo con el cliente original

**Estado: WIP.** El operador confirmó que el giro corporal se ve desde la
otra cuenta y observó que la cabeza remota no sigue el cursor. Queda la
verificación del recorrido completo con ambos clientes originales.

Completa la sincronización de movimiento de la etapa 2. Cuando el cliente
original cambia de orientación estando quieto por la mirada del mouse, los
otros jugadores que lo ven reciben ese giro sin desplazamiento ni teleport.

## Contrato

- El cliente envía `C1 05 18 <dirección> 7A`. La dirección es de 0 a 7.
- Sólo puede pedirlo una conexión con personaje seleccionado. Una dirección
  inválida o un mensaje mal formado cierra esa conexión.
- El giro se procesa con el mismo presupuesto de cola y de mensajes por turno
  que las caminatas. Conserva su orden relativo y la identidad de la conexión.
  Un pedido de una conexión reemplazada no modifica al personaje retenido.
- Sólo se aplica cuando el personaje está quieto después de avanzar los pasos
  vencidos. No cancela una caminata todavía activa ni cambia la celda.
- Conserva la orientación en la simulación, las apariciones posteriores y el
  guardado ya existente de posición. No requiere una migración.
- Cada observador conectado que está en la vista recibe
  `C1 07 18 <índice alto> <índice bajo> <dirección> 7A`. El índice es el visible
  del personaje, incluso después de reconectarse. No se envía eco al autor ni
  se avisa a jugadores fuera de vista o de otro mapa.
- Las demás acciones de `18` siguen sin efecto hasta que se implementen sus
  reglas. Esta tarea no habilita habilidades, gestos ni poses.

## Evidencia y límites

Build original de VMXP: SHA-256
`c32bbd5f16ca400c7cfc71fa5f4cd573c57f146dd19a6da52fdd1007abaca26a`.
Exports del repack en revisión `7253ea15389320b68883d2711b1ee4d78a7ef161`:

- [Emisor `0x0059adf0`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/0059adf0_FUN_0059adf0.asm):
  calcula la mirada desde el mouse, compara ocho orientaciones y envía `18/7A`
  desde la rama quieta. Acción en `0x59b628`, envío en `0x59b783`.
- [Receptor `0x004cb750`](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/004cb750_FUN_004cb750.asm):
  lee índice en 3–4, dirección en 5 y acción en 6. Actualiza el ángulo corporal
  en `0x4cb7c5` y procesa `7A` como la postura de pie.
- [Retransmisión del GameServer](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/protocol.cpp#L6805-L6846):
  agrega la identidad y avisa a los observadores, sin eco al autor.

En el mismo emisor, el cursor fija los dos ángulos de destino de la cabeza
del personaje propio (`0x59b1c2–0x59b287`). El envío de `18/7A` ocurre al
cambiar de sector corporal (`0x59b4a0`) y lleva la dirección y la acción.
El receptor aplica esa dirección al cuerpo. En el [paso de animación de
la cabeza](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/00505de0_FUN_00505de0.asm#L863-L942),
el observador genera localmente destinos ocasionales para la cabeza remota.
El personaje propio interpola hacia los ángulos que fija su cursor. Eso
explica que ambas vistas muestren el mismo giro del cuerpo y miradas
distintas. Los ejemplos del protocolo se dedujeron del ensamblado.

El GameServer no valida aquí la dirección ni la caminata activa. La nueva
implementación aplica las condiciones de la rama emisora del cliente original
y mantiene la autoridad de movimiento del servidor.

## Verificación y cierre

- [x] Prueba TCP del mensaje original y de los observadores, con y sin capa.
- [x] Dirección inválida, acción pendiente y estado de selección.
- [x] Actualización de orientación sin cambiar celda ni interrumpir caminos.
- [x] Presupuesto compartido, desconexión y conexión reemplazada.
- [x] Orientación conservada al volver a seleccionar y al guardar.
- [ ] Controles del proyecto y revisión del cambio.
- [x] Observación del operador: el giro corporal se ve desde la otra cuenta.
- [ ] Completar el recorrido con dos clientes originales: girar quietos en
  ambas direcciones, caminar después, salir y volver a la vista, y volver a
  seleccionar personaje. Para comparar la mirada, mover el cursor dentro
  del mismo sector corporal con el otro cliente quieto.

Esta corrección no acredita por sí sola el cierre completo de la etapa 2.
Los casos restantes de la [prueba manual](evidencia/etapa-2-windows.md) se
registran por separado y sólo se marcan al observar su resultado.

La suite completa posterior a la revisión pasó: 1233 pruebas, con siete
ignoradas existentes. Pasaron formato, Clippy estricto y generación de
protocolo. La revisión independiente encontró dos problemas: longitud
sobrante aceptada y admisión del giro sin esperar el bloqueo de presencia.
Ambos se reprodujeron con pruebas antes de corregirlos; la revisión de
seguimiento no encontró bloqueos de código. El primer intento de la suite
dio un timeout esperando el listado al arrancar un caso de reconexión;
ese caso pasó aislado y en la repetición completa posterior.
