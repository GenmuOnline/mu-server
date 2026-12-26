# Zen en el suelo para el cliente 1.02.09

En el aviso de caída `C2 20`, el montón de 60.007 Zen de la [prueba de recogida](../../../apps/mu-world/src/server/tests/entry/loot.rs) debe llevar `0F 00 EA 00 67 E0 00`. Los siete bytes son `0F alto medio 00 bajo E0 00`. La cantidad visible tiene 24 bits. Por encima de 16.777.215 el cliente ve ese máximo y al recoger se acredita la cantidad completa.

## Por qué cambia el identificador

El GameServer del repack escribe `CF alto medio 80 bajo` en el [formato interno de P43](https://github.com/GenmuOnline/mu-server/blob/dd523743713570c938e17e0baadc5617117d90af/docs/specs/evidencia/etapa-4.md#L98-L99). En `mu-server-repack-research-102i` (`7253ea15`), [MyDll convierte esa entrada](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/mydll-gameserver/decompilacion-completa/static/pseudo/0x10008881.c#L52-L70) antes de que llegue al cliente. Nuestro servidor escribe directamente el resultado de la conversión.

El cliente [reconstruye el tipo](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/0054b3a0_FUN_0054b3a0.c#L5-L9) con los bytes 0, 3 y 5. Al [dibujar Zen](https://github.com/EmaNLJN/mu-server-repack-research-102i/blob/7253ea15389320b68883d2711b1ee4d78a7ef161/client-research/mainexe-vmxp-c32bbd5f/decompiled/functions/00608350_FUN_00608350.c#L29-L40) busca `1C0F`. Completar la entrada interna con dos ceros daba `01CF`.

OpenMU (`45f0e430`) también usa el [grupo 14 y el número 15](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/Network/Packets/ServerToClient/ConnectionExtensions.cs#L1508) y sitúa los [tres bytes del importe](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/Network/Packets/ServerToClient/MoneyDropped.cs#L14-L29) en las mismas posiciones. El perfil local conserva el límite visual y el saldo real por separado.

## Caída y recogida

La muerte [coloca Zen en el mapa](../../../apps/mu-world/src/world_thread/loot.rs) si hay un montón que entregar. La mochila conserva su saldo hasta que el cliente pide la [recogida](../../../protocols/custom-1.02.09/game/pick-up-item.toml) y el servidor [confirma el abono](../../../apps/mu-world/src/presence/ground_loot.rs). En la prueba, el personaje tiene 1.000 antes y después de la caída. Pasa a 61.007 tras recoger y conserva ese saldo si repite el pedido. Otro personaje que llega después de la caída recibe el mismo tipo e importe sin la marca de caída nueva.

**Prueba en el cliente.** Falta ver el montón en pantalla al caer y al entrar después en la zona, y recogerlo. La corrección solo afecta a montones que el mundo llegó a generar.
