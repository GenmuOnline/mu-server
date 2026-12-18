# Backlog de generaciones de MU Online

El proyecto tiene dos objetivos a futuro. Un administrador podrá elegir una temporada original de Webzen o armar un mundo propio combinando contenido y sistemas de varias temporadas. Ambos caminos usan el mismo núcleo de juego.

**Punto de partida.** Hoy hay una generación, `season-1`, y un [perfil de protocolo](../protocols/webzen-1.02i/README.md), `webzen-1.02i`. El [repack de referencia](historia-de-las-versiones.md#dónde-está-lo-nuestro) combina un GameServer 1.00.18, un cliente 1.02 y cambios de MyDLL. Su nombre de carpeta no acredita una Season 1 completa de Webzen. [La prueba con clientes reales](evidencia/etapa-2-windows.md) sigue siendo necesaria.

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

| Ejemplo | Qué puede resolver el servidor | Qué hay que comprobar en el cliente |
|---|---|---|
| Una Kris con requisitos y premios distintos | Cálculo, restricciones y entrega | Que pueda representar los valores y muestre los requisitos correctos |
| Un ítem de Season 3 en una base de Season 1 | Definición, atributos, permisos, persistencia y traducción al perfil | Identidad, modelo, icono, opciones y aspecto equipado |
| Un evento de Season 4 en esa misma base | Horarios, acceso, objetivos, estado y premios | Mapas, entidades, mensajes y pantallas que use el evento |

Si el cliente original carece de un recurso o mensaje necesario, se elige un cliente compatible o se diseña una adaptación explícita. Por ejemplo, un evento adaptado puede reutilizar un mapa existente y anunciar su avance con mensajes conocidos. Debe quedar identificado como variante personalizada. El servidor no puede crear por sí solo una pantalla ausente en el cliente.

**Primera demostración propuesta.** Comparar el mismo mundo base en tres configuraciones. La original conserva su comportamiento. La personalizada válida muestra y guarda el ítem y permite completar el evento. La incompatible se rechaza antes de admitir jugadores con un diagnóstico que identifica el requisito faltante.

## Alcance común

Los dos objetivos permiten elegir una generación por mundo. Que dos clientes de capacidades distintas participen a la vez en el mismo mundo exige otra decisión sobre qué pueden ver, equipar e intercambiar. La compatibilidad se demuestra con pruebas por combinación. Una regla de MUna puede elegir premios y condiciones dentro de las capacidades disponibles.
