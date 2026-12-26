# Orientación del monstruo al atacar

Con `mu-server` en `dd523743`, un Bull Fighter y un dragón a veces golpeaban mirando hacia otro lado. La partida no dejó una traza de las posiciones y los paquetes de esos golpes. La secuencia que sigue explica una forma de reproducir el problema.

## Cómo se pierde la dirección

En MuRet `e4b5ed16`, al recibir [el movimiento `D3`](https://github.com/ema-ljn/MuRet/blob/e4b5ed16e8244ceac989f178990c4ee97d9368ec/Client/src/game/Actors/In/MovementReplies.cpp#L237-L251) el cliente guarda la dirección y el destino. La [acción `18`](https://github.com/ema-ljn/MuRet/blob/e4b5ed16e8244ceac989f178990c4ee97d9368ec/Client/src/game/Actors/In/ActionReply.cpp#L131-L141) fija el ángulo visible y centra al atacante en ese destino. Si el cliente [retoma un camino pendiente](https://github.com/ema-ljn/MuRet/blob/e4b5ed16e8244ceac989f178990c4ee97d9368ec/Client/src/game/Actors/ActorMotion.cpp#L41-L61), al llegar [restaura la dirección del movimiento](https://github.com/ema-ljn/MuRet/blob/e4b5ed16e8244ceac989f178990c4ee97d9368ec/Client/src/game/Actors/ActorMotion.cpp#L152-L177). Un monstruo que llegó desde el oeste y giró para atacar hacia el norte puede quedar mirando al este.

Quien entra a mitad del recorrido tampoco recibió el movimiento inicial. El [alta del monstruo](https://github.com/ema-ljn/MuRet/blob/e4b5ed16e8244ceac989f178990c4ee97d9368ec/Client/src/game/Monsters/In/MonsterViewport.cpp#L118-L132) fija el ángulo y [arma el camino](https://github.com/ema-ljn/MuRet/blob/e4b5ed16e8244ceac989f178990c4ee97d9368ec/Client/src/game/Actors/ViewportRecord.cpp#L90-L106) sin guardar la dirección ni el destino como lo haría `D3`.

## Decisión para la tarea 10

El [GameServer reconstruido](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/user.cpp#L3043-L3066) usa el signo de cada eje. OpenMU `45f0e430` [orienta el golpe al blanco](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/NPC/Monster.cs#L119-L124) por [sectores angulares](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/DirectionExtensions.cs#L44-L68). Coinciden en las ocho celdas vecinas y envían dirección cero al compartir celda. A distancia conservamos la regla del GameServer.

OpenMU [incluye el objetivo en la animación](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameServer/RemoteView/World/ShowAnimationPlugIn.cs#L36-L53). Nuestra [acción de siete bytes](../../../protocols/custom-1.02.09/game/action-shown.toml) solo lleva clave, dirección y acción. En el primer golpe tras iniciar un recorrido y en cada giro, enviamos a cada observador `D3` con la casilla actual del atacante y la dirección del golpe, seguido de `18` con acción `78`. El resto de los golpes mantienen solo `18`. El servidor conserva la posición, el daño y el ritmo.

Las [clases 71, 74 y 301](https://github.com/ema-ljn/MuRet/blob/e4b5ed16e8244ceac989f178990c4ee97d9368ec/Client/src/game/Monsters/MonsterKindTable.cpp#L709-L747) usan el modelo `0x186`. Un `D3` [las hace saltar](https://github.com/ema-ljn/MuRet/blob/e4b5ed16e8244ceac989f178990c4ee97d9368ec/Client/src/game/Actors/In/MovementReplies.cpp#L119-L140) incluso hacia su propia casilla. Para ellas el perfil envía solo la acción de ataque.

**Prueba en el cliente.** Falta comprobar el resultado en pantalla. Conviene atraer a un Bull Fighter, cambiar de lado justo antes del primer golpe y repetir sin moverse. Un segundo jugador puede entrar durante la persecución y comparar desde dónde ve pegar al monstruo.
