# Paquetes: alineados o pegados

Corregido el 2026-12-15: la primera versión solo había medido el lado del servidor.

## Qué hace cada uno (medido)
Comparado con un PDF del usuario (`paquetes-1.02i-openmu-mumain.pdf`, 2026-12-13; no está en el repositorio), el `main.exe` 1.02 (`c32bbd5f`), el GameServer, MyDll, OpenMU y MuMain.

| | En la red | Cómo lo arma el programa |
|---|---|---|
| **GameServer 1.00.18** | Alineado, con huecos | Copia el struct de Visual C++ |
| **Cliente 1.02** | Casi siempre igual que el struct del servidor | **Pega un campo atrás del otro** con un contador, y mete a mano un 0 donde el servidor tiene un hueco |
| **OpenMU, formato season 6** | Mezclado: el tick del login va en el byte 34, sin alinear, también en el de MuMain | Lee y escribe por posición |
| **OpenMU y MuMain, `Extended`** | Casi todo alineado (114 de 123 números) y más ancho | MuMain lo lee con un struct; OpenMU, por posición |

**El cliente 1.02 no usa structs para mandar.** Se ve en tres lugares del ejecutable:
- **Keepalive** (`0x4bee60`): escribe `C1`, el largo, `0E`, un `00` suelto (`0x4bef1a`) y recién después el tick en `+4` (`0x4bf037`).
- **Login** (`0x641bf0`): manda 49 bytes. El struct del servidor (`PMSG_IDPASS`) mide 52: faltan los 3 de relleno del final, que un struct habría mandado.
- **Precio de la tienda personal** (`3F 01`, `0x5dab08`): el número de 4 bytes va en `+5`, **sin alinear**. OpenMU lo lee en la misma posición (`PlayerShopSetItemPrice`). MyDll frena ese pedido antes de que llegue al GameServer.

**El servidor sí:** en `gs_protocol.h` hay 147 structs con el tamaño leído del binario y campos simples. En 119 las dos formas dan lo mismo; los otros 28 cierran solo con la forma alineada.

**Conclusión:** no hay una regla que sirva para todos. La posición se anota paquete por paquete.

## El PDF, revisado

| Afirma | Resultado |
|---|---|
| Login: tick en 24, versión en 28, serial en 33 | Correcto: igual en el ejecutable y en `PMSG_IDPASS` |
| La clave XOR32 es la de OpenMU anterior a season 6 | Correcto: los 32 bytes coinciden (`PreSeason6NetworkEncryptionFactoryPlugIn`) |
| Las claves SimpleModulus son las de OpenMU | Correcto: los cuatro archivos (`Enc1`, `Dec2`, `Dec1`, `Enc2`) dan los mismos números |
| Entrada al mundo de 52 bytes, igual a la 0.97 de OpenMU | Correcto. El comando del byte 50 lo pone MyDll (`MyDllTranslateCharacterInfo`); el GameServer solo deja ahí un hueco sin llenar |
| Un ítem son 7 bytes | Correcto para el cliente. El GameServer arma 4 y MyDll los lleva a 7 (`ExpandItem`) |
| Caminar es `D3` y el daño `D7` | Correcto para el `main.exe`. **En nuestra red hay una capa más:** FoxAnti cambia `D3` por `A3` y `D7` por `A4` al salir, entre otros |

No se revisaron las cuentas del final (cuántos de los 40 paquetes andan con OpenMU) ni las capturas contra OpenMU.

## La capa que el PDF no muestra
Entre el GameServer y el cliente están MyDll y FoxAnti. MyDll reescribe 32 mensajes al salir (`kShortPackets` y `kLongPackets`, `net/protocol_send.cpp`). El servidor en Rust manda directamente el resultado final, y la obfuscación queda en un módulo aparte que
se puede apagar.

## Qué seguimos
1. **Con el cliente 1.02, los bytes del original, exactos.** No es una elección: si se mueve un byte, el cliente lee mal.
2. **Ningún struct de Rust se copia directo a la red.** Se lee y se escribe por posición, campo por campo. Los paquetes de la etapa 1, a mano. Desde la etapa 2, cada paquete se describe en un archivo de su perfil y el código se genera de ahí: lo decidió el usuario el 2026-12-16, en [`protocolos-por-version.md`](protocolos-por-version.md).
   Además, Rust rechaza tomar la dirección de un campo desalineado (error E0793).
3. **Los huecos que manda el servidor se escriben en cero, y los que llegan no se miran.** El largo se comprueba antes de leer, sin exigir el relleno del final: el login trae 49 bytes, no 52.

La comprobación es la de siempre: mismos datos, mismos bytes que el GameServer viejo.
