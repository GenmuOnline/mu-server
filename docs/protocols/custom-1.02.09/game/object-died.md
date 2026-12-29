# ObjectDied

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/object-died.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 17` |
| Estado | deducido |
| Se manda cuando | Muere un monstruo o una invocación que el jugador tiene en su vista. Para una invocación, el dueño recibe antes su porcentaje de vida en cero, según el intercambio inferido P48. La forma del paquete está verificada. El uso del mismo paquete para informar la muerte en PvP al jugador y sus observadores queda inferido. |
| Qué provoca | El cliente muestra la muerte del objeto de esa clave. |
| Evidencia | `GameServer GCDiePlayerSend 0x425bb0, protocol.cpp:6695-6704`, `main.exe 0x4d0a30, L04:714-717`, `docs/specs/evidencia/etapa-4.md P06-P07` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u16-be | `key` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-object-died-17.hex`:

```text
C1 05 17 02 B4
```

## Ejemplo 2

Bytes sin cifrar, de `tests/fixtures/gameserver/server-object-died-repeat-17.hex`:

```text
C1 05 17 02 C3
```

## Ejemplo 3

Bytes sin cifrar, de `tests/fixtures/gameserver/server-object-died-last-17.hex`:

```text
C1 05 17 03 2B
```

## Ejemplo 4

Bytes sin cifrar, de `tests/fixtures/gameserver/server-object-died-area-first-17.hex`:

```text
C1 05 17 09 A4
```

## Ejemplo 5

Bytes sin cifrar, de `tests/fixtures/gameserver/server-object-died-area-second-17.hex`:

```text
C1 05 17 09 A9
```

## Ejemplo 6

Bytes sin cifrar, de `tests/fixtures/gameserver/server-object-died-area-third-17.hex`:

```text
C1 05 17 09 C7
```
