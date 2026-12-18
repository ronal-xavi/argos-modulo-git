/** Una línea de un diff unificado, lista para pintar. */
export interface LineaDiff {
  tipo: 'hunk' | 'add' | 'del' | 'ctx' | 'meta';
  texto: string;
  /** Número de línea en el archivo anterior (`null` en `add`, `hunk` y `meta`). */
  antes: number | null;
  /** Número de línea en el archivo nuevo (`null` en `del`, `hunk` y `meta`). */
  despues: number | null;
}

/** Máximo de líneas que se pintan; el resto se resume en una nota. */
export const MAX_LINEAS_DIFF = 3000;

/** Convierte el texto de `git diff` en líneas con su numeración. Omite la cabecera (`diff --git`, `index`, `---`, `+++`). */
export function analizarDiff(texto: string): { lineas: LineaDiff[]; omitidas: number } {
  const lineas: LineaDiff[] = [];
  let antes = 0;
  let despues = 0;
  let dentro = false;
  let omitidas = 0;
  const crudas = texto.split('\n');
  if (crudas.length && crudas[crudas.length - 1] === '') crudas.pop();
  for (const cruda of crudas) {
    if (cruda.startsWith('@@')) {
      const m = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(cruda);
      antes = m ? Number(m[1]) : 0;
      despues = m ? Number(m[2]) : 0;
      dentro = true;
      push({ tipo: 'hunk', texto: cruda, antes: null, despues: null });
      continue;
    }
    if (!dentro) {
      // Cabecera: solo se conserva lo que explica un renombre o un modo.
      if (
        /^(rename|copy|similarity|new mode|old mode|deleted file mode|new file mode)/.test(cruda)
      ) {
        push({ tipo: 'meta', texto: cruda, antes: null, despues: null });
      }
      continue;
    }
    const marca = cruda[0];
    if (marca === '+')
      push({ tipo: 'add', texto: cruda.slice(1), antes: null, despues: despues++ });
    else if (marca === '-')
      push({ tipo: 'del', texto: cruda.slice(1), antes: antes++, despues: null });
    else if (marca === '\\') push({ tipo: 'meta', texto: cruda, antes: null, despues: null });
    else push({ tipo: 'ctx', texto: cruda.slice(1), antes: antes++, despues: despues++ });
  }
  return { lineas, omitidas };

  function push(l: LineaDiff): void {
    if (lineas.length < MAX_LINEAS_DIFF) lineas.push(l);
    else omitidas++;
  }
}
