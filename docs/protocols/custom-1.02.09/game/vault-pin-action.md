# VaultPinAction

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/vault-pin-action.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Código | escrito a mano; el archivo da la página y los ejemplos |
| Cabecera y código | `C1 83` |
| Estado | deducido |
| Se manda cuando | El jugador desbloquea, establece o quita el PIN del baúl. |
| Qué provoca | La acción 0 desbloquea, 1 establece y 2 quita. PIN y código personal se transportan como campos secretos; el código personal ocupa diez bytes ASCII y se ignora al desbloquear. |
| Evidencia | `GS reconstruido protocol.cpp:5756–5841`, `MuRet Client/src/game/Warehouse/WarehouseKeypad.cpp:189–272,291–316`, `MuRet Client/src/game/Npc/In/NpcReplies.cpp:340–396` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `action` |  |
| 4 | u16-le | `pin` |  |
| 6 | bytes | `personal_code` | 10 bytes sin interpretar |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo sintético de desbloqueo con relleno; credencial ficticia`:

```text
C1 10 83 00 34 12 31 32 33 34 35 36 37 00 00 00
```
