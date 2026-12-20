# CloseRequest

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/close-request.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 F1 02` |
| Estado | deducido |
| Se manda cuando | El jugador elige salir del mundo. |
| Qué provoca | El modo 0 cierra el juego, el 1 vuelve a la selección de personajes y el 2 vuelve a la lista de mundos. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x647f60`, `ealujan/modern-mu-client-season-1@c77d676 Client/src/game/Protocol/Session/Logout.h:32-34`, `Logout.cpp:35-38`, `tests/protocol/test_logout.cpp:80-85` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | u8 | `mode` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-exit-f102.hex`:

```text
C1 05 F1 02 00
```
