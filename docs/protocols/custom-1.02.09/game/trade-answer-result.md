# TradeAnswerResult

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/trade-answer-result.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 37` |
| Estado | deducido |
| Se manda cuando | Durante una interacción de comercio entre jugadores. |
| Qué provoca | Resultado 0 rechazo, 1 aceptación, 2 destinatario ocupado o 3 solicitante ocupado; nivel y gremio pertenecen al par. |
| Evidencia | `https://github.com/ealujan/modern-mu-client-season-1/blob/c77d67685a08d25aa81f528038be4cc948518fd8/Client/src/game/Social/In/SocialReplies.cpp` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `result` |  |
| 4 | text | `name` | 10 bytes, con ceros hasta completar, codificación del servidor |
| 14 | u16-le | `level` |  |
| 16 | u32-le | `guild` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a partir de https://github.com/ealujan/modern-mu-client-season-1/blob/c77d67685a08d25aa81f528038be4cc948518fd8/Client/src/game/Social/In/SocialReplies.cpp; no es una captura.`:

```text
C1 14 37 01 41 6C 69 63 65 00 00 00 00 00 34 12 78 56 34 12
```
