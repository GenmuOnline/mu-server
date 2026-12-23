# Editor visual de zonas de monstruos

Emanuel pidió el 23 de diciembre de 2026 adelantar el editor visual. Complementa las [tareas 4 y 5](2026-12-22-etapa-4-combate.md#b-monstruos). El editor es una herramienta local separada de la consola del servidor. No abre puertos ni se conecta a una base. La versión revisable de las zonas queda en Git junto con su generación.

## Qué tomamos de cada proyecto

- [OpenMU 45f0e43](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/src/DataModel/Configuration/MonsterSpawnArea.cs#L71-L135) asocia una especie y una cantidad al rectángulo. Permite ajustar vida y demora de reaparición por zona. Su [editor](https://github.com/MUnique/OpenMU/blob/45f0e430021eb65b311e334a52ded8192f9232f1/docs-website/docs/admin-panel/map-editor.md?plain=1#L41-L61) separa editar de guardar.
- [TrinityCore 41e42a9](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/game/Globals/ObjectMgr.cpp#L2156-L2229) y [AzerothCore ff8fb08](https://github.com/azerothcore/azerothcore-wotlk/blob/ff8fb08e16fbf4eb858d8f07cf6082bff80be9a4/src/server/game/Globals/ObjectMgr.cpp#L2319-L2399) identifican la aparición por separado de la plantilla. Distinguen el intervalo configurado del [vencimiento de una instancia](https://github.com/TrinityCore/TrinityCore/blob/41e42a9a5ad63d17bcae82ed60138f0354720aa6/src/server/database/Database/Implementation/CharacterDatabase.cpp#L318-L320).
- En MU una zona admite varios ejemplares. El editor distingue cada zona por clave permanente. La simulación podrá distinguir a cada ejemplar por zona y ordinal, conservando el índice de red y el orden de altas de la etapa 4. La vida actual, el objetivo y los vencimientos pertenecen al mundo. Nunca se exportan como configuración.

## Contrato de edición

Partir de las 18 especies y 26 zonas del repack en Lorencia y Noria, con 516 y 415 plazas. Mantener el orden, los extremos originales aunque estén invertidos, la orientación fija 254 y el sorteo 255. Cada extremo se incluye. Una zona válida tiene al menos una celda de atributo cero. Mostrar cuántas son aptas y permitir superposición. La ubicación individual se sortea en el juego.

En cada bloque de `spawns.toml` se admiten tres campos opcionales. `id` es una clave única de 1 a 64 caracteres de a a z, dígitos o guion bajo. `life` y `respawn_seconds` son enteros positivos de 32 bits sin signo que reemplazan el valor de la especie solo en esa zona. Al borrar un ajuste se hereda de nuevo. Cargar sin esos campos sigue siendo válido. Al importar un archivo antiguo se asignan claves en orden para que la primera exportación las fije. Mover, redimensionar y cambiar especie mantienen la clave. Duplicar o crear genera otra. Los datos incluidos conservan sus valores originales.

## Plan de entrega y comprobación

1. **Compatibilidad.** Probar primero los opcionales, duplicados, límites y herencia en `crates/content/tests/monsters.rs`. Ampliar `crates/content/src/spawns.rs` y `crates/game/src/monster.rs`. Ejecutar las pruebas de ambos crates. El cargador conserva el contrato anterior para catálogos sin claves.
2. **Catálogo.** En `tools/spot-editor` generar un HTML autónomo con Python 3.11 y los datos de la generación. Probar en Node la lectura del subconjunto TOML del importador, la validación de referencias, los extremos invertidos, los IDs y la vuelta de archivo a archivo. Rechazar expresamente sintaxis desconocida para evitar perder datos.
3. **Mapa.** Representar la cuadrícula real de 256 por 256, con zonas seleccionables, zoom y desplazamiento. Dibujar y mover por arrastre. Editar las coordenadas por teclado. Verificar una esquina, la zona invertida de Elite Bull Fighter y dos zonas superpuestas.
4. **Publicación local.** Preparar una versión con validación del conjunto, resumen y descarga de TOML. Cambiar de mapa conserva ediciones. Deshacer y rehacer incluyen importación, creación, duplicado y baja. Un error de lectura deja la versión anterior intacta. Recuperar una versión mediante la importación del archivo anterior. Comprobar que el cargador de Rust acepta el resultado.
5. **Entrega.** Revisar el flujo en escritorio y en pantalla angosta, los errores y las regresiones. Documentar cómo generar, editar, comprobar y volver atrás. Probar las dos orientaciones especiales y que un cambio local no modifica la ficha de otra zona.

## Aplicación al juego

El operador incorpora el archivo exportado a la generación tras revisar la diferencia. Hasta la tarea 5 se puede comprobar la carga y la resolución de ajustes. La creación de instancias y la reaparición efectiva corresponden a las tareas 5 y 9. Para publicar con el mundo en marcha haría falta reconciliar zonas por clave sin revivir muertos, duplicar altas, perder contribuciones ni adelantar vencimientos. Se mantiene la activación al arrancar prevista por el plan. Evaluar PostgreSQL si varios operadores necesitan editar concurrentemente. Mantener una única fuente de datos por generación.

## Decisión posterior de Emanuel · PostgreSQL en esta entrega

Emanuel aprobó ahora la migración y el editor sin tocar Santiago. Esta decisión reemplaza la publicación mediante el archivo y la postergación de PostgreSQL descritas arriba. La instalación persistente usa PostgreSQL 18. El editor autónomo conserva una copia de ejemplo para trabajar sin conexión y permite importar y exportar copias. Al arrancar, el servidor consulta la publicación de su generación. Nunca sustituye una revisión rota por los archivos.

### Contrato de publicación

1. En la migración 10 inicializar la edición 1 de season-1 con los datos originales y claves spot_001 a spot_026. Guardar por revisión las definiciones y zonas en tablas relacionadas, con posición explícita para preservar el orden. La última revisión de cada generación es la vigente. Las generaciones nuevas sin publicación no tienen monstruos. Una revisión de season-1 ausente es un error.
2. Cargar con una sola lectura coherente. Validar atributos, referencias, claves, coordenadas y terreno antes de activar. El mundo consulta PostgreSQL durante el arranque, nunca en el turno de juego. La lectura del catálogo local se conserva solo para conversión, pruebas y la demostración sin conexión.
3. El editor para season-1 trabaja con un borrador local, puede descargarlo y volverlo a abrir. En modo conectado, un proceso del operador con acceso a la base ofrece lectura, historial y publicación. Una confirmación explícita envía definiciones y áreas juntas. Validar de nuevo en Rust contra los mapas instalados. La credencial permanece en el proceso local. No se agrega ningún puerto de administración al servidor del juego.
4. Publicar siempre crea una revisión en una transacción. Exigir que la base de la edición coincida con la última revisión al confirmar. Un escritor atrasado debe recargar. Para volver atrás se carga la versión anterior en el editor y se vuelve a publicar sobre la actual. El historial anterior permanece intacto.
5. Probar con PostgreSQL local aislado el contenido inicial, la ausencia de dependencia de los archivos, los rechazos, el conflicto de dos escritores, el historial y la vuelta atrás. Comparar las 26 áreas con los datos de la conversión. La publicación rige al próximo arranque de cada mundo de la generación. No desplegar ni migrar instalaciones ajenas.

### Otras alternativas contrastadas

[rAthena 1c33058](https://github.com/rathena/rathena/blob/1c3305835acb7387463b9e1395c2b58082bc8a1b/db/re/mob_db.yml#L136-L152) permite describir especies en YAML. [The Forgotten Server 2beaf08](https://github.com/otland/forgottenserver/blob/2beaf08038b49bd4b428bd53a2cffa80279253a9/src/spawn.cpp#L23-L78) lee apariciones en XML. Cambiar de sintaxis mantendría la necesidad de coordinar archivos. Elegimos la base por el historial compartido y la posibilidad de rechazar publicaciones concurrentes. A diferencia de las posiciones fijas de WoW, se conserva el rectángulo por zona propio de MU.
