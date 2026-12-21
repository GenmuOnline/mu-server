# VaultZenResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/vault-zen-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 81` |
| Estado | deducido |
| Se manda cuando | El servidor responde a un depósito o retiro de Zen del baúl, manda los saldos al abrirlo y avisa los saldos nuevos tras cobrar la comisión por retirar un ítem. |
| Qué provoca | El resultado 1 confirma la operación y el 0 la rechaza. Los saldos de baúl y personaje son enteros LE32 y ambos son cero en un rechazo económico. El servidor envía el paquete en claro. |
| Evidencia | `GameServer descompilado FUN_004231e0 y FUN_0044d820 (cabecera C1), FUN_00422cd0 (rechazo con ceros), FUN_0041bd00 (saldos al abrir) y FUN_0041a6f0 (aviso tras la comisión de un ítem)`, `MuRet Client/src/game/Protocol/Npc/NpcWindows.cpp:133–147` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `result` |  |
| 4 | u32-le | `vault_zen` |  |
| 8 | u32-le | `character_zen` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo sintético de éxito; montos 0x12345678 y 0x01020304`:

```text
C1 0C 81 01 78 56 34 12 04 03 02 01
```
