export const PREFIJOS_RAMA = ['feature', 'bugfix', 'hotfix', 'release', 'chore'] as const;

const REGLA = /^(feature|bugfix|hotfix|release|chore)\/[\p{L}\p{N}_.-]+$/u;

/** Misma regla que `validar_nombre_nuevo` en Rust (que es quien manda). */
export function nombreRamaValido(nombre: string): boolean {
  return REGLA.test(nombre) && !nombre.includes('..') && !nombre.endsWith('.lock');
}

export const AYUDA_NOMBRE_RAMA =
  'Empieza con feature/, bugfix/, hotfix/, release/ o chore/, sin espacios.';
