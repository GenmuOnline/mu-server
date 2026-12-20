# ContainerItems

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/container-items.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C2 31` |
| Estado | comprobado |
| Se manda cuando | El servidor muestra el contenido de la tienda o del baúl. |
| Qué provoca | La grilla 0 contiene entradas de posición superior izquierda y siete bytes de ítem; el contexto de la ventana distingue tienda y baúl. |
| Evidencia | `GameServer protocol.cpp:3007-3048`, `MuRet Client/src/game/Protocol/Npc/NpcWindows.cpp:61-95` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `grid` |  |
| 5 | u8 | `count` |  |
| 6 | list | `items` | cuenta en `count`, 8 bytes por entrada |
| cada entrada, 0 | u8 | `slot` |  |
| cada entrada, 1 | bytes | `item` | 7 bytes sin interpretar |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido de tienda vacía desde los campos observados.`:

```text
C2 00 06 31 00 00
```

## Ejemplo 2

Bytes sin cifrar, de `Ejemplo construido de grilla compartida desde los campos observados.`:

```text
C2 00 0E 31 00 01 08 21 0B 2C 00 00 70 00
```
