import {
  DestroyRef,
  DOCUMENT,
  Directive,
  ElementRef,
  inject,
  input,
  OnInit,
  Renderer2,
} from '@angular/core';
import { PreferenciasService } from '../../../core/preferencias/preferencias.service';

/** Margen libre alrededor del diálogo: nunca toca el borde de la ventana. */
const MARGEN = 16;
/** Paso de las flechas con el foco en el agarre. */
const PASO = 16;
/** Lo que no mueve el diálogo aunque esté en su cabecera. */
const INTERACTIVOS =
  'button, a, input, select, textarea, label, [role="button"], [contenteditable], .agarre-dialogo';

export interface TamanoDialogo {
  ancho: number;
  alto: number;
}

/** Lo que se recuerda de un diálogo: su tamaño y, si se movió, su esquina superior izquierda. */
interface EstadoDialogo extends TamanoDialogo {
  x?: number;
  y?: number;
}

/**
 * Hace que un diálogo se pueda agrandar o achicar desde un agarre en su
 * esquina inferior derecha, igual en todos los módulos.
 *
 * - Al empezar a arrastrar, el diálogo se fija donde está (sin `transform`
 *   ni `margin: auto`), así la esquina sigue al ratón sea cual sea su forma
 *   de centrarse.
 * - Con el foco en el agarre, las flechas cambian ancho y alto; el doble
 *   clic vuelve al tamaño de su CSS.
 * - El tamaño no baja de `min` ni se sale de la ventana, y se recuerda por
 *   diálogo con `PreferenciasService.guardarEstado('dialogo.<clave>')`.
 * - Con `[movible]="true"`, también se mueve arrastrando el elemento marcado
 *   con `data-arrastre` (su cabecera, sin contar sus botones). El doble clic
 *   ahí lo vuelve a centrar y Alt + flechas en el agarre lo mueven. La
 *   posición se recuerda junto con el tamaño.
 *
 * Uso: `<div class="dialogo" arDialogoAjustable="ramas">`. El tamaño por
 * defecto sigue siendo el del CSS del diálogo.
 */
@Directive({
  selector: '[arDialogoAjustable]',
  host: { '[class.dialogo-ajustable]': 'true', '[class.dialogo-movible]': 'movible()' },
})
export class DialogoAjustable implements OnInit {
  private readonly doc = inject(DOCUMENT);
  private readonly el = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly r = inject(Renderer2);
  private readonly preferencias = inject(PreferenciasService);
  private readonly destroy = inject(DestroyRef);

  /** Nombre con el que se recuerda el tamaño (letras, números, `-`). */
  readonly arDialogoAjustable = input.required<string>();
  readonly minAncho = input(420);
  readonly minAlto = input(280);
  /** Se mueve arrastrando su elemento `[data-arrastre]`. */
  readonly movible = input(false);

  private agarre!: HTMLElement;

  ngOnInit(): void {
    this.agarre = this.crearAgarre();
    const alCambiarVentana = () => {
      const el = this.el.nativeElement;
      // Primero vuelve a la ventana; después ajusta el tamaño al espacio que queda.
      if (el.dataset['fijado'])
        this.ubicar(parseFloat(el.style.left) || 0, parseFloat(el.style.top) || 0);
      if (el.style.width) this.aplicar(this.tamanoActual(), false);
    };
    const vista = this.doc.defaultView;
    vista?.addEventListener('resize', alCambiarVentana);
    this.destroy.onDestroy(() => vista?.removeEventListener('resize', alCambiarVentana));
    if (this.movible()) {
      const quitar = [
        this.r.listen(this.el.nativeElement, 'pointerdown', (ev: PointerEvent) =>
          this.empezarMover(ev),
        ),
        this.r.listen(this.el.nativeElement, 'dblclick', (ev: MouseEvent) => this.centrar(ev)),
      ];
      this.destroy.onDestroy(() => quitar.forEach((q) => q()));
    }
    this.cuandoSeAbra(() => this.restaurar());
  }

  /**
   * Un `<dialog>` nativo está en la página aunque esté cerrado: se espera a la
   * primera vez que se abre para no leer preferencias por cada diálogo montado.
   * Los demás diálogos solo existen mientras están abiertos.
   */
  private cuandoSeAbra(hacer: () => void): void {
    const el = this.el.nativeElement;
    if (!(el instanceof HTMLDialogElement) || el.open) {
      hacer();
      return;
    }
    const vigia = new MutationObserver(() => {
      if (!el.open) return;
      vigia.disconnect();
      hacer();
    });
    vigia.observe(el, { attributes: true, attributeFilter: ['open'] });
    this.destroy.onDestroy(() => vigia.disconnect());
  }

