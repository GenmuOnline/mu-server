# VaultZenRequest

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/vault-zen-request.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 81` |
| Estado | deducido |
| Se manda cuando | El jugador deposita o retira Zen en el baúl abierto. |
| Qué provoca | El modo 0 deposita y el modo 1 retira; el monto es un entero de 32 bits con byte menor primero. |
| Evidencia | `GS reconstruido protocol.cpp:5639–5738`, `MuRet Client/src/game/Protocol/Npc/NpcWindowSteps.cpp:619–662` |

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
