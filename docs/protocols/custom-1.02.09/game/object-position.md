# ObjectPosition

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/object-position.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 DF` |
| Estado | deducido |
| Se manda cuando | Antes del primer golpe de un monstruo tras caminar, salvo en Chaos Castle y para los modelos con efectos especiales de posición. |
| Qué provoca | El cliente iguala la casilla lógica y el destino. La acción de ataque que sigue lo centra en esa casilla y detiene la marcha. |
| Evidencia | `docs/specs/evidencia/giro-al-atacar.md`, `ealujan/modern-mu-client-season-1@e6234955a0b6f733e3f3c2cd05d77e912d482e64 Client/src/game/Protocol/Opcodes.h:229`, `Client/src/game/Protocol/Actors/Viewport.cpp:58-62`, `Client/src/game/Session/GameServerOpcodes.cpp:526`, `Client/src/game/Actors/In/ViewportPosition.cpp:19-48`, `Client/src/game/Actors/ViewportRecord.cpp:58` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u16-be | `key` |  |
| 5 | u8 | `x` |  |
| 6 | u8 | `y` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo deducido del receptor del cliente para la clave 7 en la casilla (104, 100).`:

```text
C1 07 DF 00 07 68 64
```
