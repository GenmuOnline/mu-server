# ConnectServer: qué contesta el original

> **Fuente principal: la rama `connectserver/reconstruction`**, con el ConnectServer analizado entero (`connectserver/docs/spec/M1` a `M9`), pruebas en vivo (`vm_evidence/VM_TESTS_2026-10-15.md`) y conversaciones grabadas (`vm_evidence/wire_golden/*.json`).
> Se encontró después de las preguntas de abajo. Donde no coincidían, se corrigió acá.
>
> **Cuidado al probar contra el original:** cada conexión que cierra él le mata un hilo, y con dos deja de contestar. No hay que pedirle la lista sin mundos prendidos ni mandarle basura.

Preguntado al ConnectServer del laboratorio el 2026-12-15, por TCP al puerto 44405. Solo lectura. La IP de la respuesta se omite.

| # | Qué se manda | Qué contesta |
|---|---|---|
| 1 | nada, solo conectarse | `C1 04 00 01`, enseguida |
| 2 | `C1 04 F4 02` (pedir la lista) | `C2 00 0A F4 02 01 00 00 00 CC` |
| 3 | lo mismo otra vez, en la misma conexión | la misma lista |
| 4 | `C1 06 F4 03 00 00` (elegir el servidor 0) | `C1 16 F4 03`, la IP en 16 bytes y el puerto en 2, bajo primero (55901) |
| 5 | `C1 06 A9 20 9C 2F` (lo manda el cliente al entrar) | nada |
| 6 | el pedido 2 partido en dos envíos | la lista, una vez |
| 7 | los pedidos 2 y 4 pegados en un envío | las dos respuestas, en orden |
| 8 | `C1 06 F4 03 63 00` (un servidor que no existe) | nada; la conexión sigue abierta |

**Esto cierra una duda de los dos planes:** el saludo sale al aceptar la conexión, no como respuesta al `A9`.

La lista: cantidad en 1 byte y 4 bytes por servidor: el código en 2 bytes, bajo primero; la carga; y un byte que el original nunca escribe y sale en `CC`. El cliente original recibe otra forma porque FoxAnti la traduce en la PC del jugador.

**Sin confirmar:** si el ConnectServer del laboratorio usa la carga que manda el GameServer por UDP (`PMSG_SERVERINFO`, `C1 01`, 16 bytes) y en qué puerto la espera.

## Segunda ronda (mismo día, solo pedidos válidos)

| # | Qué se manda | Qué contesta |
|---|---|---|
| 9 | `C1 06 05 00 61 02` (el lanzador, versión 0.97.02) | `C1 04 02 00` |
| 10 | `C1 06 05 00 5F 01` (otra versión) | `C1 A8 05 …`, 168 bytes con los datos para bajar el parche por FTP |
| 11 | `C1 04 99 00` (un código que no atiende) | nada; sigue atendiendo |
| 12 | `C1 04 F4 09` (un subcódigo que no atiende) | nada; sigue atendiendo |
| 13 | 12 conexiones a la vez desde la misma PC | saluda a las 12 |
| 14 | 75 segundos sin mandar nada y después `C1 04 F4 02` | la lista. **Corta recién a los 3 minutos** (revisa cada 3): un pedido atendido renueva el plazo; «ocupado» y un mundo apagado, no |

## Leído en `disasm/CS.asm`

| Regla | Dónde |
|---|---|
| Códigos que atiende: `01`, `05`, `06`, `07`, `10`, `11`, `12`, `F4` (`02`, `03`, `04`) y `F5` (`00`). El cliente 1.02 usa `F4 02` y `F4 03` | tabla en `0x40aacd` |
| Aviso del GameServer, UDP 55557, `C1 01`: código en `+4`, carga en `+6`, jugadores en `+8` | `0x4098a0` |
| Aviso del JoinServer, UDP 55557, `C1 02`, 8 bytes, uno por segundo: un número de 4 bytes en `+4` | `0x40c670`; JoinServer `0x41325f` |
| Un mundo con más de 10 s sin aviso sale de la lista, y elegirlo no tiene respuesta | `0x409b15` |
| Contesta `C1 06 F4 05 CC CC` (ocupado) si el número del JoinServer pasa de 150, o si hubo más de 200 elecciones desde su último aviso | `0x40c364`, `0x40c385` |
| Si el JoinServer calla 5 s, el número pasa a 101 y la cuenta vuelve a 0, una sola vez | `0x409b8a` |
| Con la lista configurada vacía, no contesta. **Con mundos configurados pero todos apagados, desconecta al cliente** | `0x40c0a8`; `0x40c157`, en vivo |
| Un código mayor que 999 se toma como 0 | `0x40c35d` |
| Un mundo oculto no sale en la lista, pero se puede elegir | `0x40b864`, `0x40c3ed` |
| Cada mundo de la lista: el código (2 bytes, de `slot+0x04`), la carga (`slot+0x2E`) y un byte sin escribir, que queda con el `CC` del relleno de la pila. La carga la pone en 0 la lectura del archivo y la cambia el aviso del GameServer | `0x40b876`; `0x40b811`; `0x409520`, `0x409909` |
| Una cabecera que no es `C1` ni `C2`: tira lo acumulado y sigue. Un largo 0: lo anota y sigue, sin descartarlo | `0x402d4a`, `0x402de6` |

**Defecto del original:** si el JoinServer deja de avisar, la cuenta no vuelve nunca a 0, y después de 200 elecciones contesta "ocupado" para siempre.

**El byte 8 de la lista es la carga.** Las dos grabaciones difieren ahí porque el mundo tenía carga 1 el 2026-10-15 y 0 el 2026-12-15. FoxAnti lee igual: la palabra de los bytes 6 y 7 como código, el byte 8 como carga, y no mira el 9 (`fox_parse_f4_02`, `0x341170`, en `mu-online-reverse-lab`).

**Las dos formas de la lista.** Este ConnectServer manda `F4 02`. El `main.exe` 1.02 entiende `F4 06`: `C2 00 0B F4 06 00 01 00 00 00 00`, con la cantidad en 2 bytes (alto primero) y 4 bytes por mundo. FoxAnti convierte una en la otra en la PC del jugador.
Con FoxAnti, solo los códigos 0 a 20 vuelven iguales al elegir.
