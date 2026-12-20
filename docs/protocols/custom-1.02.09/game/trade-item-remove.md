# TradeItemRemove

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/trade-item-remove.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 38` |
| Estado | deducido |
| Se manda cuando | Durante una interacción de comercio entre jugadores. |
| Qué provoca | Retira el lugar indicado de la oferta del otro jugador. |
| Evidencia | `https://github.com/ealujan/modern-mu-client-season-1/blob/c77d67685a08d25aa81f528038be4cc948518fd8/Client/src/game/Social/In/SocialReplies.cpp` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `slot` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a partir de https://github.com/ealujan/modern-mu-client-season-1/blob/c77d67685a08d25aa81f528038be4cc948518fd8/Client/src/game/Social/In/SocialReplies.cpp; no es una captura.`:

```text
C1 04 38 1F
```
