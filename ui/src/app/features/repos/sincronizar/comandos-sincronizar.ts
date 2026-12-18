import { Comando } from '../../../core/comandos/comando';

export interface AccionesSincronizar {
  fetch: () => void;
  pull: () => void;
  push: () => void;
}

/** Comandos de la paleta para sincronizar. Aplican cuando hay un repositorio seleccionado. */
export function comandosSincronizar(
  acciones: AccionesSincronizar,
  hayRepo: () => boolean,
): Comando[] {
  return [
    { id: 'git.fetch', nombre: 'Git: Fetch', cuando: hayRepo, ejecutar: acciones.fetch },
    { id: 'git.pull', nombre: 'Git: Pull', cuando: hayRepo, ejecutar: acciones.pull },
    { id: 'git.push', nombre: 'Git: Push', cuando: hayRepo, ejecutar: acciones.push },
  ];
}
