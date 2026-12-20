# TalkToNpc

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/talk-to-npc.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 30` |
| Estado | deducido |
| Se manda cuando | El jugador solicita hablar con un NPC. |
| Qué provoca | El servidor comprueba índice, mapa, distancia y ventana activa. |
| Evidencia | `GameServer protocol.cpp:2914-3017` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u16-be | `index` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo lógico antes del cifrado.`:

```text
C1 05 30 00 01
```
