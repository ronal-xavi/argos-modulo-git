import { DOCUMENT, Directive, ElementRef, inject, input, OnInit } from '@angular/core';

const CLAVE = 'argos.paneles';

/**
 * Convierte un elemento en el borde arrastrable de un panel. El tamaño se
 * guarda en una variable CSS de :root (por ejemplo `--ancho-arbol`), que el
 * panel usa en su `width` o `height`.
 *
 * - Arrastrar cambia el tamaño; doble clic lo restablece.
 * - Con el foco, las flechas lo ajustan de 16 en 16 px.
 * - El tamaño se recuerda entre sesiones.
 */
@Directive({
  selector: '[arRedimensionar]',
  host: {
    role: 'separator',
    tabindex: '0',
    '[attr.aria-orientation]': "eje() === 'x' ? 'vertical' : 'horizontal'",
    '[class.rz]': 'true',
    '[class.x]': "eje() === 'x'",
    '[class.y]': "eje() === 'y'",
    '(pointerdown)': 'empezar($event)',
    '(dblclick)': 'restablecer()',
    '(keydown)': 'teclado($event)',
  },
})
export class Redimensionar implements OnInit {
  private readonly doc = inject(DOCUMENT);
  private readonly el = inject<ElementRef<HTMLElement>>(ElementRef);

  /** Variable CSS que guarda el tamaño, en píxeles. */
  readonly arRedimensionar = input.required<string>();
  readonly eje = input<'x' | 'y'>('x');
  readonly automatico = input(false);
  readonly porDefecto = input.required<number>();
  readonly min = input(120);
  readonly max = input(900);
  /** Para paneles que crecen hacia arriba o hacia la izquierda. */
  readonly invertir = input(false);
  /** Al salir del ancho automático, arranca desde el tamaño que se ve en pantalla. */
  readonly desdePanel = input(false);
  /** Porcentaje local del contenedor. El CSS determina el tamaño inicial. */
  readonly porcentaje = input(false);

  ngOnInit(): void {
    if (this.porcentaje()) return this.restablecer();
    const guardado = leer()[this.arRedimensionar()];
    if (guardado === undefined && this.automatico()) return;
    this.aplicar(guardado ?? this.porDefecto(), false);
  }

  protected empezar(ev: PointerEvent): void {
    if (ev.button !== 0) return;
    ev.preventDefault();
    const inicio = this.eje() === 'x' ? ev.clientX : ev.clientY;
    const base = this.inicioAjuste();
    const signo = this.invertir() ? -1 : 1;
    const asa = this.el.nativeElement;
    const contenedor = asa.parentElement;
    const dimension = this.eje() === 'x' ? contenedor?.clientWidth : contenedor?.clientHeight;
    const escala = this.porcentaje() && dimension ? 100 / dimension : 1;
    asa.setPointerCapture(ev.pointerId);
    asa.classList.add('on');
    this.doc.body.classList.add(this.eje() === 'x' ? 'rz-x' : 'rz-y');
    const mover = (e: PointerEvent) => {
      const pos = this.eje() === 'x' ? e.clientX : e.clientY;
      this.aplicar(base + signo * (pos - inicio) * escala, false);
    };
    const soltar = () => {
      asa.removeEventListener('pointermove', mover);
      asa.classList.remove('on');
      this.doc.body.classList.remove('rz-x', 'rz-y');
      if (!this.porcentaje()) this.aplicar(this.actual(), true);
    };
    asa.addEventListener('pointermove', mover);
    asa.addEventListener('pointerup', soltar, { once: true });
    asa.addEventListener('pointercancel', soltar, { once: true });
  }

  protected restablecer(): void {
    if (this.porcentaje()) {
      this.destino().style.removeProperty(this.arRedimensionar());
      this.el.nativeElement.removeAttribute('aria-valuenow');
      return;
    }
    this.aplicar(this.porDefecto(), true);
    if (this.automatico()) this.destino().style.removeProperty(this.arRedimensionar());
  }

  protected teclado(ev: KeyboardEvent): void {
    const mas = this.eje() === 'x' ? 'ArrowRight' : 'ArrowDown';
    const menos = this.eje() === 'x' ? 'ArrowLeft' : 'ArrowUp';
    if (ev.key !== mas && ev.key !== menos) return;
    ev.preventDefault();
    const salto = this.porcentaje() ? 2 : 16;
    const paso = (ev.key === mas ? salto : -salto) * (this.invertir() ? -1 : 1);
    this.aplicar(this.inicioAjuste() + paso, true);
  }

  private inicioAjuste(): number {
    const panel = this.el.nativeElement.parentElement;
    if (this.porcentaje() && panel && !panel.style.getPropertyValue(this.arRedimensionar())) {
      const anterior = this.el.nativeElement.previousElementSibling;
      const vertical = this.eje() === 'y';
      const total = vertical ? panel.clientHeight : panel.clientWidth;
      if (anterior && total) {
        const rect = anterior.getBoundingClientRect();
        return ((vertical ? rect.height : rect.width) * 100) / total;
      }
    }
    if (this.desdePanel() && panel?.offsetWidth) return panel.offsetWidth;
    if (this.automatico() && this.eje() === 'y' && panel?.offsetHeight) return panel.offsetHeight;
    return this.actual();
  }

  private actual(): number {
    const valor = this.destino().style.getPropertyValue(this.arRedimensionar());
    return parseFloat(valor) || this.porDefecto();
  }

  private destino(): HTMLElement {
    return (this.porcentaje() && this.el.nativeElement.parentElement) || this.doc.documentElement;
  }

  private aplicar(px: number, guardar: boolean): void {
    const valor = Math.round(Math.min(this.max(), Math.max(this.min(), px)));
    this.destino().style.setProperty(
      this.arRedimensionar(),
      `${valor}${this.porcentaje() ? '%' : 'px'}`,
    );
    this.el.nativeElement.setAttribute('aria-valuenow', String(valor));
    if (!guardar || this.porcentaje()) return;
    const todos = leer();
    if (valor === this.porDefecto()) delete todos[this.arRedimensionar()];
    else todos[this.arRedimensionar()] = valor;
    try {
      localStorage.setItem(CLAVE, JSON.stringify(todos));
    } catch {
      // Sin almacenamiento: el tamaño dura la sesión.
    }
  }
}

function leer(): Record<string, number> {
  try {
    return JSON.parse(localStorage.getItem(CLAVE) ?? '{}');
  } catch {
    return {};
  }
}