  private restaurar(): void {
    void this.preferencias.leerEstado<EstadoDialogo>(this.clave()).then((guardado) => {
      if (!guardado) return;
      if (guardado.ancho > 0 && guardado.alto > 0) this.aplicar(guardado, false);
      if (this.movible() && typeof guardado.x === 'number' && typeof guardado.y === 'number') {
        this.fijarPosicion();
        this.ubicar(guardado.x, guardado.y);
      }
    });
  }

  private clave(): string {
    return `dialogo.${this.arDialogoAjustable()}`;
  }

  private crearAgarre(): HTMLElement {
    const agarre: HTMLElement = this.r.createElement('span');
    this.r.addClass(agarre, 'agarre-dialogo');
    this.r.setAttribute(agarre, 'role', 'separator');
    this.r.setAttribute(agarre, 'tabindex', '0');
    this.r.setAttribute(agarre, 'aria-label', 'Cambiar el tamaño del diálogo');
    this.r.setAttribute(
      agarre,
      'title',
      this.movible()
        ? 'Arrastra para cambiar el tamaño. Doble clic: tamaño original. Alt + flechas: mover'
        : 'Arrastra para cambiar el tamaño. Doble clic: tamaño original',
    );
    this.r.appendChild(this.el.nativeElement, agarre);
    const quitar = [
      this.r.listen(agarre, 'pointerdown', (ev: PointerEvent) => this.empezar(ev)),
      this.r.listen(agarre, 'dblclick', () => this.restablecer()),
      this.r.listen(agarre, 'keydown', (ev: KeyboardEvent) => this.teclado(ev)),
    ];
    this.destroy.onDestroy(() => quitar.forEach((q) => q()));
    return agarre;
  }

  private empezar(ev: PointerEvent): void {
    if (ev.button !== 0) return;
    ev.preventDefault();
    ev.stopPropagation();
    this.fijarPosicion();
    const base = this.tamanoActual();
    const x0 = ev.clientX;
    const y0 = ev.clientY;
    this.agarre.setPointerCapture?.(ev.pointerId);
    this.doc.body.classList.add('rz-xy');
    const mover = (e: PointerEvent) =>
      this.aplicar({ ancho: base.ancho + e.clientX - x0, alto: base.alto + e.clientY - y0 }, false);
    const soltar = () => {
      this.agarre.removeEventListener('pointermove', mover);
      this.doc.body.classList.remove('rz-xy');
      this.aplicar(this.tamanoActual(), true);
    };
    this.agarre.addEventListener('pointermove', mover);
    this.agarre.addEventListener('pointerup', soltar, { once: true });
    this.agarre.addEventListener('pointercancel', soltar, { once: true });
  }

  private teclado(ev: KeyboardEvent): void {
    const pasos: Record<string, [number, number]> = {
      ArrowRight: [PASO, 0],
      ArrowLeft: [-PASO, 0],
      ArrowDown: [0, PASO],
      ArrowUp: [0, -PASO],
    };
    const paso = pasos[ev.key];
    if (!paso) return;
    ev.preventDefault();
    ev.stopPropagation();
    this.fijarPosicion();
    if (ev.altKey && this.movible()) {
      const caja = this.el.nativeElement.getBoundingClientRect();
      this.ubicar(caja.left + paso[0], caja.top + paso[1]);
      this.guardar();
      return;
    }
    const t = this.tamanoActual();
    this.aplicar({ ancho: t.ancho + paso[0], alto: t.alto + paso[1] }, true);
  }

  /** Arrastrar la cabecera (`[data-arrastre]`, sin sus botones) mueve el diálogo. */
  private empezarMover(ev: PointerEvent): void {
    const objetivo = ev.target;
    if (ev.button !== 0 || !(objetivo instanceof Element)) return;
    const asa = objetivo.closest<HTMLElement>('[data-arrastre]');
    if (!asa || !this.el.nativeElement.contains(asa) || objetivo.closest(INTERACTIVOS)) return;
    ev.preventDefault();
    this.fijarPosicion();
    const caja = this.el.nativeElement.getBoundingClientRect();
    const dx = ev.clientX - caja.left;
    const dy = ev.clientY - caja.top;
    asa.setPointerCapture?.(ev.pointerId);
    this.doc.body.classList.add('moviendo-dialogo');
    const mover = (e: PointerEvent) => this.ubicar(e.clientX - dx, e.clientY - dy);
    const soltar = () => {
      asa.removeEventListener('pointermove', mover);
      this.doc.body.classList.remove('moviendo-dialogo');
      this.guardar();
    };
    asa.addEventListener('pointermove', mover);
    asa.addEventListener('pointerup', soltar, { once: true });
    asa.addEventListener('pointercancel', soltar, { once: true });
  }

