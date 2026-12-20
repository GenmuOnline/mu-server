# Keepalive

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/keepalive.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 0E` |
| Estado | comprobado |
| Se manda cuando | El cliente sigue conectado al mundo, haya ingresado o no. |
| Qué provoca | El servidor renueva el plazo de inactividad. Las velocidades son cero mientras no hay personaje. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `main.exe 0x4bee60`, `main.exe 0x4af4e0` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | hole |  | 1 bytes sin leer, en cero al escribir |
| 4 | u32-le | `tick` |  |
| 8 | u16-le | `attack_speed` |  |
| 10 | u16-le | `magic_speed` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/client-keepalive-0e.hex`:

```text
C1 0C 0E 00 6A CC 00 01 28 03 68 02
```

## Ejemplo 2

Bytes sin cifrar, de `tests/fixtures/gameserver/client-keepalive-0e-first.hex`:

```text
C1 0C 0E 00 3D 61 00 01 00 00 00 00
```
