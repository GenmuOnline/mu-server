# VaultClosed

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/vault-closed.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 82` |
| Estado | deducido |
| Se manda cuando | El jugador cierra un baúl activo. |
| Qué provoca | El cliente recibe el eco de cierre. |
| Evidencia | `GameServer protocol.cpp:8775-8789` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo lógico.`:

```text
C1 03 82
```
