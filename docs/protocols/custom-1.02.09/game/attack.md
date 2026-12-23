# Attack

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/attack.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 D7` |
| Estado | comprobado |
| Se manda cuando | El jugador da un golpe básico. El cliente arma D7 y la capa lo manda como A4. |
| Qué provoca | Con un blanco vivo los observadores ven la acción aunque después se rechace por vista, especie, zona o alcance. El atacante recibe `AttackResult` solo si el golpe se resolvió y el monstruo sigue vivo. |
| Evidencia | `docs/specs/evidencia/etapa-4.md`, `GameServer 1.02i, CGAttack (protocol.cpp)` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u16-be | `target` |  |
| 5 | u8 | `action` |  |
| 6 | u8 | `facing` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-attack-d7.hex`:

```text
C1 07 D7 02 B4 78 02
```
