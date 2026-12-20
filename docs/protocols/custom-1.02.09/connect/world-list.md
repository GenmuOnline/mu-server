# WorldList

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/connect/world-list.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C2 F4 06` |
| Estado | comprobado |
| Se manda cuando | El cliente pidió la lista con `WorldListRequest`. |
| Qué provoca | El cliente muestra los mundos, agrupados por código dividido 20. |
| Evidencia | `main.exe 0x4c1860`, `docs/specs/evidencia/connectserver.md` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 5 | u16-be | `count` |  |
| 7 | list | `worlds` | cuenta en `count`, 4 bytes por entrada |
| cada entrada, 0 | world-code | `code` |  |
| cada entrada, 2 | u8 | `load` |  |
| cada entrada, 3 | hole |  | 1 bytes sin leer, en cero al escribir |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/connectserver/server-world-list-client.hex`:

```text
C2 00 0B F4 06 00 01 00 00 00 00
```
