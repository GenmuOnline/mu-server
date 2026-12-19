# ActionRequest

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/action-request.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | cliente a servidor |
| Cabecera y código | `C1 18` |
| Estado | deducido |
| Se manda cuando | El cliente pide una acción; el giro por la mirada estando quieto usa 7A. |
| Qué provoca | Para 7A y dirección 0 a 7, el servidor gira al personaje quieto y avisa a sus observadores. Las demás acciones quedan pendientes. |
| Evidencia | `docs/specs/2026-12-19-giro-en-reposo.md`, `main.exe 0x59b333..0x59b83a` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `facing` |  |
| 4 | u8 | `action` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde el emisor original; no es una captura.`:

```text
C1 05 18 03 7A
```
