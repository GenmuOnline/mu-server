# TradeCancel

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/trade-cancel.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 3D` |
| Estado | deducido |
| Se manda cuando | Durante una interacción de comercio entre jugadores. |
| Qué provoca | El jugador cancela el comercio. |
| Evidencia | `https://github.com/ealujan/modern-mu-client-season-1/blob/c77d67685a08d25aa81f528038be4cc948518fd8/Client/src/game/Protocol/Social/Trade.cpp` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a partir de https://github.com/ealujan/modern-mu-client-season-1/blob/c77d67685a08d25aa81f528038be4cc948518fd8/Client/src/game/Protocol/Social/Trade.cpp; no es una captura.`:

```text
C1 03 3D
```
