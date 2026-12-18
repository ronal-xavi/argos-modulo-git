export type MarcaGit = 'M' | 'A' | 'D' | 'R' | '?' | 'U';

export interface ArchivoGit {
  ruta: string;
  estado: MarcaGit;
  staged: boolean;
  protegido: boolean;
  /** Líneas agregadas y quitadas. Faltan en binarios, protegidos y conflictos. */
  agregadas?: number;
  quitadas?: number;
}

export interface EstadoGit {
  rama: string | null;
  ahead: number;
  behind: number;
  archivos: ArchivoGit[];
  /** `user.name` de Git del repo; falta si no está configurado. */
  usuario?: string;
}

export interface Cifras {
  agregadas: number;
  quitadas: number;
}

/** Suma las cifras de las partes de un archivo; sin ninguna cifra, `null`. */
export function sumarCifras(partes: (ArchivoGit | undefined)[]): Cifras | null {
  const conCifras = partes.filter(
    (p): p is ArchivoGit & Cifras => p?.agregadas !== undefined && p.quitadas !== undefined,
  );
  if (!conCifras.length) return null;
  return {
    agregadas: conCifras.reduce((total, p) => total + p.agregadas, 0),
    quitadas: conCifras.reduce((total, p) => total + p.quitadas, 0),
  };
}

/** Inicial del usuario de Git para el avatar; sin nombre, sin inicial. */
export function inicial(nombre: string | undefined): string {
  const letra = [...(nombre ?? '').trim()][0] ?? '';
  return letra.toLocaleUpperCase('es');
}

export interface LineaDiff {
  id: number;
  tipo: ' ' | '+' | '-';
  texto: string;
  anterior: number | null;
  nueva: number | null;
  sin_salto: boolean;
}

export interface BloqueDiff {
  titulo: string;
  lineas: LineaDiff[];
}

/** Diff de un archivo frente a `HEAD` (no cambia al marcar líneas). */
export interface DiffGit {
  aviso: string | null;
  version: string;
  bloques: BloqueDiff[];
  /** Ids de las líneas que ya están en el índice, si el archivo está preparado en parte. */
  preparadas?: number[];
}

export interface ValidacionCommit {
  rama_protegida: boolean;
  /** El mensaje es libre: solo no puede estar vacío. */
  mensaje_valido: boolean;
}

export interface SalidaCommit {
  salida: string;
  archivos_modificados: boolean;
}
