import { ChangeDetectionStrategy, Component, inject } from '@angular/core';
import { PreferenciasService } from './core/preferencias/preferencias.service';
import { Repos } from './features/repos/repos';

/**
 * Raíz del módulo Git: cambios, historial, ramas, stash, PR y pipelines del repo elegido.
 * Los servicios viven en la aplicación del módulo y conservan su estado entre montajes.
 */
@Component({
  selector: 'argos-repos-raiz',
  imports: [Repos],
  template: '<ar-repos />',
  styles: ':host { display: block; height: 100%; min-height: 0; min-width: 0; }',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Modulo {
  constructor() {
    void inject(PreferenciasService).recargar();
  }
}
