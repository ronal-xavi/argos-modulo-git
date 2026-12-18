import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import { Icono } from '../../../shared/ui/icono/icono';
import { NombreIcono } from '../../../shared/ui/icono/iconos';

export type EstadoPipeline =
  | 'correcta'
  | 'fallida'
  | 'enCurso'
  | 'pendiente'
  | 'omitida'
  | 'cancelada'
  | 'parcial'
  | 'desconocida';

export const NOMBRES_ESTADO: Record<EstadoPipeline, string> = {
  correcta: 'Correcta',
  fallida: 'Fallida',
  enCurso: 'En curso',
  pendiente: 'Pendiente',
  omitida: 'Omitida',
  cancelada: 'Cancelada',
  parcial: 'Con avisos',
  desconocida: 'Sin estado',
};

/** El trazo dentro del círculo; sin trazo queda el círculo solo (o el giro de «en curso»). */
const GLIFOS: Record<EstadoPipeline, NombreIcono | null> = {
  correcta: 'check',
  fallida: 'x',
  enCurso: null,
  pendiente: null,
  omitida: 'chevR',
  cancelada: 'mx',
  parcial: 'check',
  desconocida: null,
};

/**
 * El estado de una ejecución, etapa o tarea como en Azure DevOps: un círculo
 * de color con su trazo (verde con visto, rojo con equis, gris con flecha si
 * se omitió) y un anillo que gira mientras corre.
 */
@Component({
  selector: 'ar-estado-pipeline',
  imports: [Icono],
  template: `@if (glifo(); as nombre) {
    <ar-icono [nombre]="nombre" [tamano]="tamano() - 6" />
  }`,
  host: {
    role: 'img',
    '[attr.aria-label]': 'nombre()',
    '[attr.data-estado]': 'estado()',
    '[style.--tamano.px]': 'tamano()',
  },
  styles: `
    :host {
      display: inline-grid;
      flex: none;
      place-items: center;
      box-sizing: border-box;
      width: var(--tamano);
      height: var(--tamano);
      border-radius: 50%;
      background: var(--muted);
      color: var(--win);
    }

    /* Dentro de un círculo chico, el trazo normal se vería hilo. */
    :host ::ng-deep svg {
      stroke-width: 3.2;
    }

    :host([data-estado='correcta']) {
      background: var(--ok);
    }

    :host([data-estado='fallida']) {
      background: var(--bad);
    }

    :host([data-estado='parcial']) {
      background: var(--warn);
    }

    :host([data-estado='omitida']),
    :host([data-estado='pendiente']),
    :host([data-estado='desconocida']) {
      border: 1.5px solid var(--muted);
      background: transparent;
      color: var(--muted);
    }

    :host([data-estado='desconocida']) {
      border-style: dashed;
    }

    :host([data-estado='enCurso']) {
      border: 2px solid color-mix(in srgb, var(--info) 28%, transparent);
      border-top-color: var(--info);
      background: transparent;
      animation: girar 0.9s linear infinite;
    }

    @keyframes girar {
      to {
        rotate: 360deg;
      }
    }

    @media (prefers-reduced-motion: reduce) {
      :host([data-estado='enCurso']) {
        animation: none;
      }
    }
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class EstadoPipelineIcono {
  readonly estado = input.required<EstadoPipeline>();
  readonly tamano = input(16);

  protected readonly nombre = computed(() => NOMBRES_ESTADO[this.estado()]);
  protected readonly glifo = computed(() => GLIFOS[this.estado()]);
}
