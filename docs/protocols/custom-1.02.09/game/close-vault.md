# CloseVault

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/close-vault.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 82` |
| Estado | deducido |
| Se manda cuando | El jugador cierra la ventana. |
| Qué provoca | El servidor termina la interacción correspondiente. |
| Evidencia | `GameServer protocol.cpp:8775-8789`, `MuRet Protocol/Npc/NpcWindows.cpp:153-172,206-228` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo lógico.`:

```text
C1 03 82
```
