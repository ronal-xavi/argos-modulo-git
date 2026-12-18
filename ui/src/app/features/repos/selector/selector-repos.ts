import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  computed,
  effect,
  untracked,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { IpcService } from '../../../core/ipc/ipc.service';
import { ErrorArgos } from '../../../core/ipc/tipos';
import { WorkspacesService } from '../../../core/workspaces/workspaces.service';
import { Icono } from '../../../shared/ui/icono/icono';
import { EstadoGit } from '../cambios/tipos';
import { ReposEventos } from '../repos-eventos';
import { ReposStore } from '../repos.store';
import { SincronizarService } from '../sincronizar/sincronizar.service';
import { arbolDeRepos } from './arbol-repos';

/** Lo que el selector muestra de cada repo: rama y si tiene algo pendiente. */
interface EstadoBreve {
  rama: string | null;
  cambios: number;
  porSubir: number;
  porBajar: number;
}

/**
 * Selector de repositorio de la cabecera, como `paintGhPop` de la maqueta:
 * búsqueda, árbol de carpetas del workspace con la rama y los pendientes de
 * cada repo, «Otras ubicaciones» para los repos de fuera del workspace,
 * «Solo con cambios», detectar, agregar por ruta o con el selector del sistema
 * y actualizar todos desde origin.
 */
