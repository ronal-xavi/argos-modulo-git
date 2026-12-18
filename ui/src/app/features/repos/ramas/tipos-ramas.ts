/** Formas que devuelven los comandos de ramas. Iguales a `adapters/git/ramas.rs`. */

export interface Rama {
  nombre: string;
  actual: boolean;
  existeLocal: boolean;
  existeRemota: boolean;
  porSubir: number;
  porBajar: number;
  protegida: boolean;
}

export interface Fusion {
  yaActualizada: boolean;
}

export type VistaRamas = 'local' | 'remota';

export type AccionRama =
  | { tipo: 'fusionar'; rama: string }
  | { tipo: 'eliminar-local'; rama: string }
  | { tipo: 'eliminar-remota'; rama: string };
