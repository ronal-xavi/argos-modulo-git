/** Un trozo de una línea con su clase de color (`tk-k`, `tk-s`...); sin color, `clase` vacía. */
export interface TokenLinea {
  texto: string;
  clase: string;
}

/** Una línea sin color, para pintar mientras llega el resaltado (o si no llega). */
export function plano(texto: string): TokenLinea[] {
  return [{ texto, clase: '' }];
}

/** Colorea un texto entero y lo devuelve partido por líneas (`resaltarLineas` del editor). */
export type Resaltador = (texto: string, ruta: string, modo?: 'diff') => TokenLinea[][];

/**
 * Una fila de un diff para resaltar. `bloque` es la cabecera `@@` (separa bloques);
 * `otra` es una nota (`\ No newline...`, renombres) que no se colorea.
 */
export interface FilaResaltable {
  tipo: 'ctx' | 'add' | 'del' | 'bloque' | 'otra';
  texto: string;
}

/** Con más filas que esto, el diff se muestra sin color. */
export const MAX_LINEAS_RESALTADO = 5000;
/** Con una línea más larga que esto, el diff se muestra sin color. */
export const MAX_CARACTERES_RESALTADO = 2000;

/**
 * Colores de cada fila de un diff, en el mismo orden (`null` = sin color).
 *
 * Resaltar línea por línea rompe los comentarios de bloque y los textos de
 * varias líneas, así que cada bloque `@@` se resalta entero dos veces: el lado
 * viejo (contexto y quitadas) y el lado nuevo (contexto y agregadas). Cada fila
 * toma sus colores del lado al que pertenece.
 */
export function resaltarDiff(
  filas: readonly FilaResaltable[],
  ruta: string,
  resaltar: Resaltador,
): (TokenLinea[] | null)[] {
  const salida: (TokenLinea[] | null)[] = filas.map(() => null);
  if (
    filas.length > MAX_LINEAS_RESALTADO ||
    filas.some((f) => f.texto.length > MAX_CARACTERES_RESALTADO)
  ) {
    return salida;
  }
  let inicio = 0;
  while (inicio < filas.length) {
    let fin = inicio;
    while (fin < filas.length && filas[fin].tipo !== 'bloque') fin++;
    resaltarBloque(inicio, fin);
    inicio = fin + 1;
  }
  return salida;

  function resaltarBloque(desde: number, hasta: number): void {
    const viejo: number[] = [];
    const nuevo: number[] = [];
    for (let i = desde; i < hasta; i++) {
      const tipo = filas[i].tipo;
      if (tipo === 'ctx' || tipo === 'del') viejo.push(i);
      if (tipo === 'ctx' || tipo === 'add') nuevo.push(i);
    }
    // El contexto toma los colores del lado nuevo; las quitadas, los del viejo.
    lado(viejo, (i) => filas[i].tipo === 'del');
    lado(nuevo, () => true);
  }

  function lado(indices: number[], toma: (i: number) => boolean): void {
    if (!indices.length) return;
    const lineas = resaltar(indices.map((i) => filas[i].texto).join('\n'), ruta, 'diff');
    indices.forEach((i, n) => {
      if (toma(i)) salida[i] = lineas[n] ?? null;
    });
  }
}
