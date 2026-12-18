/** Formas que devuelven los comandos de sincronización. Iguales a `adapters/git/remoto.rs`. */

export interface EstadoSync {
  /** `null` si `HEAD` está suelto. */
  rama: string | null;
  hayOrigin: boolean;
  /** `origin/<rama>` existe. */
  publicada: boolean;
  /** Por ejemplo `origin/feature/x`. */
  destino: string | null;
  porSubir: number;
  porBajar: number;
}

export interface ResultadoPull {
  traidos: number;
  estado: EstadoSync;
}
