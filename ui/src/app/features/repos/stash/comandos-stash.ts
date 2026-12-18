import { Comando } from '../../../core/comandos/comando';
import { StashService } from './stash.service';

/** Comandos de la paleta del lote I. Aplican cuando hay un repositorio seleccionado. */
export function comandosStash(servicio: StashService, hayRepo: () => boolean): Comando[] {
  return [
    {
      id: 'git.stash',
      nombre: 'Git: Ver stashes guardados',
      cuando: hayRepo,
      ejecutar: () => servicio.abrir('guardados'),
    },
    {
      id: 'git.stash-guardar',
      nombre: 'Git: Guardar cambios en stash',
      cuando: hayRepo,
      ejecutar: () => servicio.abrir('guardar'),
    },
    {
      id: 'git.descartar',
      nombre: 'Git: Descartar cambios',
      cuando: hayRepo,
      ejecutar: () => servicio.abrir('descartar'),
    },
  ];
}
