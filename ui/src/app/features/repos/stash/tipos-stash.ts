/** Un archivo dentro de un stash. Igual a `ArchivoDeStash` en `application/stash.rs`. */
export interface ArchivoStash {
  ruta: string;
  /** `M`, `A`, `D` o `T`. Los archivos nuevos sin seguimiento llegan como `A`. */
  estado: string;
  noSeguido: boolean;
  protegido: boolean;
  /** Líneas agregadas y quitadas. Faltan en binarios y protegidos. */
  agregadas?: number;
  quitadas?: number;
}

/** Un stash guardado. Igual a `Stash` en `application/stash.rs`. */
export interface StashGuardado {
  indice: number;
  referencia: string;
  nombre: string;
  rama: string | null;
  /** ISO 8601. */
  fecha: string;
  archivos: ArchivoStash[];
}

export interface DiffStash {
  ruta: string;
  texto: string;
  truncado: boolean;
}

export interface ResultadoDescarte {
  restaurados: number;
  aPapelera: number;
  omitidos: string[];
}

/** Respuesta de `git_estado` (contrato del lote G). */
export interface EstadoGit {
  rama: string | null;
  ahead: number;
  behind: number;
  archivos: ArchivoCambiado[];
}

export interface ArchivoCambiado {
  ruta: string;
  estado: 'M' | 'A' | 'D' | 'R' | '?' | 'U';
  staged: boolean;
  protegido: boolean;
  /** Líneas agregadas y quitadas (`numstat`). Faltan en binarios, protegidos y conflictos. */
  agregadas?: number;
  quitadas?: number;
}

/** `descartar` abre un diálogo propio, sin pestañas, como en la maqueta. */
export type PestanaStash = 'guardar' | 'guardados' | 'descartar';

/** Fecha corta y legible para la lista de stashes. */
export function fechaCorta(iso: string, ahora: Date = new Date()): string {
  const fecha = new Date(iso);
  if (Number.isNaN(fecha.getTime())) return '';
  const minutos = Math.floor((ahora.getTime() - fecha.getTime()) / 60_000);
  if (minutos < 1) return 'ahora';
  if (minutos < 60) return `hace ${minutos} min`;
  const horas = Math.floor(minutos / 60);
  if (horas < 24) return `hace ${horas} h`;
  const dias = Math.floor(horas / 24);
  if (dias < 30) return `hace ${dias} ${dias === 1 ? 'día' : 'días'}`;
  return fecha.toLocaleDateString('es');
}

export function textoArchivos(n: number): string {
  return `${n} ${n === 1 ? 'archivo' : 'archivos'}`;
}

export type TipoLinea = 'add' | 'del' | 'hunk' | 'meta' | 'ctx';

/** Clasifica cada línea de un diff para pintarla. */
export function lineasDeDiff(texto: string): { tipo: TipoLinea; texto: string }[] {
  if (!texto) return [];
  const lineas = texto.replace(/\n$/, '').split('\n');
  let enCuerpo = false;
  return lineas.map((l) => {
    if (l.startsWith('@@')) {
      enCuerpo = true;
      return { tipo: 'hunk' as const, texto: l };
    }
    if (!enCuerpo) return { tipo: 'meta' as const, texto: l };
    if (l.startsWith('+')) return { tipo: 'add' as const, texto: l };
    if (l.startsWith('-')) return { tipo: 'del' as const, texto: l };
    return { tipo: 'ctx' as const, texto: l };
  });
}
