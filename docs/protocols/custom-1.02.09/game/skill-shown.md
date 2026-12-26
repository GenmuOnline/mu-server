# SkillShown

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/skill-shown.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Cifrado | sí: viaja como C3 o C4 |
| Cabecera y código | `C1 19` |
| Estado | deducido |
| Se manda cuando | Un jugador a la vista usó una habilidad sobre un blanco, acierte o no. También lo recibe quien la usa. Si es una habilidad de apoyo exitosa, se manda al destinatario aunque no vea a quien la lanzó. |
| Qué provoca | El cliente muestra la animación. El bit 15 del blanco indica que el efecto no fue resistido. Fallar la puntería no lo apaga. En la mejora del Dark Lord (64 decimal) solo el beneficiario recibe ese bit. |
| Evidencia | `docs/specs/evidencia/etapa-4.md, P20`, `GameServer 1.02i, repack 7253ea15, GCMagicAttackNumberSend (protocol.cpp:6922-6937) y MsgSendV2 (protocol.cpp:630-641)`, `MyDLL-Research 56a39acd, clean-mydll/src/game/combat/critical_buff.cpp:48-58` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
| 3 | u8 | `skill` |  |
| 4 | u16-be | `source` |  |
| 6 | u16-be | `target` |  |

## Ejemplo 1

Bytes sin cifrar, de `Ejemplo lógico armado a mano, antes del cifrado. Sin captura.`:

```text
C1 08 19 11 12 C0 82 B4
```
