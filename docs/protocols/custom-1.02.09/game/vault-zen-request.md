# VaultZenRequest

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/vault-zen-request.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 81` |
| Estado | deducido |
| Se manda cuando | El jugador deposita o retira Zen en el baúl abierto. |
| Qué provoca | El modo 0 deposita y el modo 1 retira. El monto es un entero de 32 bits con byte menor primero. El paquete llega en claro y solo lleva XOR32. |
| Evidencia | `main.exe 0x627316–0x6276b3 y 0x627c46–0x627fc5 (diálogo) y 0x4e6f80 (retiro diferido hasta desbloquear el PIN), C descompilado y ensamblador`, `MuRet Client/src/game/Protocol/Npc/NpcWindows.cpp:197–200 y NpcWindowSteps.cpp:630–672`, `GameServer descompilado FUN_00414170 (el caso 0x81 se despacha sin FUN_00414110) y FUN_00422cd0 (modo 0 deposita y modo 1 retira)` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `mode` |  |
| 4 | u32-le | `amount` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo sintético; monto 0x12345678`:

```text
C1 08 81 00 78 56 34 12
```