  /** Doble clic en la cabecera: vuelve al centro, con el tamaño que tenga. */
  private centrar(ev: MouseEvent): void {
    const objetivo = ev.target;
    if (!(objetivo instanceof Element) || objetivo.closest(INTERACTIVOS)) return;
    if (!objetivo.closest('[data-arrastre]')) return;
    const s = this.el.nativeElement.style;
    for (const p of ['left', 'top', 'right', 'bottom', 'margin', 'transform']) s.removeProperty(p);
    delete this.el.nativeElement.dataset['fijado'];
    this.guardar();
  }

  /** Pone la esquina superior izquierda en (x, y) sin que el diálogo salga de la ventana. */
  private ubicar(x: number, y: number): void {
    const el = this.el.nativeElement;
    const vista = this.doc.defaultView;
    const caja = el.getBoundingClientRect();
    const maxX = (vista?.innerWidth ?? 0) - caja.width - MARGEN;
    const maxY = (vista?.innerHeight ?? 0) - caja.height - MARGEN;
    el.style.setProperty('left', `${Math.round(Math.max(MARGEN, Math.min(x, maxX)))}px`);
    el.style.setProperty('top', `${Math.round(Math.max(MARGEN, Math.min(y, maxY)))}px`);
  }

  /**
   * Recuerda el tamaño puesto con el agarre (0 si es el del CSS) y, si el
   * diálogo se mueve y está fijado, su posición.
   */
  private guardar(): void {
    const el = this.el.nativeElement;
    const estado: EstadoDialogo = {
      ancho: parseFloat(el.style.width) || 0,
      alto: parseFloat(el.style.height) || 0,
    };
    if (this.movible() && el.dataset['fijado']) {
      estado.x = parseFloat(el.style.left) || 0;
      estado.y = parseFloat(el.style.top) || 0;
    }
    this.preferencias.guardarEstado(this.clave(), estado);
  }

  /** Vuelve al tamaño y la posición del CSS del diálogo y olvida lo guardado. */
  protected restablecer(): void {
    const s = this.el.nativeElement.style;
    for (const p of [
      'width',
      'height',
      'max-width',
      'max-height',
      'left',
      'top',
      'right',
      'bottom',
      'margin',
      'transform',
    ]) {
      s.removeProperty(p);
    }
    delete this.el.nativeElement.dataset['fijado'];
    this.preferencias.guardarEstado(this.clave(), null);
  }

  /**
   * Deja el diálogo en su sitio actual con `left` y `top` en píxeles. Sin
   * esto, un diálogo centrado con `translate(-50%)` o `margin: auto` crece
   * hacia los dos lados y la esquina se mueve la mitad que el ratón.
   */
  private fijarPosicion(): void {
    const el = this.el.nativeElement;
    if (el.dataset['fijado']) return;
    const caja = el.getBoundingClientRect();
    const s = el.style;
    s.setProperty('margin', '0');
    s.setProperty('transform', 'none');
    s.setProperty('right', 'auto');
    s.setProperty('bottom', 'auto');
    s.setProperty('left', `${Math.round(caja.left)}px`);
    s.setProperty('top', `${Math.round(caja.top)}px`);
    el.dataset['fijado'] = '1';
  }

  private tamanoActual(): TamanoDialogo {
    const caja = this.el.nativeElement.getBoundingClientRect();
    return { ancho: caja.width, alto: caja.height };
  }

  private aplicar(t: TamanoDialogo, guardar: boolean): void {
    const el = this.el.nativeElement;
    const vista = this.doc.defaultView;
    const anchoVentana = vista?.innerWidth ?? 0;
    const altoVentana = vista?.innerHeight ?? 0;
    // Fijado: el espacio llega hasta el borde desde donde está. Centrado por
    // su CSS: crece hacia los dos lados, así que cabe en toda la ventana.
    const caja = el.getBoundingClientRect();
    const fijado = !!el.dataset['fijado'];
    const libreX = fijado
      ? anchoVentana - Math.max(caja.left, 0) - MARGEN
      : anchoVentana - 2 * MARGEN;
    const libreY = fijado ? altoVentana - Math.max(caja.top, 0) - MARGEN : altoVentana - 2 * MARGEN;
    const ancho = Math.round(Math.max(this.minAncho(), Math.min(t.ancho, libreX)));
    const alto = Math.round(Math.max(this.minAlto(), Math.min(t.alto, libreY)));
    const s = el.style;
    s.setProperty('width', `${ancho}px`);
    s.setProperty('height', `${alto}px`);
    // El tope del CSS (por ejemplo `max-height: 90vh`) no debe frenar el agarre.
    s.setProperty('max-width', 'none');
    s.setProperty('max-height', 'none');
    if (guardar) this.guardar();
  }
}
