# Perfil `webzen-1.02i`

El cliente 1.02i de Webzen, sin FoxAnti: los dos `main.exe` 1.02 del laboratorio, `c32bbd5f` y `2f16a9c6`.

> Generado por `protocol-gen` desde `protocols/webzen-1.02i/`. No se edita a mano.

El código de mundo más alto que el cliente sabe mostrar: **499** (comprobado).

**7 mensajes descritos · 7 comprobados.**

## connect

| Código | Mensaje | Sentido | Estado |
|---|---|---|---|
| `C1 00` | [Hello](connect/hello.md) | servidor a cliente | comprobado |
| `C1 02` | [LauncherAccepted](connect/launcher-accepted.md) | servidor a cliente | comprobado |
| `C1 05` | [LauncherVersion](connect/launcher-version.md) | cliente a servidor | comprobado |
| `C1 F4 03` | [SelectWorld](connect/select-world.md) | cliente a servidor | comprobado |
| `C1 F4 03` | [WorldAddress](connect/world-address.md) | servidor a cliente | comprobado |
| `C1 F4 02` | [WorldListRequest](connect/world-list-request.md) | cliente a servidor | comprobado |
| `C2 F4 06` | [WorldList](connect/world-list.md) | servidor a cliente | comprobado |

