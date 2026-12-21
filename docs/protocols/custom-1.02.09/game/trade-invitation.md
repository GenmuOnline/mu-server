# TradeInvitation

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/trade-invitation.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 36` |
| Estado | deducido |
| Se manda cuando | Durante una interacción de comercio entre jugadores. |
| Qué provoca | El cliente muestra el nombre del solicitante. |
| Evidencia | `https://github.com/ealujan/modern-mu-client-season-1/blob/c77d67685a08d25aa81f528038be4cc948518fd8/Client/src/game/Social/In/SocialReplies.cpp` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | text | `name` | 10 bytes, con ceros hasta completar, codificación del servidor |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido a partir de https://github.com/ealujan/modern-mu-client-season-1/blob/c77d67685a08d25aa81f528038be4cc948518fd8/Client/src/game/Social/In/SocialReplies.cpp; no es una captura.`:

```text
C1 0D 36 41 6C 69 63 65 00 00 00 00 00
```
