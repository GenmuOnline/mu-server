# Backlog de generaciones de MU Online

El proyecto tiene dos objetivos a futuro. Un administrador podrá elegir una temporada original de Webzen o armar un mundo propio combinando contenido y sistemas de varias temporadas. Ambos caminos usan el mismo núcleo de juego.

**Punto de partida.** Hoy hay una generación, `season-1`, y un [perfil de protocolo](../protocols/custom-1.02.09/README.md), `custom-1.02.09`. El [repack de referencia](historia-de-las-versiones.md#dónde-está-lo-nuestro) combina un GameServer 1.00.18, un cliente 1.02 y cambios de MyDLL. Su nombre de carpeta no acredita una Season 1 completa de Webzen. [La prueba con clientes reales](evidencia/etapa-2-windows.md) sigue siendo necesaria.

## 1. Temporadas originales de Webzen

**Objetivo.** Poder instalar, por ejemplo, una Season 1 o una Season 2 completa, arrancar con el cliente original de esa edición y jugar con las reglas y el contenido correspondientes. La cobertura buscada va de 0.76 a las ediciones más recientes. Se acredita por versión, región y compilación concreta. Se conserva por separado la configuración del repack.

- [ ] Identificar para cada edición el cliente, los archivos de datos y las fuentes de sus reglas. Documentar qué está comprobado, qué se dedujo y qué sigue pendiente. Registrar las [diferencias deliberadas](../differences.md).
- [ ] Permitir que `mu-login` y `mu-world` seleccionen los [perfiles compatibles](protocolos-por-version.md) para transporte, selección de mundo y juego. La lista debe ofrecer destinos que el cliente pueda usar.
- [ ] Definir las clases, límites, inventario, mapas, ítems, progresión, combate, sistemas y eventos propios de cada edición. Mantener desactivadas las extensiones del repack en la configuración original.
- [ ] Probar cada perfil con mensajes de referencia y su cliente real. Registrar por separado acceso, personajes, juego, persistencia y cobertura de sistemas. Una conexión exitosa acredita solo el acceso.
- [ ] Documentar las conversiones de personajes al cambiar de generación. Ensayarlas sobre una copia y verificar la restauración antes de admitir una migración.

**Primera demostración propuesta.** Levantar mundos de Season 1 y Season 2 con sus clientes originales. Verificar un recorrido de creación, juego, guardado y reingreso en ambos, y una función propia de la segunda edición. Para declarar una edición completa hace falta cubrir además todo el inventario de funciones definido para esa edición.

## 2. Mundos personalizados que combinan temporadas

**Objetivo.** Poder mantener las reglas base de Season 1 y elegir, por ejemplo, ítems de Season 3 y un evento de Season 4 para un solo mundo. El administrador debe poder ver qué requiere cada elección antes de activarla.

- [ ] Separar en la [generación](arquitecturas.md#cómo-se-ve-la-d) el perfil del cliente, los datos, las reglas y los sistemas activos. Cada sistema declara lo que necesita y qué versiones de los demás sistemas admite.
- [ ] Componer catálogos y reglas con claves estables y un orden explícito. Detectar colisiones de identidad, opciones, mapas y representaciones del cliente. Identificar el archivo de origen de cada conflicto.
- [ ] Validar la combinación completa al preparar el mundo. Si falta una capacidad, informar qué contenido la necesita y conservar la configuración vigente ante una recarga fallida.
- [ ] Comprobar la compatibilidad de los objetos guardados en inventarios y baúles compartidos. Rechazar transferencias incompatibles antes de modificar la propiedad. Al retirar una fuente de premios, conservar los ejemplares entregados y sus definiciones.
- [ ] Probar dos mundos con la misma base. Activar y retirar los agregados en uno, comprobar los premios al reconectar y verificar que el otro conserva su comportamiento original.

El [plan de botín de monstruos](planes/botin-de-monstruos.md) define los plazos y los permisos de recogida por generación, perfil de juego y mundo.

| Ejemplo | Qué puede resolver el servidor | Qué hay que comprobar en el cliente |
|---|---|---|
| Una Kris con requisitos y premios distintos | Cálculo, restricciones y entrega | Que pueda representar los valores y muestre los requisitos correctos |
| Un ítem de Season 3 en una base de Season 1 | Definición, atributos, permisos, persistencia y traducción al perfil | Identidad, modelo, icono, opciones y aspecto equipado |
| Un evento de Season 4 en esa misma base | Horarios, acceso, objetivos, estado y premios | Mapas, entidades, mensajes y pantallas que use el evento |

Si el cliente original carece de un recurso o mensaje necesario, se elige un cliente compatible o se diseña una adaptación explícita. Por ejemplo, un evento adaptado puede reutilizar un mapa existente y anunciar su avance con mensajes conocidos. Debe quedar identificado como variante personalizada. El servidor no puede crear por sí solo una pantalla ausente en el cliente.

**Primera demostración propuesta.** Comparar el mismo mundo base en tres configuraciones. La original conserva su comportamiento. La personalizada válida muestra y guarda el ítem y permite completar el evento. La incompatible se rechaza antes de admitir jugadores con un diagnóstico que identifica el requisito faltante.

### Cliente propio con extensiones dentro de una generación

**Caso de uso.** Un mundo mantiene su catálogo, sus reglas y su progreso de Season 1. Un cliente propio de esa misma generación puede mostrar un panel adicional con el estado de un evento. El cliente Webzen sigue recibiendo exactamente los mensajes que conoce. Ambos ven el mismo resultado del evento.

- [ ] Identificar el perfil base y versionar por separado cada extensión. Definir qué mensajes admite, en qué dirección y en qué estado de la conexión. Comprobar que sus códigos y formatos no se confundan con los del perfil base.
- [ ] Diseñar cómo elegir el perfil de conexión antes de enviar un mensaje nuevo. Una entrada dedicada al cliente propio es una opción. En una entrada compartida se debe demostrar que el cliente original puede completar el intercambio normal sin recibir bytes desconocidos. En ausencia de acuerdo se conserva el protocolo base.
- [ ] Habilitar para cada conexión solo las funciones que admitan el mundo y el cliente. El servidor valida cada pedido y conserva la autoridad sobre las reglas, el inventario y los premios. Que el cliente declare una función nunca concede un permiso de juego.
- [ ] Separar mejoras de presentación de cambios al estado compartido. El panel de ejemplo es opcional. Para una mecánica que altera un ítem visible por otros, exigir una representación fiel para todos los participantes o reservar ese mundo a perfiles compatibles. Evitar ocultar atributos que afecten al juego.
- [ ] Probar el cliente original solo, el propio solo y ambos a la vez en el caso del panel. Cubrir extensión ausente, versión desconocida, mensaje fuera de estado y reconexión con otro cliente. Confirmar la misma recompensa una sola vez y comparar los bytes del cliente original con la referencia.

**Decisión de formato propuesta.** La generación selecciona los perfiles admitidos. Dentro de cada perfil, cada mensaje declara longitud, posiciones, ancho, orden de bytes y espacios reservados. Se respetan los huecos del formato existente. En mensajes propios se proponen campos consecutivos por defecto y una declaración explícita de cualquier reserva, incluido qué se escribe y qué se acepta al leer. Un cambio incompatible requiere otra versión del mensaje. Nunca se vuelca una estructura de memoria directamente a la red.

El [estudio de paquetes](paquetes.md) y las definiciones de [Keepalive](../../protocols/custom-1.02.09/game/keepalive.toml) y [EnterWorld](../../protocols/custom-1.02.09/game/enter-world.toml) muestran huecos en posiciones concretas. En OpenMU hay enteros de cuatro bytes que empiezan en [34 para el contador de acceso](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/Network/Packets/ClientToServer/ClientToServerPackets.xml#L96-L132) y en [5 para el precio de tienda](https://github.com/MUnique/OpenMU/blob/9822410f27c748290bd44315a18b5acea1a034ef/src/Network/Packets/ClientToServer/ClientToServerPackets.xml#L315-L332). Una opción global de alineación perdería esa información.

## Alcance común

Los dos objetivos permiten elegir una generación por mundo. Extender el protocolo de una generación no garantiza que clientes de dos temporadas diferentes puedan compartir el mismo mundo. Ese caso exige definir qué pueden ver, equipar e intercambiar. La compatibilidad se demuestra con pruebas por combinación. Una regla de MUna puede elegir premios y condiciones dentro de las capacidades disponibles.
