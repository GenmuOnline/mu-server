# Zen que se pierde al morir por un monstruo

Sin una regla de Luau, morir por un monstruo cobra lo que dicen los tramos de `[death]` en el perfil de juego:

- `zen`: porcentaje de la mochila, con los tramos del 1.02i.
- `main_vault_zen`: opcional por grado, con la misma forma que `zen`. Cobra solo el baúl principal (posición 0). Si falta, ningún baúl paga.

Con una regla, ella decide sobre la mochila y sobre todos los baúles que el mundo permite a la cuenta, del 0 a `vaults.extra_count`. No hay una lista aparte de baúles habilitados. Sin configurarla no se crea ninguna VM.

Con la regla activa, cada baúl consultado agrega 18 bytes al comando del recibo, incluso si no paga. Con los tres adicionales del ejemplo son 72 bytes por muerte, más los campos comunes. Con 32.767 adicionales son 589.824 bytes antes de la compresión de PostgreSQL. Tenelo en cuenta al elegir `vaults.extra_count` y la retención de los recibos.

## Configurar la regla

En el archivo de `mu-world`:

```toml
[death_zen_module]
path = "../generations/season-1/scripts/death_zen_loss.luau"
memory_bytes = 1048576
execution_milliseconds = 50
concurrent_evaluations = 4
waiting_evaluations = 64
```

La ruta relativa parte del directorio del archivo de configuración. El archivo tiene que estar dentro de `scripts/` de la generación del mundo: uno fuera, o un enlace que salga de ese directorio, no se carga y el mundo cobra los importes de `[death]`. El cambio se aplica al reiniciar. `execution_milliseconds` cubre la espera de un cupo y la ejecución, y debe ser menor que `respawn_milliseconds` de `[death]`. `waiting_evaluations` limita cuántas muertes esperan un cupo a la vez; con 0 no espera ninguna. Los valores son de ejemplo y no están medidos.

## Escribirla

```luau
MUna.on_death_zen_loss(function(death)
    return death.default_loss_zen
end)
```

| Campo de solo lectura | Valor |
|---|---|
| `death.level` | Nivel al morir |
| `death.reputation` | Grado al morir: 1 `great_hero`, 2 `hero`, 3 `commoner`, 4 `warned`, 5 `outlaw`, 6 `murderer` |
| `death.map_number` | Mapa de la muerte |
| `death.carried_zen` | Zen de la mochila |
| `death.default_loss_zen` | Pérdida de la mochila según `zen` |
| `death.vaults` | Lista de todos los baúles disponibles; se recorre con `ipairs` |
| `vault.position` | Número del baúl; el 0 es el principal |
| `vault.zen` | Zen guardado; 0 si el baúl todavía no se usó |
| `vault.selected` | Si es el baúl que la cuenta tiene elegido |
| `vault.default_loss_zen` | Pérdida según `main_vault_zen`; 0 fuera del principal |

Usá `vault.position` como clave de los descuentos. La lista se recorre desde el índice 1 y el baúl principal tiene posición 0. Para configurar el editor, generá las declaraciones en MUna con `cargo run --locked --example declarations -- death-zen-vaults`.

La regla puede devolver:

- **Un número:** lo que pierde la mochila. Los baúles pierden lo que dice `main_vault_zen`.
- **Un número y una tabla por posición:** lo que pierde la mochila y cada baúl. Un baúl que no está en la tabla no pierde nada, incluido el principal. `return 100, {}` cobra solo la mochila.

Cada importe es un entero entre 0 y el saldo correspondiente, y la tabla solo puede nombrar posiciones de la lista. La regla solo dispone de `assert`, `error`, `ipairs` y `MUna`: no existe la biblioteca `math`.

### Ejemplos

Importe fijo, acotado a la mochila porque devolver 1000 a secas falla con menos:

```luau
MUna.on_death_zen_loss(function(death)
    return if death.carried_zen < 1000 then death.carried_zen else 1000
end)
```

Parte del saldo, con la división entera `//` porque no se admiten fracciones de Zen:

```luau
MUna.on_death_zen_loss(function(death)
    return death.carried_zen // 20
end)
```

La mochila según el perfil y un 1 % del baúl elegido:

```luau
MUna.on_death_zen_loss(function(death)
    local losses = {}
    for _, vault in ipairs(death.vaults) do
        if vault.selected then
            losses[vault.position] = vault.zen // 100
        end
    end
    return death.default_loss_zen, losses
end)
```

Perdonar la mochila y cobrar solo el principal según el perfil:

```luau
MUna.on_death_zen_loss(function(death)
    for _, vault in ipairs(death.vaults) do
        if vault.position == 0 then
            return 0, { [0] = vault.default_loss_zen }
        end
    end
    return 0
end)
```

## Al arrancar

`mu-world` lee el archivo, lo compila, comprueba el registro y prueba la regla con cuatro combinaciones en el mapa 0. En todas ofrece los baúles del 0 a `extra_count`.

