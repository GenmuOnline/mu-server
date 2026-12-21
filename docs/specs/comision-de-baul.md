# Comisión de retiro del baúl en MUna

Cada mundo puede elegir una regla de Luau que cotiza la comisión al retirar un ítem o Zen. El módulo registra una función `MUna.on_vault_withdrawal_fee`. Recibe una vista de solo lectura con `level`, `has_pin`, `kind` (`item` o `zen`), `default_fee_zen` y `max_zen`. El PIN sigue siendo optativo por baúl. El módulo recibe solo si existe, y no interviene en su comprobación.

```luau
MUna.on_vault_withdrawal_fee(function(withdrawal)
    if withdrawal.kind == "item" then
        return 0
    end
    return withdrawal.default_fee_zen
end)
```

`default_fee_zen` es la comisión calculada según el nivel del personaje y si el baúl tiene PIN: al nivel 1 son 1 Zen sin PIN y 2 Zen con PIN. El módulo puede devolver otro importe: un solo entero entre 0 y `max_zen`, el máximo de Zen que puede llevar un personaje. Cero hace gratuito el retiro. Cada mundo puede elegir un módulo o una tarifa fija con el mismo límite. Si omite ambos, usa la comisión por nivel y PIN. Los depósitos siguen siendo gratuitos y no ejecutan la regla.

Por ejemplo, desde un archivo en `config/`:

```toml
[vaults.fee_module]
path = "../generations/season-1/scripts/vault_fee.luau"
memory_bytes = 1048576
execution_milliseconds = 50
concurrent_evaluations = 4
```

La ruta relativa parte del directorio del archivo de configuración. Como en `/move`, el operador puede indicar un archivo fuera del directorio de la generación, incluso mediante una ruta absoluta. Dejar ambas rutas dentro de `scripts/` y rechazar enlaces que salgan de ese directorio queda como seguimiento del [diseño de MUna](muna.md).

Al arrancar, `mu-world` valida el registro y cotiza un retiro de ítem y otro de Zen para un personaje de nivel 1 sin PIN, con la comisión por defecto y el tope de Zen que permite llevar. Cada cotización usa los límites configurados. Si falla el registro o falla alguna cotización de prueba, el mundo no arranca. Las dos muestras comprueban que la regla puede ejecutarse; no garantizan que cotice para todos los personajes.

Para cada retiro viable, `mu-world` verifica sesión, PIN y ventana del baúl antes de evaluar la regla y vuelve a comprobar el estado después de obtener la cotización. Si todos los cupos de evaluación están ocupados, el mundo registra un aviso en el log y rechaza el retiro de inmediato, sin esperar, cobrar ni mover nada. Un error de evaluación o una cotización inválida tampoco cobra ni mueve nada. En estos casos el jugador recibe el resultado de rechazo sin un aviso adicional.

Si una tarifa fija o una cotización válida no se puede pagar, todo retiro que de otro modo sería posible se rechaza con un aviso que indica el importe. La comisión sale de un solo saldo y debe dejarlo positivo. El baúl admite hasta 100.000.000 Zen y el personaje hasta 2.000.000.000. Una comisión de cero no requiere Zen para el cobro. Si el monto solicitado supera el Zen del baúl, se rechaza la transferencia sin cotizar ni mostrar un aviso de comisión.

PostgreSQL confirma el cobro y el retiro juntos. Resolver un recibo existente conserva el importe de la operación original.

Se comparó una regla específica para el baúl con un evento común de comisiones. Se eligió la regla específica para admitir los datos del baúl y dejar el diseño de precios de otros sistemas para sus propias tareas.
