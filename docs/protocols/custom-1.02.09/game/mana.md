# Mana

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/mana.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 27` |
| Estado | comprobado |
| Se manda cuando | Cambian el maná o el AG del personaje, o sus máximos. |
| Qué provoca | Con `kind` FF son los valores actuales y con FE los máximos. |
| Evidencia | `docs/specs/evidencia/etapa-4.md P10`, `GameServer protocol.cpp GCManaSend` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `kind` |  |
| 4 | u16-be | `mana` |  |
| 6 | u16-be | `ag` |  |

## Ejemplo 1

Bytes sin cifrar, de `tests/fixtures/gameserver/server-mana-27.hex`:

```text
C1 08 27 FF 11 64 26 22
```

## Ejemplo 2

Bytes sin cifrar, de `tests/fixtures/gameserver/server-mana-maximum-27.hex`:

```text
C1 08 27 FE 29 75 45 52
```
