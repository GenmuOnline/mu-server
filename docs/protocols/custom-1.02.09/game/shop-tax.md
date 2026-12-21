# ShopTax

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/shop-tax.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 B2 1A` |
| Estado | comprobado |
| Se manda cuando | Antes de abrir una tienda, MyDLL anuncia la tasa. |
| Qué provoca | El identificador 02 indica la tasa de tienda. La configuración observada tiene tasa cero. |
| Evidencia | `MyDLL game/npc/windows.cpp:32-60` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 4 | const |  | siempre 2 |
| 5 | u8 | `rate` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido con tasa cero observada en MyDLL.`:

```text
C1 06 B2 1A 02 00
```
