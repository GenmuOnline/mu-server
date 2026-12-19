# El contrato de resets, probado

2026-12-16. Programa descartable en Rust 1.97.1 con mlua 0.12.3 y Luau. Cada script se ensayó con las cinco clases, con y sin VIP, hasta 1000 resets o su máximo. **No prueba la base ni el juego:** no existen todavía.

## Los buenos: aceptados
| Script | Qué hace | Resultado |
|---|---|---|
| Progresivo | Tres tramos según los resets | Reset 0: nivel 350 y 5 millones. Reset 10: 380 y 25 millones. Reset 50: 400 y 100 millones |
| Borra todo | Vuelve al inicio y da 1.500 × reset | Dark Knight, 28/20/25/10. Dark Lord, 26/20/20/15/25 |
| Borra la mitad | Divide cada atributo por dos. Abajo de 400, solo VIP | 1000/800/601/100 queda en 500/400/300/50 |
| Valores propios | Todos en 50 | 50/50/50/50, y 50 de mando si es Dark Lord |
| El que se acuerda | Intenta cobrar 1, 2, 3… según quién pasó antes | Siempre cobra 1: no puede acordarse |

## Los malos: rechazados
| Qué intenta | Cómo se frena |
|---|---|
| No terminar nunca; lo mismo atajando el error; una búsqueda de texto eterna; llenar la memoria de a poco | Se corta a los 5 ms |
| Un texto de 100 MB | Se corta por memoria |
| Cambiarse el zen; cambiarse un atributo; romper una función de Lua | Solo lectura |
| Abrir un archivo de la máquina | No existe esa función |
| Un campo mal escrito; un ítem sin cantidad; un texto donde va un número; no contestar; no tener las dos funciones | No coincide con el contrato |
| Zen negativo, con decimales, infinito o de más de 2.000 millones | Fuera de rango |
| Un atributo en 70.000 | Pasa los 64.000 |
| Falta un atributo | Tienen que estar todos |
| Error de escritura en Lua; usar algo que no existe | No se carga |
| Falla solo en el reset 37; falla solo con el Dark Lord; el precio pasa el máximo en el reset 200 | Lo encuentra el ensayo al cargar |

## Las dos fallas que encontró
1. A una clase sin mando, el mando le llegaba como un valor vacío que rompía la cuenta al recorrer los atributos. Ahora no aparece.
2. Con un solo motor para todos, el script podía acordarse del jugador anterior y cobrarle distinto al siguiente. Ahora es uno nuevo por reset.

**Tiempos:** 14 a 17 µs reusando el motor, 163 µs con uno nuevo por reset. El ensayo completo, hasta 1,6 s. Una corrida, en la máquina de desarrollo.

## Reglas combinables y continuidad de sesión

El 18 de diciembre de 2026 se ejecutaron con `mlua 0.12.3` y Luau las [reglas del diseño anterior por tablas](../resets.md#diseño-anterior-por-tablas) en un anfitrión aislado. Se probaron cuatro variantes, cinco clases, con y sin VIP y doce contadores previos por combinación. Los contadores fueron 0, 1, 9, 10, 11, 42, 43, 49, 50, 51, 99 y 100. Las 480 evaluaciones de requisitos y resultados de ejemplo pasaron. Ante el tope del ejemplo se comprobó el límite sin aplicar el resultado.

| Variante | Resultado comprobado |
|---|---|
| Precio creciente | Mantiene atributos y puntos libres, regresa al pueblo y el precio crece con el número siguiente. |
| Redistribución | Desde 42 completados propone 64.500 puntos para el número 43. El ejemplo no permite pedir el 44. Con VIP el costo queda en cero. |
| Progresivo y acumulativo | Desde 9, 10, 49 y 50 completados propone respectivamente 300, 500, 500 y 800 puntos adicionales. Desde 10, con 120 disponibles, la suma da 620 y el destino es la celda actual. |
| Atributos personalizados | El fragmento reemplazó `reset.result` en la variante anterior. Redujo 601 a 300 y, solo en el Dark Lord, 301 de mando a 150. |

Se comprobó que las cuatro reglas permiten seguir en el mundo según los valores devueltos o los valores por defecto. Las pruebas se limitaron a evaluar las fórmulas. La validación de una operación real, el cobro único, la persistencia y [la presentación en el cliente](resets-mundos-rapidos.md#qué-puede-refrescar-el-cliente-en-el-juego) siguen pendientes.

## Redistribución configurada en Lua

El 18 de diciembre de 2026 se evaluó la [redistribución con el contrato anterior](../resets.md#redistribución-con-el-contrato-anterior) con Luau mediante `mlua 0.12.3`. Se leyeron las bases de las cinco clases de la [generación de ejemplo](../../../generations/season-1/content/classes.toml). Se comprobó que los valores de inicio correspondieran a las clases, con mando para el Dark Lord. Los personajes de prueba tenían atributos ya repartidos y 0 o 120 puntos libres.

| Fórmula de Lua | Reset 1 | Reset 11 | Reset 100 |
|---|---:|---:|---:|
| `300 * next_reset` | 300 | 3.300 | 30.000 |
| `500 * next_reset` | 500 | 5.500 | 50.000 |

Se ejecutaron 1.000 resultados por fórmula, correspondientes a cinco clases, dos saldos previos y los primeros cien resets. Al cambiar solo el multiplicador en Lua cambió la cantidad de puntos. En ambos casos se verificaron `stats = "reset"`, `points_mode = "replace"`, nivel 1, permanencia en la celda y continuidad en el juego. Se comprobó además el máximo devuelto por la regla para los diez personajes que ya habían completado cien resets en cada variante.

El ensayo comprueba las instrucciones devueltas por Lua y los datos de la generación. La restauración efectiva de los atributos, la escritura del saldo y el reparto posterior en el cliente requieren la [integración en el mundo](../planes/2026-12-18-muna.md#guardado-de-resets-en-varios-mundos).
