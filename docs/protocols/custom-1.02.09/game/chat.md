# Chat

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/chat.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Código | escrito a mano; el archivo da la página y los ejemplos |
| Cabecera y código | `C1 00` |
| Estado | comprobado |
| Se manda cuando | El cliente envía texto del chat público o un comando que empieza con `/`. |
| Qué provoca | El servidor toma la identidad de la sesión e ignora los 10 bytes del nombre declarado. El campo `text` tiene largo variable y admite hasta 60 bytes. Se lee hasta el primer cero y se ignora el relleno posterior. Si ocupa los 60 bytes puede llegar sin terminador. Durante el juego se descarta el chat mal formado o que no se puede decodificar. El cliente aplica XOR32. El ejemplo reconstruido se guarda en `tests/fixtures/gameserver/client-chat-00.hex`. |
| Evidencia | `main.exe 0x4b5b0d y 0x4b7aaf`, `MuRet Client/src/game/Protocol/Chat/ChatSend.h:10-25 y ChatSend.cpp:19-35`, `GameServer 1.02i protocol.cpp:828-842,876-883` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | hole |  | 10 bytes sin leer, en cero al escribir |
| 13 | text | `text` | 60 bytes, con un cero al final, codificación del servidor |
