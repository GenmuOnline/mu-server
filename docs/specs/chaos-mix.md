# Chaos Mix · Recetas y mejora de ítems

**Diseño propuesto para la etapa 5.** La primera entrega cubre mejorar un ítem un nivel en la Chaos Machine. Cada mundo puede ajustar la receta de su generación. Un operador puede editar los porcentajes fijos en TOML. Cuando necesita una condición o fórmula, puede seleccionar un módulo de MUna para esa mezcla. [Plan por PR](planes/chaos-mix.md)

## Recetas de la generación y ajustes del mundo

La generación define los saltos admitidos por su catálogo y su perfil de cliente. Una receta identifica el ítem de entrada, el nivel de destino, ingredientes y cantidades, costo en Zen, tasa base, modificadores declarados y resultado sobre cada objeto en caso de éxito o falla. Los resultados posibles dependen de lo que permita la receta y pueda representar el perfil. Los valores de un mundo se resuelven sobre esa base. La omisión de una tasa hereda la de la generación. Un cero explícito significa 0 %.

Este fragmento **ilustra** una configuración por mundo. Los números son de ejemplo. Cada tasa corresponde a un intento válido de alcanzar el nivel indicado. `"11"` se aplica al salto de +10 a +11.

```toml
[chaos_mix.upgrade.success_percent]
"11" = 70
"12" = 55
"13" = 40
```

El primer perfil fiel a 1.02i requiere evidencia de los saltos disponibles, ingredientes, costos, bonificaciones, consecuencias de fallar y forma en que el cliente muestra la tasa. OpenMU sirve de referencia para organizar recetas por destino, con ingredientes, Zen, tasa y tratamiento de cada pieza. Su implementación de Season 6 pertenece a ese perfil. [Receta de mejora de OpenMU](https://github.com/MUnique/OpenMU/blob/ad2347e592b63071e373e8b15b6f5719714ec07c/src/Persistence/Initialization/VersionSeasonSix/ChaosMixes.cs#L120-L171)

## Regla de MUna por mundo

La receta de TOML permite resolver la mezcla completa. Un mundo puede elegir un módulo que ajuste la tasa según datos que Rust le presta, como nivel de destino, propiedades de los materiales verificados o un evento habilitado. `MUna.on_chaos_mix_chance` es el nombre propuesto para este perfil. El contrato inicial recibe una vista de solo lectura y devuelve una tasa final. Los cambios a ingredientes, costo o resultado se configuran por receta. Una futura regla para elegir entre recetas necesita su propio caso y validación. [Contrato `mix_chance`](contratos-lua-items.md#contratos-que-sumaría-al-llegar-a-cada-sistema)

La unidad propuesta para el contrato es el punto básico. `5500` significa 55 %. Rust valida el rango de la receta y la precisión que pueda representar el perfil. Un módulo ausente conserva la tasa declarada. Un error, un plazo vencido o una tasa inválida cancela el pedido antes del cobro.

## Vista previa y confirmación

1. Rust valida la receta, el estado y dueño de los ingredientes, y cómo se presenta el resultado en el cliente. La vista previa calcula la tasa efectiva sin sortear. Si cambia una condición que afectaba lo mostrado, se requiere una vista válida para la nueva combinación antes de cobrar. La forma concreta de renovar o invalidar una vista depende de la evidencia del perfil.
2. Un intento aceptado fija la revisión de contenido, la tasa y el identificador de operación. Rust vuelve a comprobar sesión, objetos, espacio y saldo. Una sola tirada decide el resultado. Un rechazo conserva el Zen y los objetos. Una mezcla válida que falla aplica las pérdidas configuradas por la receta.
3. PostgreSQL confirma el cobro, los movimientos y cambios de los objetos, el resultado y el historial en la misma operación. Si la confirmación queda incierta, el servidor resuelve el mismo identificador y conserva su resultado. Un reintento interno con ese identificador reutiliza la decisión. Un nuevo pedido del cliente pasa por las comprobaciones de su perfil y el estado vigente.
4. Una revisión válida afecta los intentos siguientes. Un error al preparar una revisión conserva la anterior. Una recarga durante la confirmación conserva la tasa y el resultado del intento aceptado.

Las tasas nativas, las pérdidas, la precisión que presenta el cliente y el costo al fallar quedan por comprobar antes de cerrar el perfil 1.02i. La prueba de recuperación usa una base descartable y compara Zen, identidad de los objetos y resultado antes y después de perder la respuesta.
