# Notice

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/notice.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Código | escrito a mano; el archivo da la página y los ejemplos |
| Cabecera y código | `C1 0D` |
| Estado | comprobado |
| Se manda cuando | El servidor muestra un aviso en el área de mensajes. |
| Qué provoca | El cliente muestra el texto desde el byte 13. El texto usa la codificación del servidor, tiene largo variable de hasta 241 bytes y lleva un cero final. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `tests/fixtures/gameserver/server-notice-0d.hex`, `main.exe 0x4c65b0` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | const |  | siempre 1 |
| 4 | hole |  | 9 bytes sin leer, en cero al escribir |
