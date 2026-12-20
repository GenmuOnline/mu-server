# MoveItem

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/move-item.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 24` |
| Estado | comprobado |
| Se manda cuando | El jugador coloca un ítem que tiene en el cursor. |
| Qué provoca | El servidor comprueba el ejemplar del origen y responde con `MoveItemResult`. El contenedor 0 abarca equipo y mochila. |
| Evidencia | `docs/specs/evidencia/movimiento-de-items.md`, `main.exe 0x449d80` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `source_container` |  |
| 4 | u8 | `source_slot` |  |
| 5 | bytes | `item` | 7 bytes sin interpretar |
| 12 | u8 | `target_container` |  |
| 13 | u8 | `target_slot` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ítem de ejemplo de la prueba de MuRet, antes de XOR32 y del cifrado`:

```text
C1 0E 24 00 15 21 0B 2C 00 00 70 00 00 03
```
