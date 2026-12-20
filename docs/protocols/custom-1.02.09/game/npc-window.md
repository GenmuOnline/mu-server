# NpcWindow

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/npc-window.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 30` |
| Estado | deducido |
| Se manda cuando | El servidor abre una ventana de NPC. |
| Qué provoca | El valor 0 abre tienda y 2 abre baúl. |
| Evidencia | `GameServer protocol.cpp:8775-8789` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `window` |  |
| 4 | hole |  | 4 bytes sin leer, en cero al escribir |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo lógico antes del cifrado.`:

```text
C1 08 30 00 00 00 00 00
```
