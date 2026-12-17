# Paleta de comandos para la consola

**Estado** · Diseño de la opción B aprobado el 2026-12-17.

El administrador de `mu-login` o `mu-world` debe poder encontrar una orden aunque recuerde solo la acción, ver qué argumentos necesita y completar la línea sin perder de vista el registro. Se conservan las órdenes, su sintaxis y sus efectos. La consola sigue en inglés, como el resto del programa.

## Alternativas

- **A · Consola compacta.** Completar una palabra a la vez ocupa menos renglones. Para encontrar `ban` hay que saber que pertenece a `account`.
- **B · Paleta con ayuda.** Buscar por acción permite encontrar `account ban` escribiendo `ban`. La ayuda contigua muestra el uso y un ejemplo antes de elegir. Ocupa más ancho. Es la opción elegida en la comparación.

## Uso

```text
mu-login ❯ account b
  › account ban      │ account ban <account> [days]
                     │ Ban an account. Omit days to ban until lifted.
                     │ Example  account ban Nora 7
  ↑ ↓  Select     Tab  Complete     Esc  Close     →  account ban
```

- Con la línea vacía, solo Tab abre el catálogo de ese programa. Al escribir, el menú filtra las opciones. Con `account ` aparecen `create`, `show`, `password`, `ban` y `unban`. En `mu-world`, `s` ofrece `status` y `shutdown`.
- Se priorizan las coincidencias exactas, los prefijos y después la búsqueda por acción, descripción o letras en orden. Al buscar en la descripción, gana la coincidencia que empieza antes. Por ejemplo, `lift` ofrece primero `account unban`. Se ignoran las mayúsculas de las órdenes y se respeta el texto de los argumentos.
- Las flechas verticales recorren el menú. Cuando está cerrado recorren el historial. Tab acepta la selección. Al final de la línea, la flecha derecha completa un prefijo de la opción elegida. Con el menú abierto y ancho suficiente, la barra de teclas muestra el destino de →. Al cerrar el menú, `reedline` muestra el sufijo en gris. Esc cierra el menú y conserva el texto.
- Completar una orden nunca la ejecuta. Enter completa un prefijo de orden o de acción, una acción, una corrección de una letra en la familia o una opción elegida con ↑ o ↓. Para las demás búsquedas, Enter envía el texto escrito al intérprete. Por ejemplo, `stop` devuelve un error de orden desconocida. Las coincidencias por descripción o letras en orden se pueden aceptar con Tab. Enter sobre una orden completa conserva su significado habitual. Si falta un argumento, se indica cuál y se conserva la línea para corregirla. Los ejemplos y marcadores nunca se insertan como argumentos.
- `account ban Nora ` indica que los días son opcionales y que omitirlos mantiene el bloqueo hasta levantarlo. `shutdown` advierte que sin segundos apaga de inmediato. Se conservan ambos comportamientos.
- `help` lista las órdenes y sus usos, incluidas las cinco acciones de `account`. Los mensajes de uso siguen el mismo catálogo y orden que `help`. No se añaden alias. La búsqueda de `ban` es una ayuda de edición y la orden válida sigue siendo `account ban`.

## Estilo y compatibilidad

El tema predeterminado es `theme = "jade"` en `[console]`, con `"violet"`, `"amber"` y `"mono"` como alternativas. La selección lleva un marcador visible incluso sin color. Se respeta `NO_COLOR`. En una terminal angosta la ayuda pasa debajo de la lista. Si falta altura se priorizan la línea y la selección. Los ajustes de consola siguen requiriendo reinicio.

Cada programa mantiene su catálogo con la ruta de la orden, argumentos, resumen y ejemplo. El editor compartido de `runtime` usa esos datos para mostrar la ayuda, completar y resaltar. La paleta implementa el menú de `reedline` y aprovecha su editor y su historial. El panel de pantalla completa de la tarea 21 queda separado.

La primera versión solo busca en el catálogo local. No consulta cuentas reales ni propone datos personales. Las entradas de contraseña y código personal siguen aisladas del menú, historial y registro. Se mantienen la salida del registro encima de la línea y el modo de líneas para servicios, pruebas y terminales desactivadas, según [la consola actual](registro.md#la-consola).

## Comprobación

Probar en ambos programas las coincidencias, la navegación, la ayuda, las correcciones en mitad de la línea y el historial. Verificar en una pseudoterminal que elegir una orden no la ejecuta, que el registro conserva la entrada en curso y que el modo sin color, las ventanas pequeñas y la entrada de secretos funcionan. Repetir las pruebas de entrada sin terminal.
