# SkillList

> Generado por `protocol-gen` desde `protocols/custom-1.02.09/game/skill-list.toml`. No se edita a mano: se cambia el archivo y se vuelve a generar.

| | |
|---|---|
| Sentido | servidor a cliente |
| Código | escrito a mano; el archivo da la página y los ejemplos |
| Cabecera y código | `C1 F3 11` |
| Estado | comprobado |
| Se manda cuando | El personaje entra al mundo, vuelve a él o cambia la habilidad que le da su equipo. |
| Qué provoca | El byte 4 dice la forma. Hasta FD es la cuenta de la lista completa, con tres bytes por habilidad: lugar, número y `nivel × 8 + número % 8`. FE agrega una sola: lugar, número y `nivel × 8`. FF la quita: lugar, número y `nivel × 8`, como el alta; el cliente solo mira el lugar. La lista vacía es `C1 05 F3 11 00`. El GameServer guarda 20 lugares, así que `FD` no es una cuenta alcanzable. La baja se leyó en `GCMagicListOneDelSend` y la lista vacía se deduce. Ninguna de las dos se capturó. |
| Evidencia | `docs/specs/evidencia/etapa-4.md (P16 a P18)`, `tests/fixtures/gameserver/server-skill-learned-f311.hex`, `tests/fixtures/gameserver/server-skill-list-f311.hex` |

## Campos

La posición cuenta desde el primer byte del paquete.

| Posición | Tipo | Nombre | Detalle |
|---|---|---|---|
