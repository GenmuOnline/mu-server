# SaveClientSettings

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/save-client-settings.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 F3 30` |
| Estado | deducido |
| Se manda cuando | El jugador guarda las opciones del cliente. |
| Qué provoca | El servidor conserva los 15 bytes de opciones del personaje. El cliente envía 9 bytes de relleno al final. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x61c210`, `ealujan/modern-mu-client-season-1@c77d676 Client/src/game/Protocol/Player/OptionData.h:12-13,33-40`, `Client/src/game/Protocol/Player/OptionData.cpp:49-53`, `EmaNLJN/mu-server-repack-research-102i@7253ea15 gameserver/src/reconstructed/win32-vc6/gs_protocol.h:582-592,796`, `protocol.cpp:330-332,1821-1844` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | bytes | `settings` | 15 bytes sin interpretar |
| 19 | hole |  | 9 bytes sin leer, en cero al escribir |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo armado con el envío leído del cliente`:

```text
C1 1C F3 30 00 29 30 16 00 00 00 00 00 2F 09 00 04 08 04 00 00 00 00 00 00 00 00 00
```