@Component({
  selector: 'ar-selector-repos',
  imports: [Icono, NgTemplateOutlet],

  templateUrl: './selector-repos.html',
  styleUrl: './selector-repos.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SelectorRepos {
  readonly pagina = input(false);
  readonly seleccionado = output<void>();
  private readonly ipc = inject(IpcService);
  private readonly eventos = inject(ReposEventos);
  private readonly sincronizar = inject(SincronizarService);
  private readonly workspaces = inject(WorkspacesService);
  protected readonly store = inject(ReposStore);

  protected readonly consulta = signal('');
  protected readonly soloConCambios = signal(false);
  protected readonly cerradas = signal<ReadonlySet<string>>(new Set());
  protected readonly estados = signal<Readonly<Record<string, EstadoBreve>>>({});
  protected readonly agregando = signal(false);
  protected readonly rutaNueva = signal('');
  protected readonly actualizando = signal<string | null>(null);
  protected readonly aviso = signal<string | null>(null);
  /** Por qué no se pudo agregar (por ejemplo, la carpeta no es la raíz de un repo). */
  protected readonly errorAgregar = signal<string | null>(null);
  protected readonly nombreWorkspace = computed(() => this.workspaces.actual()?.nombre ?? '');

  protected readonly filtrados = computed(() => {
    const q = this.consulta().trim().toLowerCase();
    const estados = this.estados();
    return this.store.repos().filter((r) => {
      const e = estados[r.id];
      if (this.soloConCambios() && !(e && (e.cambios || e.porSubir || e.porBajar))) return false;
      return !q || `${r.nombre} ${e?.rama ?? ''} ${r.ruta}`.toLowerCase().includes(q);
    });
  });
  /** Los del workspace van en el árbol; los externos, en «Otras ubicaciones». */
  protected readonly internos = computed(() => this.filtrados().filter((r) => !r.externo));
  protected readonly externos = computed(() => this.filtrados().filter((r) => r.externo));
  /** Al buscar se ven todas las carpetas abiertas, como en la maqueta. */
  protected readonly filas = computed(() =>
    arbolDeRepos(
      this.internos(),
      this.consulta().trim() ? new Set() : this.cerradas(),
      this.nombreWorkspace(),
    ),
  );

  private readonly busqueda = viewChild<ElementRef<HTMLInputElement>>('busqueda');
  private readonly campoRuta = viewChild<ElementRef<HTMLInputElement>>('campoRuta');
  private readonly anfitrion = inject<ElementRef<HTMLElement>>(ElementRef);

  constructor() {
    effect(() => {
      if (this.pagina() && this.store.repos().length) {
        untracked(() => void this.cargarEstados());
      }
    });
    // Al abrir el selector, el foco va al campo de búsqueda; al agregar, al de la ruta.
    effect(() => (this.campoRuta() ?? this.busqueda())?.nativeElement.focus());
  }

  protected cerrar(devolverFoco: boolean): void {
    if (this.store.actual()) this.seleccionado.emit();
    this.agregando.set(false);
    if (devolverFoco)
      this.anfitrion.nativeElement
        .closest('ar-repos')
        ?.querySelector<HTMLElement>('.todos')
        ?.focus();
  }

  protected elegir(id: string): void {
    this.store.seleccionar(id);
    this.cerrar(true);
  }

  protected alternarCarpeta(clave: string): void {
    this.cerradas.update((c) => {
      const nuevas = new Set(c);
      if (!nuevas.delete(clave)) nuevas.add(clave);
      return nuevas;
    });
  }

  /** Rama y pendientes de cada repo. Un repo que falla simplemente no los muestra. */
  private async cargarEstados(): Promise<void> {
    const repos = this.store.repos();
    const pares = await Promise.all(
      repos.map(async (r) => {
        try {
          // Solo los contadores: `cifrasDe: []` evita calcular las cifras `+a −d`.
          const e = await this.ipc.call<EstadoGit>('git_estado', { repo: r.id, cifrasDe: [] });
          const rutas = new Set(e.archivos.map((a) => a.ruta));
          const breve: EstadoBreve = {
            rama: e.rama,
            cambios: rutas.size,
            porSubir: e.ahead,
            porBajar: e.behind,
          };
          return [r.id, breve] as const;
        } catch {
          return null;
        }
      }),
    );
    this.estados.set(Object.fromEntries(pares.filter((p) => p !== null)));
  }

  protected async detectar(): Promise<void> {
    const antes = this.store.repos().length;
    await this.store.detectar();
    if (this.store.error()) return;
    const nuevos = this.store.repos().length - antes;
    this.aviso.set(
      `Detectados ${this.store.repos().length} repositorios en el workspace (${nuevos} ${nuevos === 1 ? 'nuevo' : 'nuevos'})`,
    );
    if (!this.pagina()) void this.cargarEstados();
  }

  /** Sin ruta, Rust abre el selector de carpetas del sistema («Examinar…»). */
  protected async agregar(ruta?: string): Promise<void> {
    const ws = this.workspaces.actual();
    let destino = ruta?.trim().replace(/\/+$/, '');
    if (ruta !== undefined) {
      if (!destino) return;
      // Una ruta relativa se toma desde la raíz del workspace. Rust decide si
      // queda dentro o es de otra ubicación, y rechaza «..».
      if (ws && !destino.startsWith('/')) destino = `${ws.raiz}/${destino}`;
    }
    const antes = this.store.actualId();
    this.errorAgregar.set(null);
    await this.store.agregar(destino);
    this.errorAgregar.set(this.store.error());
    if (!this.store.error() && this.store.actualId() !== antes) {
      this.rutaNueva.set('');
      this.cerrar(true);
    }
  }

  /** Desde el pie cierra el selector; desde la × de un externo lo deja abierto. */
  protected async quitar(id: string, cerrar = true): Promise<void> {
    if (cerrar) this.cerrar(false);
    await this.store.quitar(id);
  }

  /** `git fetch` de cada repo, uno por uno, y los demás componentes recargan. */
  protected async actualizarTodos(): Promise<void> {
    const repos = this.store.repos();
    if (!repos.length || this.actualizando()) return;
    const fallidos: string[] = [];
    for (const [i, r] of repos.entries()) {
      this.actualizando.set(`Actualizando ${i + 1} de ${repos.length}…`);
      try {
        await this.ipc.call('git_fetch', { repo: r.id });
        this.sincronizar.registrarFetch(r.id);
      } catch (e) {
        fallidos.push(`${r.nombre}: ${ErrorArgos.desde(e).message}`);
      }
      this.eventos.avisar(r.id, 'remoto');
    }
    this.actualizando.set(null);
    this.aviso.set(
      fallidos.length
        ? `No se pudieron actualizar ${fallidos.length}: ${fallidos.join(' · ')}`
        : 'Repos actualizados desde origin',
    );
    await this.cargarEstados();
  }

  /** Teclado del selector compuesto de repositorios. */
  protected tecladoBusqueda(evento: KeyboardEvent): void {
    if (evento.key === 'Enter') {
      evento.preventDefault();
      const primero = this.opcionesRepo()[0]?.dataset['id'];
      if (primero) this.elegir(primero);
    } else if (evento.key === 'ArrowDown' || evento.key === 'ArrowUp') {
      const opciones = this.opcionesRepo();
      if (!opciones.length) return;
      evento.preventDefault();
      (evento.key === 'ArrowDown' ? opciones[0] : opciones.at(-1))?.focus();
    } else if (evento.key === 'Escape') {
      evento.preventDefault();
      this.cerrar(true);
    }
  }

  protected tecladoOpcion(evento: KeyboardEvent, id: string): void {
    const opciones = this.opcionesRepo();
    const indice = opciones.findIndex((o) => o.dataset['id'] === id);
    if (evento.key === 'ArrowDown' || evento.key === 'ArrowUp') {
      evento.preventDefault();
      const paso = evento.key === 'ArrowDown' ? 1 : -1;
      opciones[(indice + paso + opciones.length) % opciones.length]?.focus();
    } else if (evento.key === 'Home' || evento.key === 'End') {
      evento.preventDefault();
      (evento.key === 'Home' ? opciones[0] : opciones.at(-1))?.focus();
    } else if (evento.key === 'Enter' || evento.key === ' ') {
      evento.preventDefault();
      this.elegir(id);
    } else if (evento.key === 'Escape') {
      evento.preventDefault();
      this.cerrar(true);
    }
  }

  protected tecladoRuta(evento: KeyboardEvent): void {
    if (evento.key === 'Enter') {
      evento.preventDefault();
      void this.agregar(this.rutaNueva());
    } else if (evento.key === 'Escape') {
      evento.preventDefault();
      evento.stopPropagation();
      this.agregando.set(false);
      queueMicrotask(() => this.busqueda()?.nativeElement.focus());
    }
  }

  private opcionesRepo(): HTMLButtonElement[] {
    return [
      ...this.anfitrion.nativeElement.querySelectorAll<HTMLButtonElement>('.menu [role="option"]'),
    ];
  }
}
