import { ChangeDetectionStrategy, Component, computed, inject, input } from '@angular/core';
import { DomSanitizer } from '@angular/platform-browser';
import { ICONOS, NombreIcono } from './iconos';

/** Ícono de la identidad de Argos. Toma el color del texto que lo rodea. */
@Component({
  selector: 'ar-icono',
  template: '',
  host: {
    '[innerHTML]': 'svg()',
    '[style.width.px]': 'tamano()',
    '[style.height.px]': 'tamano()',
  },
  styles: ':host { display: inline-grid; flex: none; place-items: center; line-height: 0; }',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Icono {
  private readonly sanitizer = inject(DomSanitizer);

  readonly nombre = input.required<NombreIcono>();
  readonly tamano = input(14);

  // Las cadenas vienen de ICONOS, un archivo propio y estático: no hay entrada
  // del usuario, por eso se marcan como seguras.
  protected readonly svg = computed(() =>
    this.sanitizer.bypassSecurityTrustHtml(ICONOS[this.nombre()]),
  );
}
