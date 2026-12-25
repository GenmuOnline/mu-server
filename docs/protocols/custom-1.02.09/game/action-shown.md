# ActionShown

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/action-shown.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cabecera y código | `C1 18` |
| Estado | deducido |
| Se manda cuando | Un personaje a la vista gira estando quieto (7A) o levanta el escudo (12). Quien levanta el escudo ya ve la acción en su propio cliente. |
| Qué provoca | El cliente actualiza la orientación del personaje y muestra la postura o la guardia indicada. |
| Evidencia | `docs/specs/2026-12-19-giro-en-reposo.md`, `main.exe 0x4cb750`, `GameServer 1.02i, ObjUseSkill.cpp:181-205`, `MuRet e4b5ed16, Client/src/game/Actors/In/ActionReply.cpp:48-51` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u16-be | `key` |  |
| 5 | u8 | `facing` |  |
| 6 | u8 | `action` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo construido desde el receptor original; no es una captura.`:

```text
C1 07 18 12 C0 03 7A
```

## Ejemplo 2

Bytes sin cifrar, de `Guardia de escudo de un personaje que mira al este. Ejemplo lógico sin captura.`:

```text
C1 07 18 12 C0 03 12
```
