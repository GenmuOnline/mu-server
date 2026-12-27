# Viajar con /move

En el chat, `/move lorencia` y `/move 0` llevan a tu personaje a la celda de llegada configurada para Lorencia. Para resolver un mapa por nombre o número, declará su `key` en los mapas de la generación. Noria usa `/move noria` o `/move 3` en el perfil actual.

Un GM que haya activado `/gm on` y tenga `player.move` puede usar `/move Ana lorencia 125 130` para mover a Ana, si está conectada en ese mundo y la celda es transitable. La forma de cuatro argumentos siempre exige autorización de GM, incluso con el nombre propio. `/gm off` desactiva el modo para ese personaje. El viaje de un argumento sigue sujeto a sus reglas.

## Configuración del mundo

Copiá las secciones de `commands.move` del ejemplo de configuración y elegí las formas que querés habilitar. Cada mundo define sus llegadas, alias, límites de ejecución y módulo Luau. El alias tiene los mismos permisos que el comando original. El módulo tiene que estar dentro de `scripts/` de la generación del mundo. Con el viaje o el traslado de personal habilitado, `mu-world` verifica al arrancar que el módulo registra `move` y que las llegadas existen. Con ambos apagados no lee el módulo, así que tampoco comprueba su ruta. [Ejemplo de configuración](../../config/mu-world.example.toml)

El módulo de Season 1 pide nivel 50 y cobra 2.000 Zen por un viaje a Lorencia o Noria. Magic Gladiator puede viajar desde nivel 32, según la división entera del GameServer de referencia. Para agregar otro destino de viaje propio, definí su celda de llegada en el mundo y sus condiciones en el módulo. El traslado administrativo conserva el saldo. Tras editar el módulo Luau, ejecutá `reload` en la consola del mundo. Si la recarga se aplica, el siguiente viaje usa la regla nueva, incluso en una sesión ya abierta. [Regla de Season 1](../../generations/season-1/scripts/move.luau)

Para habilitar el traslado administrativo, configurá el permiso en el archivo indicado por `commands.move.staff.roles`. Para aplicar cambios en ese archivo, reiniciá el mundo. El servidor lee el nivel del personaje seleccionado al autorizar el comando y lo vuelve a comprobar al ejecutar el traslado. Si un traslado ya tiene bloqueado el nivel del personaje, termina antes de que se confirme una revocación que esté esperando ese bloqueo. Una vez confirmada la revocación, los siguientes comandos privilegiados pierden ese permiso. [Ejemplo de roles](../../config/roles.example.toml) · [Modelo de administración](administradores.md)

Desde una conexión de administración a PostgreSQL, este ejemplo asigna el nivel `game_master` al personaje de ejemplo `Operator` en todos los subservidores:

```sql
UPDATE characters
SET staff_role = 'game_master'
WHERE lower(name) = lower('Operator') AND deleted_at IS NULL
RETURNING id, name, staff_role;
```

Comprobá que devuelva el personaje esperado. Para retirar el nivel, usá `SET staff_role = NULL` y quitá el filtro `deleted_at IS NULL`: un personaje borrado conserva el nivel y lo recupera si se restaura.

Después de aplicar la migración, reiniciá todos los procesos `mu-world` con la versión nueva. Un proceso de la versión anterior que siga en ejecución aún aplica los niveles de cuenta. La migración conserva las filas de `account_roles`. Con la versión nueva, las de `administrator` siguen habilitando la [admisión VIP](entrada-y-vip.md#vip) en su alcance y las de `moderator` y `game_master` quedan sin efecto. Si alguien debe conservar sus comandos, asignale el nivel al personaje que corresponda.

## Cobro y sesión

Luau puede aceptar el viaje con `command:allow_with_zen_cost(costo)` o rechazarlo con un mensaje. PostgreSQL confirma el débito y la posición nueva en la misma operación, con la versión y sesión del personaje. El mundo envía el traslado y el saldo una vez confirmado el resultado. Ante una pérdida de conexión durante el cobro, el servidor verifica el débito antes de permitir que un guardado posterior cambie la posición. La sesión de un traslado normal se conserva.

La forma administrativa verifica en Rust el modo GM, los roles y las conexiones antes de aplicar el traslado. El servidor registra el actor, el destino y el resultado. [Paquete de traslado](../protocols/custom-1.02.09/game/map-change.md) · [Paquete de saldo](../protocols/custom-1.02.09/game/zen-balance.md)
