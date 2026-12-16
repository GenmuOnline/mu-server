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
