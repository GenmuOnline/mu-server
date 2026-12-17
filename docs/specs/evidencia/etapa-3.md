# Etapa 3 · Primeras referencias del 1.02i

Revisión del 2026-12-17. La captura permite comprobar el inventario de entrada. Los tamaños, fórmulas y equipos iniciales provienen de lecturas del código y los datos. Todavía falta contrastarlos jugando con el cliente original. Los ejemplos de [ítems](../items.md) usan datos de season 6.

## Inventario al entrar

[Captura de entrada](../../../tests/fixtures/gameserver/server-inventory-f310.hex) del 2026-10-30 y [lectura del cliente](gameserver.md#f3-10-el-inventario--cable). La cabecera lógica es `C2 01 2E F3 10 25`. El paquete viaja cifrado como C4, incluso vacío. La [descripción del protocolo](../../../protocols/webzen-1.02i/game/inventory.toml) ya admite entradas de ocho bytes.

| Verificación en la captura descifrada | Resultado |
|---|---|
| Longitud | 302 bytes, seis de encabezado y 37 × 8 de contenido |
| Lugares distintos | 37, ocho de equipo y 29 de mochila |
| Primera entrada | `00 10 EF 73 40 00 00 00` |
| Última entrada | `3A 10 6F 6A 40 00 90 00` |

El primer byte identifica el lugar. Los otros siete describen el ítem para el cliente. [MyDLL, expansión y armado de listas](https://github.com/EmaNLJN/MyDLL-Research/blob/56a39acd/clean-mydll/src/game/items/item_packets.cpp#L15-L83) completa datos del ejemplar vivo que faltan en los cuatro bytes que arma el GameServer. El programa de referencia [prueba_items.cpp](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/tests/prueba_items.cpp#L42-L52) emite esos cuatro bytes. Para comparar con el cable hay que incluir también la transformación de MyDLL.

Quedan tres representaciones distintas para verificar. La creación devuelve 24 bytes de equipo, la lista de personajes usa 17 y el inventario tiene un registro por ítem. La [aparición de otro personaje](gameserver.md) sigue pendiente de la [prueba de dos clientes](etapa-2-windows.md). Un acierto en el inventario propio no valida la apariencia que ven los demás.

## Espacio disponible

El GameServer comprueba el rectángulo entero. [MyDLL](https://github.com/EmaNLJN/MyDLL-Research/blob/56a39acd/clean-mydll/src/gs/gs_offsets.h#L75-L81) confirma los límites y los doce lugares anteriores a la mochila.

| Lugar | Ancho × alto | Primera y última celda | Lectura del GameServer |
|---|---|---|---|
| Mochila | 8 × 8 | 12 a 75 | [user.cpp, inventario](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/reconstructed/win32-vc6/user.cpp#L6555-L6579) |
| Baúl | 8 × 15 | 0 a 119 | [user.cpp, baúl](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/reconstructed/win32-vc6/user.cpp#L6742-L6765) |
| Oferta de comercio | 8 × 4 | 0 a 31 | [user.cpp, comercio](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/reconstructed/win32-vc6/user.cpp#L7759-L7780) |

Casos deducidos para probar el borde de la mochila. Un objeto de 1 × 2 en 67 ocupa también 75. En 68 sobresale. Uno de 2 × 1 en 19 cruzaría de fila. La unicidad de la celda inicial en SQL deja pasar el caso de dos objetos que empiezan en 67 y 75 y se pisan. El juego tiene que validar la superficie completa también al cargar.

## Catálogo y fórmulas

En la [tabla del servidor en uso](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/client-research/mu-golden/servidor-en-uso-vm2003/item%28Kor%29.txt) figuran los cuatro ejemplos que pide el diseño. Los números de grupo e ítem son del perfil del cliente. Las reglas del juego usan claves estables.

| Nombre | Grupo, número | Línea | Tamaño |
|---|---|---|---|
| Kris | 0, 0 | 13 | 1 × 2 |
| Wings of Dragon | 12, 5 | 345 | 3 × 3 |
| Box of Luck | 14, 11 | 425 | 1 × 1 |
| Dark Raven | 13, 5 | 377 | 1 × 1 |

- **Requisitos.** La Kris tiene nivel base 6. Los coeficientes de fuerza y agilidad son 39/39 en el repack y 40/40 en el cliente según el [laboratorio](https://github.com/EmaNLJN/mu-online-reverse-lab/blob/9f83b4c7/analysis/mainexe/evidence/s31-assets/divergencias-cliente-servidor.md#L118-L128). Con la [fórmula entera del servidor](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/win32-vc6/zzzitem.cpp#L177-L197), una Kris normal +3 sin opciones requiere 35/35 usando 39. Sustituir 40 en esa misma fórmula da 38/38. Son cuentas para probar el redondeo. Falta comprobar el texto del cliente.
- **Durabilidad base.** Con 20 en la tabla y una Kris normal, el [GameServer reconstruido](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/reconstructed/win32-vc6/zzzitem.cpp#L2149-L2172) deja en cero la durabilidad de +12 y +13. El [repack integrado](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/win32-vc6/zzzitem.cpp#L2193-L2214) da 46 y 52. Documentar qué fórmula adopta la generación antes de fijar estos dos resultados en las pruebas.
- **Variantes.** Para las cajas hay que verificar el nivel que distingue cada variante. Para Dark Raven hay que verificar los datos de la mascota. Las dimensiones por sí solas no habilitan abrir cajas ni ganar experiencia.

## Equipo de un personaje nuevo

[DataServer, creación y vista previa](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/dataserver/src/reconstructed/mfc-vc6/ds_handlers.cpp#L842-L888). El DataServer consulta la durabilidad del artículo en su tabla y arma doce pares de bytes para la vista previa. Cada lugar vacío vale `FF FF`.

| Clase | Lugar 0 | Lugar 1 |
|---|---|---|
| Dark Wizard | Vacío | Vacío |
| Dark Knight | Small Axe (1, 0) | Vacío |
| Fairy Elf | Arrow (4, 15) | Short Bow (4, 0) |
| Magic Gladiator | Short Sword (0, 1) | Small Shield (6, 0) |

El DataServer usa la fila del Dark Knight cuando la clase es mayor que 3. Eso explica el hacha del Dark Lord. El [acuerdo sobre sus atributos](../errores-del-1.02i.md) fija sus cinco atributos. Queda por elegir el equipo inicial del Dark Lord en la configuración de ejemplo.

## Comprobaciones repetibles

Desde la raíz del servidor, con las referencias de la etapa 2 ya incluidas en el repositorio, ejecutar

```sh
cargo test --locked -p protocol --features client --test world_messages the_inventory
```

El 2026-12-17 pasaron las dos pruebas. Una lee la cantidad, los lugares primero y último y el primer ítem de la captura. La otra comprueba el encabezado del inventario vacío. [MuRet](https://github.com/ealujan/modern-mu-client-season-1/blob/c77d6768/Client/src/game/Protocol/Items/InventoryList.cpp#L20-L55) también lee la cantidad en la posición 5. Falta contrastar la codificación de los atributos de cada ejemplar que produzca el juego.

Para la durabilidad, el [banco de prueba del repack](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/tests/prueba_items.cpp#L154-L160) y [su comparador](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15/gameserver/src/integrated/tests/emular_items.py#L193-L197) recorren 1024 índices × 16 niveles × 2 estados de excelente. Se comprobó por lectura cómo se construyen los 32.768 casos. Sigue pendiente la comparación de Rust contra resultados independientes.
