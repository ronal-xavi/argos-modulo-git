/** Formas que devuelven `git_log`, `git_show` y `git_show_archivo`. Iguales a `adapters/git/historial.rs`. */

export type TipoRef = 'local' | 'remota' | 'etiqueta' | 'head';

export interface RefCommit {
  nombre: string;
  tipo: TipoRef;
  /** La rama sobre la que está `HEAD`. */
  actual: boolean;
}

export interface Commit {
  hash: string;
  abrev: string;
  padres: string[];
  autor: string;
  /** ISO 8601. */
  fecha: string;
  asunto: string;
  refs: RefCommit[];
}

export interface PaginaLog {
  commits: Commit[];
  hayMas: boolean;
}

export type EstadoArchivo = 'M' | 'A' | 'D' | 'R';

export interface ArchivoCommit {
  ruta: string;
  rutaAnterior: string | null;
  estado: EstadoArchivo;
  protegido: boolean;
}

export interface DetalleCommit {
  commit: Commit;
  cuerpo: string;
  archivos: ArchivoCommit[];
}

export interface DiffArchivo {
  ruta: string;
  diff: string;
  binario: boolean;
  truncado: boolean;
}
