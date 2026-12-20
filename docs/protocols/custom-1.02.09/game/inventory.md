# Inventory

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/inventory.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C2 F3 10` |
| Estado | comprobado |
| Se manda cuando | El personaje entra al mundo. |
| Qué provoca | El cliente muestra los objetos del inventario y el equipo. Hasta un inventario vacío viaja cifrado como C4. |
| Evidencia | `docs/specs/evidencia/gameserver.md`, `tests/fixtures/gameserver/server-inventory-f310.hex`, `main.exe 0x4c55a0` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 5 | u8 | `count` |  |
| 6 | list | `items` | cuenta en `count`, 8 bytes por entrada |
| cada entrada, 0 | u8 | `slot` |  |
| cada entrada, 1 | bytes | `item` | 7 bytes sin interpretar |

## Ejemplo 1

Bytes sin cifrar, de `Inventario vacío al entrar al mundo en esta etapa`:

```text
C2 00 06 F3 10 00
```

## Ejemplo 2

Bytes sin cifrar, de `Ejemplo armado con el primer objeto de la captura`:

```text
C2 00 0E F3 10 01 00 10 EF 73 40 00 00 00
```
