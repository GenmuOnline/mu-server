# ExperienceGained

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/experience-gained.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 16` |
| Estado | comprobado |
| Se manda cuando | La muerte de un monstruo entrega experiencia. En reparto individual solo con experiencia positiva. |
| Qué provoca | El cliente suma la experiencia a su contador y la muestra en el chat si es distinta de cero. Los tres valores viajan con sus 16 bits bajos. |
| Evidencia | `docs/specs/evidencia/etapa-4.md (P07, F56)`, `GameServer 1.02i protocol.cpp, GCKillPlayerExpSend` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u16-be | `key` |  |
| 5 | u16-be | `experience` |  |
| 7 | u16-be | `damage` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-experience-first-16.hex`:

```text
C1 09 16 09 A4 6C 40 9F 30
```

## Ejemplo 2

Bytes sin cifrar, de `tests/fixtures/gameserver/server-experience-second-16.hex`:

```text
C1 09 16 09 A9 62 C4 9C E4
```

## Ejemplo 3

Bytes sin cifrar, de `tests/fixtures/gameserver/server-experience-third-16.hex`:

```text
C1 09 16 09 C7 EF 64 F6 D8
```
