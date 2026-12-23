# Life

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/life.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 26` |
| Estado | comprobado |
| Se manda cuando | El servidor informa la vida del personaje: la actual al cambiar (`FF`) o la máxima (`FE`). |
| Qué provoca | Con `slot` `FF` el cliente reemplaza su vida actual; con `FE`, su vida máxima. El resto de los valores de `slot` pertenece al consumo de ítems. |
| Evidencia | `GameServer protocol.cpp:8044-8053`, `docs/specs/evidencia/etapa-4.md P09 y F33`, `tests/fixtures/gameserver/server-life-26.hex`, `tests/fixtures/gameserver/server-life-maximum-26.hex` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `slot` |  |
| 4 | u16-be | `amount` |  |
| 6 | const |  | siempre 0 |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-life-26.hex`:

```text
C1 07 26 FF 12 5A 00
```

## Ejemplo 2

Bytes sin cifrar, de `tests/fixtures/gameserver/server-life-maximum-26.hex`:

```text
C1 07 26 FE 79 9B 00
```
