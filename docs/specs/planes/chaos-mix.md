# Chaos Mix · Plan de implementación

> **Plan propuesto para la etapa 5.** Ejecutar por PR con `superpowers:executing-plans` o `superpowers:subagent-driven-development` y la selección de modelos de `AGENTS.md`.

**Objetivo.** Configurar y jugar una mejora de ítem por nivel de destino, con una tasa que cada mundo puede ajustar y un resultado recuperable.

**Arquitectura.** `content` prepara la receta y sus ajustes. `mu-world` usa el perfil del cliente para presentar la mezcla. `game` resuelve el resultado con un sorteo aportado desde el servidor. `storage` confirma la operación. MUna se incorpora como una política opcional de tasa después del camino completo por TOML.

**Tecnología.** Rust, TOML, SQLx y PostgreSQL del servidor. Luau a través de la dependencia de MUna existente cuando se incorpore el perfil de mezclas.

**Spec.** [Chaos Mix](../chaos-mix.md) y [contratos de ítems](../contratos-lua-items.md). La [etapa 3](2026-12-17-etapa-3-items-y-guardado.md#orden-y-alcance) prueba consumo y entrega con datos sintéticos. La operación jugable se valida en la etapa 5.

## Entregas

### CM1 · Confirmar el contrato del cliente

- [ ] Registrar en `docs/specs/evidencia/` los saltos, ingredientes, costos, tasa, modificadores, consecuencias de fallar y mensajes de vista previa y ejecución observados para 1.02i. Identificar la fuente de cada valor y qué comprobaciones necesitan el cliente real.
- [ ] Cerrar las decisiones del [spec](../chaos-mix.md#vista-previa-y-confirmación) que afectan la ejecución. Establecer cómo se invalida una vista desactualizada y si el cliente calcula o recibe la tasa. Describir los paquetes en `protocols/webzen-1.02i/game/` y preparar fixtures de esa evidencia antes de generar Rust.

### CM2 · Resolver recetas TOML

**Archivos previstos.** `crates/content/src/chaos_mix.rs`, carga de generación y ajustes de mundo, y `crates/content/tests/chaos_mix.rs`.

- [ ] Probar `resolves_upgrade_chance_by_world_and_target` con dos mundos sobre la misma generación sintética. El objetivo +11 conserva su base del 70 %. Sobre +12, el mundo A propone 65 % y B hereda 55 %. En +13, A elige 0 % y B hereda 40 %. Los valores de prueba son independientes de 1.02i. Ejecutar `cargo test -p content --test chaos_mix --locked` y comprobar el fallo antes del cargador.
- [ ] Resolver recetas y modificadores por mundo. Añadir pruebas para clave ajena al catálogo, destino incompatible, precisión inválida, 0 %, 100 % y recarga rechazada que conserva la receta publicada. Repetir la prueba de `content` con los casos en verde.

### CM3 · Confirmar costo y resultado una sola vez

**Archivos previstos.** Reglas de mezcla en `crates/game`, integración de `mu-world` y API de operaciones en `crates/storage`. Cualquier cambio de esquema requiere una decisión y aprobación previas.

- [ ] Probar con reloj y sorteo controlados un intento válido exitoso, un fallo válido con las pérdidas de su receta y un rechazo por saldo o ingredientes cambiados. Para 55 % usar los valores 5499 y 5500 en el intervalo 0–9999. El primero acierta y el segundo falla. Probar también ambos extremos de probabilidad.
- [ ] Probar pérdida de la respuesta, reintento interno y recarga con un intento aceptado. Exigir el mismo resultado, un solo cobro y una sola aplicación sobre los mismos identificadores de objetos.
- [ ] Conectar la vista previa y la confirmación mediante el perfil validado en CM1. Probar por TCP materiales cambiados o una tasa desactualizada y comprobar que se renueva la vista o se rechaza el intento antes de cobrar. Comparar el resultado y la tasa mostrada en el cliente original.

### CM4 · Ajuste de tasa con MUna

- [ ] Publicar el contrato tipado y su prueba en MUna. Para una base sintética de 55 %, comprobar una propuesta de 60 % durante un evento y 55 % fuera de él. Rechazar un retorno inválido, una referencia de otro mundo y un plazo vencido.
- [ ] Probar el adaptador de `mu-world` con dos mundos. Uno usa la base TOML y el otro su módulo. Exigir que la vista previa y la ejecución usen la misma tasa, que un error preserve Zen y materiales y que una recarga se aplique a intentos nuevos.

## Comprobación de la entrega

La prueba del perfil, las pruebas de Rust, los chequeos de SQLx y el protocolo generado se ejecutan según el PR que cambie cada parte. Al revisar el tramo, usar el esquema de modelos y `desloppify` de [`AGENTS.md`](../../../AGENTS.md#review-checkpoints). Registrar las diferencias deliberadas frente a 1.02i y el estado de la comprobación en Windows.
