# ZenBalance

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/zen-balance.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Código | escrito a mano; el archivo da la página y los ejemplos |
| Cabecera y código | `C1 22 FE` |
| Estado | comprobado |
| Se manda cuando | El servidor actualiza el saldo de Zen del personaje. |
| Qué provoca | El cliente reemplaza su saldo con el entero de 32 bits con el byte mayor primero. El resultado `FE` identifica el saldo. La forma enviada al cliente añade un cero final. El ejemplo reconstruido se guarda en `tests/fixtures/gameserver/server-zen-balance-22-fe.hex`. |
| Evidencia | `main.exe 0x4d0d9b..0x4d0dc7`, `MuRet Client/src/game/Protocol/Items/FloorItems.cpp:35-40,125-137 y Client/src/game/Items/In/FloorItemPackets.cpp:483-490`, `GameServer protocol.cpp:1846-1863`, `MyDll game/items/ground_items.cpp:94-105,159-166, wire/packet_layout.h:144-146 y net/protocol_send.cpp:46-53,139-150` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | bytes | `zen` | 4 bytes sin interpretar |
| 8 | const |  | siempre 0 |
