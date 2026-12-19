# Viaje y traslado por comando con MUna

El viaje propio recibe un nombre o un número de mapa. El traslado GM recibe un personaje conectado al mismo mundo, un mapa e índices de celda. Cada mundo decide qué formas ofrece, a qué roles concede `player.move` y qué reglas aplica su módulo Luau. El alcance acordado y el ejemplo de uso están en la especificación de MUna. [Traslados con /move](https://github.com/GenmuOnline/MUna/blob/6b6271edee24f320256f5514059f558cf98f2b40/docs/specs/muna.md#traslados-con-move)

1. Prestar el modo GM, la consulta de permisos y el destino resuelto durante la llamada de MUna. Conservar el contrato de los módulos ya publicados.
2. Recibir el texto de chat según el perfil 1.02i, resolver el comando y sus alias, y usar la identidad de la sesión. Validar mapas, llegadas configuradas y terreno según la generación activa.
3. Resolver los roles vigentes de la cuenta dentro de su mundo y aplicar la política de `roles.toml`. Exigir modo GM y permiso para la forma administrativa antes y después de evaluar el módulo. Registrar el resultado de cada intento administrativo.
4. Confirmar el traslado con la identidad vigente de actor y destinatario. Conservar la sesión, cancelar la caminata en curso y reconstruir la vista tras enviar el paquete de cambio de mapa. Verificar el guardado de posición y la reconexión.

El motor MUna forma parte de `mu-world`. Los mundos que habiliten `/move` seleccionan un módulo con su listener. La configuración controla qué traslados pueden pedirse. La regla de Season 1 conserva el nivel y el precio de referencia para Lorencia y Noria. Rust valida el débito propuesto, confirma el Zen y la posición de un viaje propio en una misma operación y conserva la autorización de los traslados administrativos. [Configuración y uso](../traslados.md)

Las pruebas automatizadas cubren el protocolo a partir del código recuperado y el estado resultante del servidor. Falta comprobar el traslado y la reconstrucción de la vista con un cliente real en Windows.
