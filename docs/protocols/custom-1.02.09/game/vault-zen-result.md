# VaultZenResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/vault-zen-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 81` |
| Estado | deducido |
| Se manda cuando | El servidor responde a un depósito o retiro de Zen del baúl. |
| Qué provoca | El resultado 1 confirma la operación; 0 la rechaza. Los saldos de baúl y personaje son enteros LE32 y ambos son cero en un rechazo económico. |
| Evidencia | `GS reconstruido protocol.cpp:5694–5738`, `MuRet Client/src/game/Protocol/Npc/NpcWindowSteps.cpp:619–662` |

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
