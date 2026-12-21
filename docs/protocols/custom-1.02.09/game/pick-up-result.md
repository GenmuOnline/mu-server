# PickUpResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/pick-up-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Código | escrito a mano; el archivo da la página y los ejemplos |
| Cabecera y código | `C1 22` |
| Estado | comprobado |
| Se manda cuando | El servidor resuelve un pedido de recoger un ítem. |
| Qué provoca | El resultado es la posición de inventario, o FF si se rechazó; siguen siete bytes del ítem, o ceros al rechazar. FE identifica ZenBalance y no es una respuesta de recogida. |
| Evidencia | `MyDLL clean-mydll/src/game/items/ground_items.cpp:108-167`, `MuRet Client/src/game/Protocol/Items/FloorItems.cpp` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `result` |  |
| 4 | bytes | `item` | 7 bytes sin interpretar |
