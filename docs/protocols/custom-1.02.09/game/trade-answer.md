# TradeAnswer

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/trade-answer.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 37` |
| Estado | deducido |
| Se manda cuando | Durante una interacción de comercio entre jugadores. |
| Qué provoca | El valor 0 rechaza y 1 acepta la invitación. |
| Evidencia | `https://github.com/ealujan/modern-mu-client-season-1/blob/c77d67685a08d25aa81f528038be4cc948518fd8/Client/src/game/Protocol/Social/Trade.cpp` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `answer` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a partir de https://github.com/ealujan/modern-mu-client-season-1/blob/c77d67685a08d25aa81f528038be4cc948518fd8/Client/src/game/Protocol/Social/Trade.cpp; no es una captura.`:

```text
C1 04 37 01
```
