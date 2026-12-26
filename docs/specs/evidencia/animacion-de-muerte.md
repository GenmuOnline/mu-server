# Muerte de monstruos e invocaciones

En una partida con `mu-server` en `dd523743`, los monstruos desaparecieron al recibir el golpe final. El servidor generaba la muerte y el retiro de la misma criatura en la misma vuelta. La [prueba de la tarea 9](https://github.com/GenmuOnline/mu-server/blob/dd523743713570c938e17e0baadc5617117d90af/crates/game/tests/monster_kills.rs#L336-L362) exigía ambos avisos.

## Qué hace cada implementación

- En `ealujan/modern-mu-client-season-1` (`e6234955`), el [lector de muerte](https://github.com/ealujan/modern-mu-client-season-1/blob/e6234955a0b6f733e3f3c2cd05d77e912d482e64/Client/src/game/Protocol/Combat/Combat.cpp#L91-L96) admite el [mensaje de cinco bytes](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/ghidra/out/all/00425bb0.c#L9-L14) del GameServer. El [aviso de muerte](https://github.com/ealujan/modern-mu-client-season-1/blob/e6234955a0b6f733e3f3c2cd05d77e912d482e64/Client/src/game/Combat/In/CombatReplies.cpp#L209-L222) marca al actor como moribundo. El cliente lo [desvanece y desactiva](https://github.com/ealujan/modern-mu-client-season-1/blob/e6234955a0b6f733e3f3c2cd05d77e912d482e64/Client/src/game/Actors/ActorDying.cpp#L203-L221). En cambio, el [retiro de la vista](https://github.com/ealujan/modern-mu-client-season-1/blob/e6234955a0b6f733e3f3c2cd05d77e912d482e64/Client/src/game/Actors/ActorCreation.cpp#L78-L93) lo desactiva al llegar el mensaje.
- El [GameServer reconstruido](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/gameserver/src/reconstructed/win32-vc6/user.cpp#L9208-L9260) conserva al muerto durante la espera. [OpenMU](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/NPC/AttackableNpcBase.cs#L336-L355) avisa de la muerte por separado y programa la reaparición de las criaturas que vuelven a nacer. También [omite el retiro](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/ObserverToWorldViewAdapter.cs#L127-L129) si la criatura [ya está muerta](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/LocateableExtensions.cs#L50-L52).

## Regla para la tarea 9

La muerte corta el combate y libera el lugar en la vista en esa vuelta. Cada observador recibe `17` una vez. El servidor omite el `14` de ese muerto y admite al siguiente actor si había uno en espera. Tampoco programa un retiro tardío que pueda afectar a una [nueva aparición con la misma clave](https://github.com/ealujan/modern-mu-client-season-1/blob/e6234955a0b6f733e3f3c2cd05d77e912d482e64/Client/src/game/Actors/ActorCreation.cpp#L40-L56). Se conservan las recompensas y el plazo de reaparición.

La misma regla vale para la muerte de una invocación. Una criatura viva que sale de alcance o una invocación que se despide siguen necesitando el retiro.

**Prueba en el cliente.** Falta verificar con dos jugadores que ambos ven caer al monstruo, que el cuerpo desaparece solo y que la criatura reaparece con vida. Conviene repetir con un ataque básico y con una habilidad.
