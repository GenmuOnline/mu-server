# SummonLife

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/summon-life.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 F3 20` |
| Estado | deducido |
| Se manda cuando | Cambia la vida de la invocación del jugador, incluida su llegada y su baja. |
| Qué provoca | El cliente dibuja la barra de la invocación con un porcentaje entero. Con 0 la oculta. |
| Evidencia | `docs/specs/evidencia/etapa-4.md P42`, `GameServer GCSend_F3_20 (protocol.cpp:1785-1795)`, `main.exe 0x4e31e1` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `percent` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo lógico armado a mano. Sin captura.`:

```text
C1 05 F3 20 64
```
