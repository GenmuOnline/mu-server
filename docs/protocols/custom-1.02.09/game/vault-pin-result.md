# VaultPinResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/vault-pin-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 83` |
| Estado | deducido |
| Se manda cuando | El servidor informa el resultado de una acción PIN del baúl. |
| Qué provoca | Los códigos son 00 sin PIN o quitado, 01 bloqueado, 0A PIN incorrecto, 0B cambio bloqueado, 0C autorizado o establecido y 0D código personal incorrecto. |
| Evidencia | `GS reconstruido protocol.cpp:5756–5841`, `MuRet Client/src/game/Warehouse/WarehouseKeypad.cpp:189–272,291–316`, `MuRet Client/src/game/Npc/In/NpcReplies.cpp:340–396` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `result` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo sintético de resultado autorizado`:

```text
C1 04 83 0C
```
