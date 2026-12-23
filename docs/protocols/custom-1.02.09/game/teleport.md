# Teleport

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/teleport.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 1C` |
| Estado | deducido |
| Se manda cuando | El jugador usa la habilidad de teletransporte o pisa una puerta. |
| Qué provoca | Con `gate` en `0` es la habilidad y `x`, `y` son el destino. Con otro valor es una puerta. El cliente no pide otro teletransporte hasta recibir `MapChange`, así que para la habilidad este servidor debe contestar también un rechazo, con `gate` en `0` y la celda actual. |
| Evidencia | `docs/specs/evidencia/etapa-4.md (P24 y F97)`, `GameServer 1.02i protocol.cpp:6963-6985, CGTeleportMagicRecv`, `MuRet Client/src/game/Protocol/Movement/World.h:41-42, Client/src/game/Protocol/Skills/Skill.cpp:239-242 y Client/src/game/Skills/HeroSkillsWizard.cpp:715-746` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `gate` |  |
| 4 | u8 | `x` |  |
| 5 | u8 | `y` |  |

## Ejemplo 1

Bytes sin cifrar, de `ejemplo construido a partir de GameServer 1.02i protocol.cpp:6963-6985`:

```text
C3 06 1C 00 78 82
```
