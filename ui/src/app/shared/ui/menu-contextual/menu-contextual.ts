import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  afterNextRender,
  computed,
  inject,
  input,
  output,
  signal,
} from '@angular/core';
import { Icono } from '../icono/icono';
import { NombreIcono } from '../icono/iconos';

export interface ItemMenu {
  id: string;
  etiqueta: string;
  icono?: NombreIcono;
  /** Texto del atajo, por ejemplo `F2`. */
  atajo?: string;
  deshabilitado?: boolean;
  /** Por qué está deshabilitado; se muestra como ayuda al pasar el puntero. */
  motivo?: string;
  /** Dibuja una línea antes de este elemento. */
  separador?: boolean;
  /** Submenú. Si lo tiene, el elemento no se elige: se despliega. */
  hijos?: ItemMenu[];
}

/**
 * Menú contextual compartido por el árbol, las pestañas, las migas y Repos. Se
 * abre con clic derecho o `⇧F10`. Se maneja con flechas, `→` abre un submenú,
 * `←` lo cierra, `Enter` elige y `Esc` cierra.
 */
@Component({
  selector: 'ar-menu-contextual',
  imports: [Icono],
  host: {
    '(document:pointerdown)': 'clicFuera($event)',
    '(keydown)': 'teclado($event)',
    '(document:keydown.escape)': 'cerrar.emit()',
    '(window:blur)': 'cerrar.emit()',
    '[style.left.px]': 'izquierda()',
    '[style.top.px]': 'arriba()',
  },
  template: `
    <div class="menu" role="menu" [attr.aria-label]="titulo()">
      @if (titulo()) {
        <div class="titulo" role="presentation">{{ titulo() }}</div>
      }
      @for (item of items(); track item.id) {
        @if (item.separador) {
          <div class="sep" role="separator"></div>
        }
        <div class="fila-menu">
          <button
            type="button"
            role="menuitem"
            class="item"
            [attr.data-id]="item.id"
            [disabled]="item.deshabilitado"
            [attr.title]="item.motivo ?? null"
            [attr.aria-haspopup]="item.hijos ? 'menu' : null"
            [attr.aria-expanded]="item.hijos ? submenu() === item.id : null"
            (click)="elegir(item)"
            (mouseenter)="alEntrar(item)"
          >
            <span class="ico">
              @if (item.icono) {
                <ar-icono [nombre]="item.icono" [tamano]="15" />
              }
            </span>
            <span class="etq">{{ item.etiqueta }}</span>
            @if (item.atajo) {
              <kbd>{{ item.atajo }}</kbd>
            }
            @if (item.hijos) {
              <span class="flecha"><ar-icono nombre="chevR" [tamano]="10" /></span>
            }
          </button>
          @if (item.hijos && submenu() === item.id) {
            <div class="menu sub" role="menu" [attr.aria-label]="item.etiqueta">
              @for (hijo of item.hijos; track hijo.id) {
                <button
                  type="button"
                  role="menuitem"
                  class="item"
                  [attr.data-id]="hijo.id"
                  [disabled]="hijo.deshabilitado"
                  [attr.title]="hijo.motivo ?? null"
                  (click)="elegir(hijo)"
                >
                  <span class="ico">
                    @if (hijo.icono) {
                      <ar-icono [nombre]="hijo.icono" [tamano]="15" />
                    }
                  </span>
                  <span class="etq">{{ hijo.etiqueta }}</span>
                </button>
              }
            </div>
          }
        </div>
      }
    </div>
  `,
  styles: `
    :host {
      position: fixed;
      z-index: 100;
    }
    .menu {
      /* Ancho fijo de la maqueta (.ctx): los atajos quedan alineados a la derecha. */
      width: 290px;
      max-width: calc(100vw - 16px);
      padding: 4px;
      border: 1px solid var(--line);
      border-radius: var(--r-xl);
      background: var(--win);
      color: var(--fg);
      box-shadow: var(--shadow-float);
      font-size: 13px;
    }
    .titulo {
      padding: 6px 10px 7px;
      border-bottom: 1px solid var(--line);
      margin-bottom: 4px;
      font-family: var(--f-mono);
      font-size: 12px;
      color: var(--muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .sep {
      height: 1px;
      margin: 4px 6px;
      background: var(--line);
    }
    .fila-menu {
      position: relative;
    }
    .item {
      display: flex;
      align-items: center;
      gap: 9px;
      width: 100%;
      padding: 6px 10px;
      border: 0;
      border-radius: var(--r-md);
      background: none;
      color: inherit;
      text-align: left;
      cursor: pointer;

      &:hover:not([disabled]),
      &:focus-visible,
      &[aria-expanded='true'] {
        background: var(--sel);
        outline: none;
      }
      /* La maqueta solo usa el fondo; AGENTS.md exige además el foco de 2 px. */
      &:focus-visible {
        box-shadow: inset 0 0 0 2px var(--accent);
      }
      &[disabled] {
        color: var(--faint);
        cursor: default;
      }
    }
    .ico {
      width: 16px;
      display: grid;
      place-items: center;
      color: var(--muted);
    }
    .etq {
      flex: 1;
    }
    .flecha {
      display: grid;
      color: var(--faint);
    }
    kbd {
      flex: none;
    }
    .sub {
      position: absolute;
      left: calc(100% - 2px);
      top: -5px;
    }
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class MenuContextual {
  readonly items = input.required<ItemMenu[]>();
  readonly titulo = input('');
  /** Posición del puntero (o de la fila) en coordenadas de la ventana. */
  readonly x = input.required<number>();
  readonly y = input.required<number>();

  readonly elegido = output<string>();
  readonly cerrar = output<void>();

  private readonly elemento = inject<ElementRef<HTMLElement>>(ElementRef);
  protected readonly submenu = signal<string | null>(null);
  private readonly ajuste = signal<{ dx: number; dy: number }>({ dx: 0, dy: 0 });
  protected readonly izquierda = computed(() => this.x() + this.ajuste().dx);
  protected readonly arriba = computed(() => this.y() + this.ajuste().dy);

  constructor() {
    afterNextRender(() => {
      this.mantenerEnPantalla();
      this.primero()?.focus();
    });
  }

  protected elegir(item: ItemMenu): void {
    if (item.deshabilitado) return;
    if (item.hijos) {
      this.submenu.set(item.id);
      return;
    }
    this.elegido.emit(item.id);
  }

  protected alEntrar(item: ItemMenu): void {
    this.submenu.set(item.hijos && !item.deshabilitado ? item.id : null);
  }

  protected clicFuera(ev: Event): void {
    if (!this.elemento.nativeElement.contains(ev.target as Node)) this.cerrar.emit();
  }

  protected teclado(ev: KeyboardEvent): void {
    const botones = this.botones();
    const enfocado = botones.indexOf(document.activeElement as HTMLButtonElement);
    const moverA = (i: number) => botones[(i + botones.length) % botones.length]?.focus();
    switch (ev.key) {
      case 'ArrowDown':
        moverA(enfocado + 1);
        break;
      case 'ArrowUp':
        moverA(enfocado < 0 ? -1 : enfocado - 1);
        break;
      case 'Home':
        moverA(0);
        break;
      case 'End':
        moverA(-1);
        break;
      case 'ArrowRight': {
        const item = this.itemEnfocado();
        if (item?.hijos && !item.deshabilitado) {
          this.submenu.set(item.id);
          setTimeout(() => this.botonesDeSubmenu()[0]?.focus());
        }
        break;
      }
      case 'ArrowLeft': {
        const abierto = this.submenu();
        if (abierto) {
          this.submenu.set(null);
          setTimeout(() => this.botonDe(abierto)?.focus());
        }
        break;
      }
      case 'Tab':
        this.cerrar.emit();
        return;
      default:
        return;
    }
    ev.preventDefault();
  }

  private botones(): HTMLButtonElement[] {
    const sub = this.submenu();
    const todos = Array.from(
      this.elemento.nativeElement.querySelectorAll<HTMLButtonElement>(
        'button.item:not([disabled])',
      ),
    );
    const enSubmenu = this.botonesDeSubmenu();
    // Con el foco dentro del submenú, las flechas recorren solo el submenú.
    if (sub && enSubmenu.includes(document.activeElement as HTMLButtonElement)) return enSubmenu;
    return todos.filter((b) => !b.closest('.sub'));
  }

  private botonesDeSubmenu(): HTMLButtonElement[] {
    return Array.from(
      this.elemento.nativeElement.querySelectorAll<HTMLButtonElement>(
        '.sub button.item:not([disabled])',
      ),
    );
  }

  private botonDe(id: string): HTMLButtonElement | undefined {
    const botones = this.elemento.nativeElement.querySelectorAll<HTMLButtonElement>('button.item');
    return Array.from(botones).find((b) => b.dataset['id'] === id);
  }

  private itemEnfocado(): ItemMenu | undefined {
    const id = (document.activeElement as HTMLElement | null)?.dataset['id'];
    return this.items().find((i) => i.id === id);
  }

  private primero(): HTMLButtonElement | undefined {
    return this.botones()[0];
  }

  /** Si el menú se sale de la ventana, lo corre hacia adentro. */
  private mantenerEnPantalla(): void {
    const caja = this.elemento.nativeElement.getBoundingClientRect();
    const margen = 8;
    const dx = Math.min(0, window.innerWidth - margen - caja.right);
    const dy = Math.min(0, window.innerHeight - margen - caja.bottom);
    if (dx || dy) this.ajuste.set({ dx, dy });
  }
}