1. Saldos llenos, con el grado y el nivel en que el mundo más cobra. El baúl 1 está elegido, o el 0 si no hay extras.
2. Saldos no redondos, con el grado que tiene un personaje común al cargar (`hero` si `hero_system` está activo). El baúl 2 está elegido, o el último que exista.
3. Todo vacío, con el 0 elegido.
4. Saldos positivos sin un baúl elegido entre los disponibles. Puede pasar si la cuenta eligió un baúl que este mundo no ofrece.

Una regla que nombra a ciegas un baúl que el mundo no permite no pasa las pruebas.

Si algo de esto falla, **el mundo arranca igual y cobra los importes de `[death]`** hasta el próximo reinicio. Al arrancar queda un aviso `death Zen rule not loaded` con el archivo y la causa. Conviene revisar el log después de cambiar la regla.

El mundo no arranca, en cambio, si el error está en la configuración: TOML inválido o con campos desconocidos, un perfil sin `[death]`, un `execution_milliseconds` que no sea menor que la reaparición, o una ruta que no sea un archivo regular.

## Durante la partida

Si la regla falla, devuelve un valor inválido, supera su plazo, no consigue un cupo, encuentra la cola llena o se cierra el proceso que la evalúa, **se cobran los importes de `[death]`**: la mochila por `zen` y el principal por `main_vault_zen`. No se aplica ninguna parte de lo que devolvió la regla.

Si la mochila o algún baúl no entra en un entero de 32 bits, la regla no se consulta y `[death]` se aplica sobre los saldos completos.

Si el perfil cobra el principal y su saldo no se pudo leer, no se cobra ni se consulta nada todavía: primero hay que recuperar ese saldo.

La regla solo se consulta con la lista completa, del 0 a `extra_count`, sin faltantes ni repetidos. Si la lectura de la cuenta falla o la lista llega mal formada, queda el mismo aviso y se cobran los importes de `[death]`; de un baúl repetido o ajeno al mundo no se cobra nada.

Cada falla deja un aviso `death Zen rule failed` con la causa, el archivo, el nivel, el grado, el mapa y la cantidad de baúles. No se registran saldos, el mensaje de `error()` ni el código. Los errores durante la partida no indican la línea; los de arranque, sí.

La regla se evalúa una vez por muerte, fuera del hilo del mundo. Los reintentos conservan la decisión y el identificador de la operación. La mochila y los baúles se cobran juntos.

## Si PostgreSQL no confirma el cobro

El aviso `a death charge was not confirmed` indica un problema al cobrar una decisión ya tomada. Volver a aplicar la tarifa de TOML en ese punto podría cobrar dos veces. El mundo consulta el recibo y conserva la deuda al cambiar de sesión. Mientras la deuda siga abierta, el personaje espera para reaparecer. Su guardado periódico conserva la XP y el nivel guardados, pero puede registrar la posición de reaparición con vida y maná completos.

La ventana de reintentos es de 12 horas. Si la base rechaza el cobro definitivamente o se agota la ventana sin constancia de pago, el personaje queda caído hasta volver a entrar. Se omite el guardado final de esa condición. El aviso `giving up on a death charge` informa si se pudo comprobar el cobro al vencer el plazo.

El cobro guarda en la misma transacción el Zen, la XP que deja la muerte con su nivel, la posición de reaparición y los recursos completos. El recibo identifica esa transacción. Si se pierde la respuesta, un reintento conserva el identificador y el contenido de la operación.

## Salida y caída del proceso

El 1.02i eleva a 1 la vida y el maná guardados por debajo de ese valor y carga al personaje en su celda guardada, incluso si es la celda de la muerte. [GameServer, `gObjSetCharacter` en `user.cpp:1348–1351`, revisión `7253ea15`](evidencia/gameserver.md#f3-03-elegir-y-entrar--cable).

OpenMU cancela la reaparición pendiente al quitar del mundo al personaje y lo mueve a la puerta de la zona segura de su mapa antes de guardarlo. Tras un corte de proceso, vuelve al último estado guardado. [`Player.cs:1299–1340,1829–1856`](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/Player.cs#L1829-L1856), [`RespawnCoordinator.cs:400–432`](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/RespawnCoordinator.cs#L400-L432), [`PlayerMapTransitions.cs:185–188,398–405`](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/GameLogic/PlayerMapTransitions.cs#L398-L405).

Por decisión del dueño del 27 de diciembre de 2026, este servidor guarda al caído como lo dejaría su reaparición, tanto al salir definitivamente del mundo o vencer la gracia como en cada guardado periódico. Se guardan el destino de reaparición de su mapa y la vida y el maná completos. El mundo elige ese destino una vez al morir con un sorteo separado del combate y del botín. La salida no vuelve a cobrar la muerte. Si se reconecta durante la gracia, conserva la posición y la muerte que siguen activas en memoria. Después de un corte, la entrada carga el último estado confirmado.
