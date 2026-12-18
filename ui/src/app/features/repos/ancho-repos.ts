import {
  DOCUMENT,
  Directive,
  ElementRef,
  Injectable,
  afterRenderEffect,
  inject,
  signal,
} from '@angular/core';
import { PreferenciasService } from '../../core/preferencias/preferencias.service';

export const ANCHO_REPOS = {
  variable: '--repos-ancho-cambios',
  clave: 'repos.anchoCambios',
  porDefecto: 360,
  min: 240,
  max: 640,
} as const;

@Injectable({ providedIn: 'root' })
class AnchoReposEstado {
  private readonly preferencias = inject(PreferenciasService);
  private readonly valor = signal<number | null>(null);
  readonly ancho = this.valor.asReadonly();

  constructor() {
    void this.cargar();
  }

  private async cargar(): Promise<void> {
    const cambios = await this.preferencias.leerEstado<number>(ANCHO_REPOS.clave);
    if (this.valor() !== null) return;
    if (typeof cambios === 'number' && cambios >= ANCHO_REPOS.min && cambios <= ANCHO_REPOS.max) {
      this.valor.set(Math.round(cambios));
      return;
    }
    const historial = await this.preferencias.leerEstado<number>('repos.anchoHistorial');
    if (this.valor() === null && typeof historial === 'number' && Number.isFinite(historial)) {
      this.valor.set(Math.round(Math.min(ANCHO_REPOS.max, Math.max(ANCHO_REPOS.min, historial))));
    }
  }

  guardar(valor: number): void {
    if (valor === this.valor()) return;
    this.valor.set(valor);
    this.preferencias.guardarEstado(ANCHO_REPOS.clave, valor);
  }
}

/** Mantiene el mismo ancho al desmontar y montar cualquiera de las vistas de Repos. */
@Directive({
  selector: '[arAnchoRepos]',
  host: {
    '(pointerup)': 'guardar()',
    '(pointercancel)': 'guardar()',
    '(keyup)': 'guardar()',
    '(dblclick)': 'guardar()',
  },
})
export class AnchoRepos {
  private readonly estado = inject(AnchoReposEstado);
  private readonly raiz = inject(DOCUMENT).documentElement.style;
  private readonly borde = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;

  constructor() {
    afterRenderEffect(() => {
      const ancho = this.estado.ancho();
      if (ancho === null) return;
      this.raiz.setProperty(ANCHO_REPOS.variable, `${ancho}px`);
      this.borde.setAttribute('aria-valuenow', String(ancho));
    });
  }

  protected guardar(): void {
    const anterior = this.raiz.getPropertyValue(ANCHO_REPOS.variable);
    queueMicrotask(() => {
      const ancho = parseFloat(this.raiz.getPropertyValue(ANCHO_REPOS.variable));
      if (!Number.isFinite(ancho)) return;
      if (
        this.estado.ancho() === null &&
        ancho === ANCHO_REPOS.porDefecto &&
        parseFloat(anterior) === ancho
      )
        return;
      this.estado.guardar(ancho);
    });
  }
}
