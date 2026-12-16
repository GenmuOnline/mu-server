# Registro

Pedido del usuario (2026-12-16): registrar todo, en la consola y en archivos, y que más adelante se pueda mandar a un sistema dedicado como AWS o Grafana. Con las librerías de registro más usadas de Rust.

## Con qué
`tracing` arma los eventos, `tracing-subscriber` decide dónde y cómo se escriben, y `tracing-appender` escribe los archivos desde otro hilo y los rota. Son las de tokio; los números de uso están en [librerias.md](librerias.md).

## Dónde

| Salida | Formato | Cuándo |
|---|---|---|
| Consola, por la salida de errores | Texto, con colores si es una terminal | Siempre |
| Archivos `<programa>.<fecha>.jsonl` | Una línea JSON por evento, un archivo por día (UTC) | Si `[log] directory` está puesto |

La salida estándar queda para lo que contestan las órdenes: `worlds`, `status` y `help`.

**JSON, porque es lo que leen sin traducir** los agentes de Grafana (Alloy, para Loki) y de AWS (CloudWatch). Mandar directo a esos sistemas, con OpenTelemetry, se suma cuando haya uno: no cambia los eventos, agrega una salida.

## Configuración

```toml
[log]
level = "info"          # "error", "warn", "info", "debug" o "trace"
directory = "logs"      # sin esto, solo la consola; relativo a donde arranca el programa
files_kept = 14         # un archivo por día; 0 los guarda todos
```

Cambiar `[log]` pide reinicio, y `reload` lo avisa. Un error que no deja arrancar (un archivo de configuración roto, un puerto ocupado) sale solo por la consola: el registro empieza después.

## Qué se registra

| Nivel | Evento |
|---|---|
| warn | el sistema deja abrir menos archivos que `connections`; `reload` falló y sigue la lista anterior; no se pudo aceptar una conexión |
| info | escucha, en qué dirección y con cuántos mundos; `reload`, con cuántos mundos y qué pide reinicio; se apaga y por qué (`quit` o una señal); terminó |
| debug | cada conexión que se cierra, con el motivo; una conexión rechazada por los límites; el mundo que eligió el cliente y si recibió la dirección |

Los eventos de una conexión llevan la red del cliente, para seguir a uno sin mirar a los demás.

## Qué no se registra
- **La dirección completa de un jugador:** solo su red, `192.0.2.0/24` en IPv4 y los primeros 48 bits en IPv6. La del servidor sí.
- **El contenido de los paquetes.**

## Lo que no frena al servidor
Los archivos los escribe otro hilo. Si se atrasa, guarda hasta 128.000 líneas, el valor de la librería, y las que siguen se pierden antes que demorar a un jugador.
