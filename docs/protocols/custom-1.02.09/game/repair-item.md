# RepairItem

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/repair-item.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 34` |
| Estado | deducido |
| Se manda cuando | El jugador pide reparar una pieza o todo lo que lleva. |
| Qué provoca | El lugar es absoluto, de 0 a 75, o 255 para reparar todo; de 76 a 254 no hay respuesta. El segundo byte vale 1 cuando repara sin un NPC. |
| Evidencia | `GameServer integrado 7253ea15 protocol.cpp CGModifyRequestItem`, `docs/specs/evidencia/etapa-4.md P27 y F42` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `slot` |  |
| 4 | u8 | `from_inventory` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde los campos leídos, antes del cifrado; no es una captura.`:

```text
C1 05 34 0C 01
```
