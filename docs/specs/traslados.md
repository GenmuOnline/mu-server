# Viajar con /move

En el chat, `/move lorencia` y `/move 0` llevan a tu personaje a la celda de llegada configurada para Lorencia. Para resolver un mapa por nombre o número, declará su `key` en los mapas de la generación. Noria usa `/move noria` o `/move 3` en el perfil actual.

Un GM que haya activado `/gm on` y tenga `player.move` puede usar `/move Ana lorencia 125 130` para mover a Ana, si está conectada en ese mundo y la celda es transitable. La forma de cuatro argumentos siempre exige autorización de GM, incluso con el nombre propio. `/gm off` desactiva el modo para ese personaje. El viaje de un argumento sigue sujeto a sus reglas.

## Configuración del mundo

Copiá las secciones de `commands.move` del ejemplo de configuración y elegí las formas que querés habilitar. Cada mundo define sus llegadas, alias, límites de ejecución y módulo Luau. El alias tiene los mismos permisos que el comando original. El módulo tiene que estar dentro de `scripts/` de la generación del mundo. Con el viaje o el traslado de personal habilitado, `mu-world` verifica al arrancar que el módulo registra `move` y que las llegadas existen. Con ambos apagados no lee el módulo, así que tampoco comprueba su ruta. [Ejemplo de configuración](../../config/mu-world.example.toml)

El módulo de Season 1 pide nivel 50 y cobra 2.000 Zen por un viaje a Lorencia o Noria. Magic Gladiator puede viajar desde nivel 32, según la división entera del GameServer de referencia. Para agregar otro destino de viaje propio, definí su celda de llegada en el mundo y sus condiciones en el módulo. El traslado administrativo conserva el saldo. Para aplicar un cambio de módulo en esta entrega hay que reiniciar el mundo. [Regla de Season 1](../../generations/season-1/scripts/move.luau)

Para habilitar el traslado administrativo, configurá el permiso en el archivo indicado por `commands.move.staff.roles`. Una cuenta puede tener un rol global o uno limitado al número de mundo. Solo se consideran los roles vigentes. Una cuenta con modo GM activo pierde el permiso al revocar su último rol habilitante. [Ejemplo de roles](../../config/roles.example.toml) · [Modelo de administración](administradores.md)

La migración `0006_account_roles` crea las asignaciones persistentes. Desde la conexión de administración a PostgreSQL, el siguiente ejemplo asigna el rol `game_master` a la cuenta de ejemplo `Operator` en el mundo 0. Para un alcance global se usa `NULL` como mundo.

```sql
INSERT INTO account_roles (account_id, world_id, role, granted_by)
SELECT id, 0, 'game_master', 'console'
FROM accounts
WHERE lower(login_name) = lower('Operator');
```

## Cobro y sesión

Luau puede aceptar el viaje con `command:allow_with_zen_cost(costo)` o rechazarlo con un mensaje. PostgreSQL confirma el débito y la posición nueva en la misma operación, con la versión y sesión del personaje. El mundo envía el traslado y el saldo una vez confirmado el resultado. Ante una pérdida de conexión durante el cobro, el servidor verifica el débito antes de permitir que un guardado posterior cambie la posición. La sesión de un traslado normal se conserva.

La forma administrativa verifica en Rust el modo GM, los roles y las conexiones antes de aplicar el traslado. El servidor registra el actor, el destino y el resultado. [Paquete de traslado](../protocols/custom-1.02.09/game/map-change.md) · [Paquete de saldo](../protocols/custom-1.02.09/game/zen-balance.md)
