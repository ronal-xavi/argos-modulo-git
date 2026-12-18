import { ArchivoGit, DiffGit } from './tipos';

/**
 * Lo elegido para el commit en un archivo, en memoria (como `DiffSelection` de
 * GitHub Desktop). Inmutable: cada cambio devuelve un valor nuevo.
 * - `todo` / `nada`: el archivo completo, o nada de él.
 * - `indice`: entra como ya está en el índice (preparado fuera de Argos, en parte).
 * - `lineas`: algunas líneas del diff frente a `HEAD` en su `version`.
 */
export type SeleccionArchivo =
  | { tipo: 'todo' }
  | { tipo: 'nada' }
  | { tipo: 'indice' }
  | { tipo: 'lineas'; version: string; ids: ReadonlySet<number> };

export const TODO: SeleccionArchivo = { tipo: 'todo' };
export const NADA: SeleccionArchivo = { tipo: 'nada' };

/** Selección del commit que recibe Rust (`Seleccion` en `adapters/git/cambios.rs`). */
export interface SeleccionCommit {
  completos: string[];
  indice: string[];
  parciales: { ruta: string; version: string; lineas: number[] }[];
}

/** Lo que ya está en el índice manda al empezar: completo, en parte o nada. */
export function inicialDesdeIndice(partes: {
  pendiente?: ArchivoGit;
  incluido?: ArchivoGit;
}): SeleccionArchivo {
  if (partes.incluido && partes.pendiente) return { tipo: 'indice' };
  return partes.incluido ? TODO : NADA;
}

/** Firma de lo preparado de un archivo: si cambia sin que Argos lo toque, cambió el índice. */
export function firmaIndice(partes: { pendiente?: ArchivoGit; incluido?: ArchivoGit }): string {
  return `${partes.incluido?.estado ?? '-'}${partes.pendiente?.estado ?? '-'}`;
}

/** Ids de las líneas que cambian (agregadas o quitadas) en el diff. */
export function idsDeCambio(diff: DiffGit): number[] {
  return diff.bloques.flatMap((b) => b.lineas.filter((l) => l.tipo !== ' ').map((l) => l.id));
}

/** Líneas elegidas del diff para pintar sus casillas. */
export function lineasElegidas(seleccion: SeleccionArchivo, diff: DiffGit): ReadonlySet<number> {
  switch (seleccion.tipo) {
    case 'todo':
      return new Set(idsDeCambio(diff));
    case 'nada':
      return new Set();
    case 'indice':
      return new Set(diff.preparadas ?? []);
    case 'lineas':
      return seleccion.version === diff.version ? seleccion.ids : new Set();
  }
}

/**
 * Marca o quita `ids` (una línea o un bloque): si ya estaban todas elegidas, se
 * quitan; si no, se agregan. Todas las líneas es `todo`; ninguna, `nada`.
 */
export function alternarLineas(
  seleccion: SeleccionArchivo,
  diff: DiffGit,
  ids: readonly number[],
): SeleccionArchivo {
  const elegidas = new Set(lineasElegidas(seleccion, diff));
  const quitar = ids.every((id) => elegidas.has(id));
  for (const id of ids) {
    if (quitar) elegidas.delete(id);
    else elegidas.add(id);
  }
  const todas = idsDeCambio(diff);
  if (elegidas.size === 0) return NADA;
  if (todas.every((id) => elegidas.has(id))) return TODO;
  return { tipo: 'lineas', version: diff.version, ids: elegidas };
}

/** 0 = nada, 1 = todo, 2 = en parte. */
export function nivel(seleccion: SeleccionArchivo | undefined): 0 | 1 | 2 {
  if (!seleccion || seleccion.tipo === 'nada') return 0;
  return seleccion.tipo === 'todo' ? 1 : 2;
}

/** La selección como la recibe `git_commit`. */
export function paraCommit(seleccion: ReadonlyMap<string, SeleccionArchivo>): SeleccionCommit {
  const salida: SeleccionCommit = { completos: [], indice: [], parciales: [] };
  for (const [ruta, s] of seleccion) {
    if (s.tipo === 'todo') salida.completos.push(ruta);
    else if (s.tipo === 'indice') salida.indice.push(ruta);
    else if (s.tipo === 'lineas') {
      salida.parciales.push({ ruta, version: s.version, lineas: [...s.ids].sort((a, b) => a - b) });
    }
  }
  return salida;
}
