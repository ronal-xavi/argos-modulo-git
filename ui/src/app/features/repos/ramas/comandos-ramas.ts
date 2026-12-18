import { Comando } from '../../../core/comandos/comando';
import { RamasService } from './ramas.service';

/** Comandos de la paleta para ramas. Aplican cuando hay un repositorio seleccionado. */
export function comandosRamas(servicio: RamasService, hayRepo: () => boolean): Comando[] {
  return [
    {
      id: 'git.ramas',
      nombre: 'Git: Ramas',
      cuando: hayRepo,
      ejecutar: () => servicio.abrir(false),
    },
    {
      id: 'git.cambiar-rama',
      nombre: 'Git: Cambiar de rama',
      cuando: hayRepo,
      ejecutar: () => servicio.abrir(false),
    },
    {
      id: 'git.nueva-rama',
      nombre: 'Git: Nueva rama',
      cuando: hayRepo,
      ejecutar: () => servicio.abrir(true),
    },
  ];
}
