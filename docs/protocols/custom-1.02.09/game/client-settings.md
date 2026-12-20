# ClientSettings

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/client-settings.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 F3 30` |
| Estado | comprobado |
| Se manda cuando | El personaje entra al mundo. |
| Qué provoca | El cliente aplica sus diez teclas rápidas, las opciones, las ranuras Q, W y E y el ajuste del chat. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x4dd570` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | bytes | `settings` | 15 bytes sin interpretar |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-options-f330.hex`:

```text
C1 13 F3 30 00 29 30 16 00 00 00 00 00 2F 09 00 04 08 04
```
