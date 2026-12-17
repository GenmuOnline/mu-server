# Etapa 2 · Prueba manual en Windows

**Estado pendiente.** Esta guía cubre la [tarea 23](../planes/2026-12-16-etapa-2-entrar-y-caminar.md#tarea-23-con-el-cliente-original). Las [mediciones con clientes automáticos](etapa-2.md) se registran aparte. El operador de Windows controla los clientes y cualquier cambio de `ConnectIp`.

## Preparar el laboratorio

Usá una copia de trabajo limpia, Docker Desktop con contenedores Linux, PowerShell y una red privada. Usá dos clientes 1.02i autorizados, MuRet compilado con `-DMU_XOR_REMAP=OFF` y cuentas descartables. El ejemplo supone que todos corren en la misma PC. Si hay dos equipos, usá la IPv4 privada del host de Docker en los dos destinos y permití TCP 44405 y 55901 solo desde esos equipos. Dejá PostgreSQL local. Los tres puertos del ejemplo deben estar libres.

1. Anotá el commit del servidor, las versiones de los clientes, la fecha, el idioma y la distribución del teclado. Cerrá los clientes. Guardá una copia de la configuración original de cada uno y registrá el valor anterior de `ConnectIp` en privado. Si el ajuste está en un archivo, guardá también el resultado de `Get-FileHash -Algorithm SHA256` de ese archivo. Si no podés restaurarlo con certeza, detené la prueba.
2. Solo en las copias de laboratorio, apuntá `ConnectIp` a la PC de Docker. El puerto de entrada de `mu-login` es 44405. El campo `world.host` es la dirección que recibe el jugador después de elegir el mundo. El puerto de `mu-world` es 55901. Si se ve la lista y falla la elección, comprobá ese segundo destino.
3. Desde la raíz de la copia limpia, prepará el proyecto de prueba. Usá una ventana nueva y mantenela abierta durante toda la prueba. Si ya existe un proyecto o volumen con el prefijo `muetapa2`, usá otro nombre exclusivo en todos los comandos.

```powershell
git rev-parse HEAD
docker compose version
docker compose ls --all
docker volume ls --filter name=muetapa2
if ((Test-Path .env) -or (Test-Path config/mu-login.toml) -or (Test-Path config/mu-world.toml)) {
    throw "Usá una copia limpia para preservar la configuración existente"
}
$env:POSTGRES_PASSWORD = [guid]::NewGuid().ToString('N')
Copy-Item config/mu-login.example.toml config/mu-login.toml
Copy-Item config/mu-world.example.toml config/mu-world.toml
```

En `config/mu-world.toml`, poné `host = "127.0.0.1"` en `[world]` para una sola PC. Conservá `listen` de ambos ejemplos, la generación `season-1`, `version = "10209"`, el serial del ejemplo y `text_encoding = "windows-1252"`. Para MuRet, poné `obfuscation = false` en `[client]` **en los dos archivos**. El cifrado de ingreso sigue activo.

```powershell
docker compose -p muetapa2 up -d --build --wait
docker compose -p muetapa2 ps
docker compose -p muetapa2 logs --tail 30 mu-login mu-world
docker compose -p muetapa2 attach mu-login
```

En la consola de `mu-login` ejecutá las órdenes de abajo. Respondé a cada pedido privado con una contraseña de prueba de 1 a 10 caracteres ASCII sin espacios y un código personal de siete dígitos. Omití ambos en las notas. La tercera cuenta sirve para probar errores sin perder los dos personajes principales.

```text
account create LabUno
account create LabDos
account create LabAvisos
account show LabUno
worlds
```

Separá la consola con **Ctrl+P y después Ctrl+Q**. Usá `docker compose -p muetapa2 attach mu-world` para ver `status`, `players` o `panel`. En el panel, Esc o `q` vuelve a la consola. Ctrl+C solicita el apagado. Al cambiar un TOML, reiniciá el servicio afectado. Esperá a que `worlds` vuelva a mostrar el mundo abierto antes de entrar.

## Recorrido principal

- [ ] **MuRet sin capa.** Ingresá con LabAvisos, creá un personaje básico con un nombre ASCII único, entrá y caminá. Anotá si se ve la lista de personajes, aparece el mapa y se actualiza la posición. Salí de forma normal y cerrá MuRet.
- [ ] **Volver a la configuración original del protocolo.** Poné `obfuscation = true` en ambos TOML. Ejecutá `docker compose -p muetapa2 restart mu-login mu-world`. Verificá la lista y el estado de registro.
- [ ] **Dos clientes 1.02i.** Con LabUno y LabDos creá un mago y un caballero básicos con nombres nuevos. Entrá con ambos en Lorencia. Contrastá `players` y lo que se ve en cada pantalla. A camina mientras B se queda quieto. Invertí los papeles y después caminá con los dos. Anotá por separado la aparición, el rumbo, la llegada y la desaparición al salir de vista.
- [ ] **Reconexión.** Acercalos fuera de la zona segura. Anotá las coordenadas de A y la hora del corte. Interrumpí únicamente la conexión de A sin usar la salida del juego. Si comparten PC, cerrá solo el proceso del cliente de prueba A de forma abrupta y anotá que fue un corte de proceso. Reconectá A y elegí el mismo personaje antes de 60 s. Comprobá la posición y si B vio desaparecer a A. En zona segura el ejemplo da solo 10 s.
- [ ] **Cuenta duplicada.** Mantené a A conectado y respondiendo. Salí normalmente con B y desde ese cliente intentá ingresar con la cuenta de A. Registrá qué ve cada uno y si A sigue pudiendo caminar. Recuperá el segundo personaje con su propia cuenta.

## Avisos y teclado

Registrá el texto literal y qué cliente lo mostró. Si la interfaz impide hacer el pedido, anotá el punto exacto. Un bloqueo local no confirma la respuesta del servidor. Hacé un intento por caso y restablecé el estado indicado.

| Caso | Cómo prepararlo y volver | Texto observado y resultado |
|---|---|---|
| Contraseña incorrecta | Un intento equivocado con LabAvisos. Después ingresá correctamente. | Pendiente |
| Cuenta bloqueada | Con la cuenta afuera, ejecutá `account ban LabAvisos` en `mu-login`, probá ingresar y ejecutá `account unban LabAvisos`. | Pendiente |
| Mundo lleno | Con los dos afuera, poné `max_players = 1`, reiniciá `mu-world` y entrá con A. Actualizá la lista en B e intentá entrar. Restaurá 1000 y reiniciá el mundo. | Pendiente |
| Base detenida | Llegá al formulario de ingreso, ejecutá `docker compose -p muetapa2 stop postgres` e intentá ingresar enseguida. Ejecutá `docker compose -p muetapa2 up -d --wait postgres`, esperá el registro y reintentá. | Pendiente |
| Nombre tomado | Con una plaza libre en LabAvisos, pedí el nombre de A. | Pendiente |
| Código personal equivocado | Pedí borrar un personaje descartable de LabAvisos con un código incorrecto. Actualizá la lista y comprobá que sigue ahí. | Pendiente |
| Sexto personaje | Completá los cinco lugares de LabAvisos y buscá crear otro. Anotá también si el botón queda deshabilitado. | Pendiente |

Antes de llenar las plazas, probá escribir **José** y **Ñandú** con el teclado. Anotá las letras visibles, si sale el pedido y la respuesta. Si disponés de un depurador en el servidor de laboratorio, detenelo en `CharacterService::create` al recibir el pedido y leé únicamente los diez bytes del campo `name` del [paquete lógico de creación](../../../protocols/webzen-1.02i/game/create-character.toml), posiciones 4 a 13 desde cero. Hacelo en una ejecución de depuración separada si hace falta. Los bytes de red ofuscados no representan directamente ese campo. Si solo viste la pantalla, dejá los bytes como «sin medir». La [generación de ejemplo](../../../generations/season-1/content/characters.toml) acepta de 3 a 10 letras ASCII o dígitos. Distinguí el rechazo por patrón de un cambio de codificación.

Para probar la tecla **ñ** en el campo de contraseña, escribí en el cliente un intento descartable que la incluya. La consola de cuentas admite ASCII, así que esto permite comprobar qué deja escribir el cliente y qué aviso da. Nunca registres la contraseña, sus bytes, el código personal ni una captura de ingreso. Dejá cualquier decisión de compatibilidad para [la evaluación del texto](../codificacion-del-texto.md).

## Apagado, caída y restauración

1. Con ambos jugadores adentro, ejecutá `shutdown 30` en la consola de `mu-world`. Anotá los segundos de los avisos inicial y finales en ambos clientes. Comprobá en `worlds` que el mundo figura cerrado durante la cuenta. La lista se actualiza cada 5 s. Compose reinicia el proceso al terminar. Esperá a que se registre y volvé a entrar con ambos.
2. Para probar la caída, confirmá en `docker compose -p muetapa2 ps` que se trata del mundo de laboratorio. Esperá al menos 10 s desde el arranque. En PowerShell ejecutá lo siguiente.

```powershell
$worldId = docker compose -p muetapa2 ps -q mu-world
if (-not $worldId) { throw "Falta el mundo de prueba" }
docker inspect --format '{{.RestartCount}} {{.State.Status}}' $worldId
docker kill --signal KILL $worldId
Start-Sleep -Seconds 5
docker inspect --format '{{.RestartCount}} {{.State.Status}}' $worldId
docker compose -p muetapa2 logs --tail 30 mu-world
```

3. Registrá si subió el contador de reinicios. Si Docker trata el corte como parada manual y queda detenido, anotá el resultado y recuperá el servicio con `docker compose -p muetapa2 up -d mu-world`. Un arranque manual deja pendiente la comprobación automática. El dueño nuevo puede esperar hasta 30 s a que caduque el registro anterior. Volvé a ingresar con las dos cuentas. Comprobá que una sesión vieja no bloquee a ninguna. El guardado periódico de la posición está previsto para la etapa 3.
4. Incluso si falló una prueba, cerrá ambos clientes y restaurá la configuración original de cada uno. Verificá `ConnectIp` contra la anotación privada y, si copiaste un archivo completo, compará la huella SHA-256. Cerrá el laboratorio con `docker compose -p muetapa2 down`. El volumen de prueba queda conservado. Mantené la misma variable de entorno si vas a repetir contra ese volumen.

| Dato para devolver | Registro |
|---|---|
| Fecha, commit, versiones, idioma y teclado | Pendiente |
| MuRet sin capa y dos originales con capa | Pendiente |
| A ve a B y B ve a A, dirección y posición | Pendiente |
| Corte, segundos transcurridos, posición y cuenta duplicada | Pendiente |
| José y Ñandú, campo de nombre y respuesta | Pendiente |
| Intento con ñ, únicamente aceptación del teclado y aviso | Pendiente |
| Cuenta regresiva y mundo cerrado en la lista | Pendiente |
| Reinicios antes y después, reingresos de A y B | Pendiente |
| Configuración de ambas copias restaurada y comprobada | Pendiente |

Compartí solo resultados de prueba sin direcciones reales, secretos, binarios ni datos de jugadores. Esta etapa queda abierta hasta registrar los resultados manuales.
