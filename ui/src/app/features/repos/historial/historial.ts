import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  afterNextRender,
  computed,
  effect,
  inject,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { IpcService } from '../../../core/ipc/ipc.service';
import { ErrorArgos } from '../../../core/ipc/tipos';
import {
  FilaResaltable,
  TokenLinea,
  plano,
  resaltarDiff,
} from '../../../shared/diff/resaltar-diff';
import { Icono } from '../../../shared/ui/icono/icono';
import { NombreIcono } from '../../../shared/ui/icono/iconos';
import { Redimensionar } from '../../../shared/ui/redimensionar/redimensionar';
import { cargarResaltado, resaltadoListo } from '../../archivos/editor/cargar-editor';
import { ANCHO_REPOS, AnchoRepos } from '../ancho-repos';
import { ReposEventos } from '../repos-eventos';
import { ReposStore } from '../repos.store';
import { LineaDiff, analizarDiff } from './diff';
import { fechaCorta, fechaLarga } from './formato';
import { ConectorGrafo, FilaGrafo, Grafo, calcularGrafo } from './grafo';
import {
  ArchivoCommit,
  Commit,
  DetalleCommit,
  DiffArchivo,
  EstadoArchivo,
  PaginaLog,
} from './tipos-historial';

const ALTO_FILA = 40;
const ALTO_CON_RAMAS = 64;
const FILAS_EXTRA = 6;
const PAGINA = 300;
/** Cuántos commits antes del final se pide la página siguiente. */
const UMBRAL_PAGINA = 60;
const ANCHO_CARRIL = 14;
const MAX_CARRILES_VISIBLES = 10;
const PALETA = [
  'var(--info)',
  'var(--ok)',
  'var(--warn)',
  'var(--lock)',
  'var(--bad)',
  'var(--accent)',
];

type Vista = 'lista' | 'grafo';

interface FilaVisible {
  commit: Commit;
  alto: number;
  arriba: number;
  grafo: FilaGrafo | null;
}

interface GrupoArchivos {
  carpeta: string;
  archivos: ArchivoCommit[];
}

const ICONO_ESTADO: Record<EstadoArchivo, NombreIcono> = {
  A: 'stA',
  M: 'stM',
  D: 'stD',
  R: 'stM',
};

const NOMBRE_ESTADO: Record<EstadoArchivo, string> = {
  A: 'Agregado',
  M: 'Modificado',
  D: 'Eliminado',
  R: 'Renombrado',
};

/**
 * Historial del repositorio (lote H): lista y grafo de commits, con el detalle
 * del commit elegido (archivos y diff). Pide páginas de 300 commits y pinta
 * solo las filas visibles, así que un historial de miles de commits no
 * congela la ventana.
 */
@Component({
  selector: 'ar-historial',
  imports: [Icono, Redimensionar, AnchoRepos],
  templateUrl: './historial.html',
  styleUrl: './historial.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Historial {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(ReposStore);
  private readonly eventos = inject(ReposEventos);

  protected readonly anchoLista = ANCHO_REPOS;
  private readonly lista = viewChild<ElementRef<HTMLElement>>('lista');

  protected readonly vista = signal<Vista>('lista');
  protected readonly todas = signal(true);
  /** Como en la maqueta: la lista es de la rama actual; el grafo puede mostrar todas. */
  private readonly alcanceTodas = computed(() => this.vista() === 'grafo' && this.todas());
  protected readonly commits = signal<Commit[]>([]);
  protected readonly hayMas = signal(false);
  protected readonly cargando = signal(false);
  protected readonly error = signal<string | null>(null);

  protected readonly desplazamiento = signal(0);
  protected readonly altoVista = signal(600);

  protected readonly seleccionado = signal<string | null>(null);
  protected readonly detalle = signal<DetalleCommit | null>(null);
  protected readonly errorDetalle = signal<string | null>(null);
  protected readonly archivoActual = signal<string | null>(null);
  protected readonly diff = signal<DiffArchivo | null>(null);
  protected readonly cargandoDiff = signal(false);
  protected readonly errorDiff = signal<string | null>(null);

  protected readonly repoId = computed(() => this.store.actual()?.id ?? null);

  private readonly grafo = computed<Grafo | null>(() =>
    this.vista() === 'grafo' ? calcularGrafo(this.commits()) : null,
  );
  protected readonly anchoGrafo = computed(
    () => 12 + Math.min(this.grafo()?.carriles ?? 1, MAX_CARRILES_VISIBLES) * ANCHO_CARRIL,
  );

  // Incluye el borde inferior de la última fila. Solo se recalcula al cambiar los commits.
  private readonly bordes = computed(() => {
    const posiciones = [0];
    for (const c of this.commits()) {
      posiciones.push(
        posiciones[posiciones.length - 1] + (c.refs.length ? ALTO_CON_RAMAS : ALTO_FILA),
      );
    }
    return posiciones;
  });
  protected readonly altoTotal = computed(() => this.bordes()[this.commits().length]);

  /** Primera fila cuyo borde inferior queda después de y. */
  private filaEn(y: number): number {
    const bordes = this.bordes();
    let inicio = 0;
    let fin = bordes.length - 1;
    while (inicio < fin) {
      const mitad = Math.floor((inicio + fin) / 2);
      if (bordes[mitad + 1] <= y) inicio = mitad + 1;
      else fin = mitad;
    }
    return inicio;
  }

  protected readonly filas = computed<FilaVisible[]>(() => {
    const todos = this.commits();
    const grafo = this.grafo();
    const desde = Math.max(0, this.filaEn(this.desplazamiento()) - FILAS_EXTRA);
    const hasta = Math.min(
      todos.length,
      this.filaEn(this.desplazamiento() + this.altoVista()) + 1 + FILAS_EXTRA,
    );
    const visibles: FilaVisible[] = [];
    for (let i = desde; i < hasta; i++) {
      visibles.push({
        commit: todos[i],
        alto: this.bordes()[i + 1] - this.bordes()[i],
        arriba: this.bordes()[i],
        grafo: grafo?.filas[i] ?? null,
      });
    }
    return visibles;
  });

  protected readonly grupos = computed<GrupoArchivos[]>(() => {
    const porCarpeta = new Map<string, ArchivoCommit[]>();
    for (const a of this.detalle()?.archivos ?? []) {
      const i = a.ruta.lastIndexOf('/');
      const carpeta = i < 0 ? '' : a.ruta.slice(0, i);
      porCarpeta.set(carpeta, [...(porCarpeta.get(carpeta) ?? []), a]);
    }
    return [...porCarpeta].map(([carpeta, archivos]) => ({ carpeta, archivos }));
  });

  protected readonly archivoElegido = computed(
    () => this.detalle()?.archivos.find((a) => a.ruta === this.archivoActual()) ?? null,
  );
  protected readonly lineasDiff = computed<{ lineas: LineaDiff[]; omitidas: number }>(() => {
    const d = this.diff();
    return d && !d.binario ? analizarDiff(d.diff) : { lineas: [], omitidas: 0 };
  });

  /** Colores de sintaxis de cada línea de `lineasDiff`; llegan después del diff plano. */
  private readonly colores = signal<(TokenLinea[] | null)[] | null>(null);
  /** Trozos de cada línea del diff: planos hasta que llega el resaltado. */
  protected readonly trozos = computed(() => {
    const colores = this.colores();
    return this.lineasDiff().lineas.map((l, i) => colores?.[i] ?? plano(l.texto));
  });

  private readonly injector = inject(Injector);
  private repoCargado: string | null = null;
  private todasCargadas = false;
  private peticionLista = 0;
  private peticionDetalle = 0;
  private peticionDiff = 0;
  private observador: ResizeObserver | null = null;

  constructor() {
    // Colores de sintaxis del diff (misma gramática que el editor de Archivos).
    effect((limpiar) => {
      const { lineas } = this.lineasDiff();
      const archivo = untracked(this.archivoElegido);
      if (!lineas.length || !archivo || archivo.protegido) {
        this.colores.set(null);
        return;
      }
      const filas: FilaResaltable[] = lineas.map((l) => ({
        tipo: l.tipo === 'hunk' ? 'bloque' : l.tipo === 'meta' ? 'otra' : l.tipo,
        texto: l.texto,
      }));
      // Con el motor ya cargado se colorea antes de pintar: sin parpadeo.
      const listo = resaltadoListo();
      if (listo) {
        this.colores.set(resaltarDiff(filas, archivo.ruta, listo));
        return;
      }
      this.colores.set(null);
      let vigente = true;
      limpiar(() => {
        vigente = false;
      });
      void cargarResaltado().then(
        (resaltar) => {
          if (vigente) this.colores.set(resaltarDiff(filas, archivo.ruta, resaltar));
        },
        // Sin el motor del editor, el diff se queda plano.
        () => undefined,
      );
    });

    // Vuelve a pedir el historial al cambiar de repo o de alcance, y cuando
    // cambian los commits o las ramas (commit, pull, cambio de rama...).
    const cambio = this.eventos.de('commits', 'ramas');
    effect(() => {
      const repo = this.repoId();
      const todas = this.alcanceTodas();
      cambio();
      untracked(() => void this.recargar(repo, todas));
    });
    effect(() => {
      const elemento = this.lista()?.nativeElement;
      this.observador?.disconnect();
      this.observador = null;
      if (!elemento || typeof ResizeObserver === 'undefined') return;
      this.observador = new ResizeObserver(() => this.medir(elemento));
      this.observador.observe(elemento);
      this.medir(elemento);
    });
    inject(DestroyRef).onDestroy(() => this.observador?.disconnect());
  }

  protected cambiarVista(vista: Vista): void {
    this.vista.set(vista);
  }

  protected alternarTodas(): void {
    this.todas.update((v) => !v);
  }

  protected alDesplazar(evento: Event): void {
    const el = evento.target as HTMLElement;
    this.desplazamiento.set(el.scrollTop);
    this.medir(el);
    const ultimaVisible = this.filaEn(el.scrollTop + el.clientHeight);
    if (ultimaVisible >= this.commits().length - UMBRAL_PAGINA) void this.cargarMas();
  }

  private medir(el: HTMLElement): void {
    if (el.clientHeight > 0) this.altoVista.set(el.clientHeight);
  }

  protected reintentar(): void {
    void this.recargar(this.repoId(), this.alcanceTodas());
  }

  private async recargar(repo: string | null, todas: boolean): Promise<void> {
    const peticion = ++this.peticionLista;
    if (repo !== this.repoCargado) {
      this.repoCargado = repo;
      this.desplazamiento.set(0);
      this.cargando.set(false);
      this.commits.set([]);
      this.hayMas.set(false);
      this.error.set(null);
      this.limpiarDetalle();
    }
    if (!repo) return;
    this.cargando.set(true);
    try {
      const anteriores = this.commits();
      const primera = await this.pedir(repo, todas, 0);
      if (peticion !== this.peticionLista) return;
      const nuevos = [...primera.commits];
      let hayMas = primera.hayMas;
      // Una actualización de foco no debe reducir la lista a la primera página.
      if (
        hayMas &&
        anteriores.length > nuevos.length &&
        todas === this.todasCargadas &&
        nuevos.every((c, i) => c.hash === anteriores[i].hash)
      ) {
        for (let i = nuevos.length; i < anteriores.length; i++) nuevos.push(anteriores[i]);
        hayMas = this.hayMas();
      } else {
        while (hayMas && nuevos.length < anteriores.length) {
          const pagina = await this.pedir(repo, todas, nuevos.length);
          if (peticion !== this.peticionLista) return;
          nuevos.push(...pagina.commits);
          hayMas = pagina.hayMas && pagina.commits.length > 0;
        }
      }
      this.todasCargadas = todas;
      this.actualizarLista(nuevos, peticion);
      this.hayMas.set(hayMas);
      this.error.set(null);
      const actual = this.seleccionado();
      const sigue = actual && nuevos.some((c) => c.hash === actual);
      if (!sigue && nuevos.length) void this.seleccionar(nuevos[0].hash);
      else if (!nuevos.length) this.limpiarDetalle();
    } catch (e) {
      if (peticion !== this.peticionLista) return;
      this.commits.set([]);
      this.hayMas.set(false);
      this.limpiarDetalle();
      this.error.set(ErrorArgos.desde(e).message);
    } finally {
      if (peticion === this.peticionLista) this.cargando.set(false);
    }
  }

  private actualizarLista(nuevos: Commit[], peticion: number): void {
    const lista = this.lista()?.nativeElement;
    const y = lista?.clientHeight ? lista.scrollTop : this.desplazamiento();
    const indice = this.filaEn(y);
    const ancla = this.commits()[indice];
    const dentro = y - this.bordes()[indice];
    this.commits.set(nuevos);
    if (!lista || !ancla || y <= 0) return;
    const siguiente = nuevos.findIndex((c) => c.hash === ancla.hash);
    const bordes = this.bordes();
    const destino =
      siguiente < 0 ? y : Math.min(bordes[siguiente] + dentro, bordes[siguiente + 1] - 1);
    const posicion = Math.min(
      destino,
      Math.max(0, this.altoTotal() - (lista.clientHeight || this.altoVista())),
    );
    this.desplazamiento.set(posicion);
    afterNextRender(
      () => {
        if (
          peticion === this.peticionLista &&
          lista === this.lista()?.nativeElement &&
          this.desplazamiento() === posicion
        )
          lista.scrollTop = posicion;
      },
      { injector: this.injector },
    );
  }

  private async cargarMas(): Promise<void> {
    const repo = this.repoId();
    if (!repo || !this.hayMas() || this.cargando()) return;
    const peticion = this.peticionLista;
    this.cargando.set(true);
    try {
      const pagina = await this.pedir(repo, this.alcanceTodas(), this.commits().length);
      if (peticion !== this.peticionLista) return;
      this.commits.update((c) => [...c, ...pagina.commits]);
      this.hayMas.set(pagina.hayMas);
    } catch (e) {
      if (peticion === this.peticionLista) this.error.set(ErrorArgos.desde(e).message);
    } finally {
      if (peticion === this.peticionLista) this.cargando.set(false);
    }
  }

  private pedir(repo: string, todas: boolean, desde: number): Promise<PaginaLog> {
    return this.ipc.call<PaginaLog>(
      'git_log',
      { repo, todas, desde, limite: PAGINA },
      (p) => `${p.commits.length} commits`,
    );
  }

  private readonly recientes = new Map<string, DiffArchivo>();

  private reiniciarDiff(): void {
    this.peticionDiff++;
    this.recientes.clear();
    this.cargandoDiff.set(false);
    this.diff.set(null);
  }

  protected async seleccionar(hash: string): Promise<void> {
    const repo = this.repoId();
    if (!repo) return;
    const peticion = ++this.peticionDetalle;
    this.seleccionado.set(hash);
    this.detalle.set(null);
    this.errorDetalle.set(null);
    this.archivoActual.set(null);
    this.reiniciarDiff();
    this.errorDiff.set(null);
    try {
      const detalle = await this.ipc.call<DetalleCommit>(
        'git_show',
        { repo, hash },
        (d) => `${d.archivos.length} archivos`,
      );
      if (peticion !== this.peticionDetalle) return;
      this.detalle.set(detalle);
      const primero = detalle.archivos.find((a) => !a.protegido) ?? detalle.archivos[0];
      if (primero) await this.verArchivo(primero);
    } catch (e) {
      if (peticion === this.peticionDetalle) this.errorDetalle.set(ErrorArgos.desde(e).message);
    }
  }

  protected async verArchivo(archivo: ArchivoCommit): Promise<void> {
    const repo = this.repoId();
    const hash = this.seleccionado();
    if (!repo || !hash) return;
    if (this.archivoActual() === archivo.ruta && (this.diff() || this.cargandoDiff())) return;
    const peticion = ++this.peticionDiff;
    this.archivoActual.set(archivo.ruta);
    this.diff.set(null);
    this.errorDiff.set(null);
    // Un archivo protegido nunca se pide: Rust tampoco lo leería.
    if (archivo.protegido) {
      this.cargandoDiff.set(false);
      return;
    }
    const previo = this.recientes.get(archivo.ruta);
    if (previo) {
      this.diff.set(previo);
      this.cargandoDiff.set(false);
      return;
    }
    this.cargandoDiff.set(true);
    try {
      const diff = await this.ipc.call<DiffArchivo>(
        'git_show_archivo',
        { repo, hash, ruta: archivo.ruta },
        (d) => `${d.diff.length} bytes`,
      );
      if (peticion !== this.peticionDiff) return;
      this.diff.set(diff);
      if (diff.diff.length <= 256 * 1024) {
        const primera = this.recientes.keys().next();
        if (this.recientes.size >= 12 && !primera.done) this.recientes.delete(primera.value);
        this.recientes.set(archivo.ruta, diff);
      }
    } catch (e) {
      if (peticion === this.peticionDiff) this.errorDiff.set(ErrorArgos.desde(e).message);
    } finally {
      if (peticion === this.peticionDiff) this.cargandoDiff.set(false);
    }
  }

  private limpiarDetalle(): void {
    this.peticionDetalle++;
    this.seleccionado.set(null);
    this.detalle.set(null);
    this.archivoActual.set(null);
    this.reiniciarDiff();
  }

  protected teclado(evento: KeyboardEvent): void {
    const paso = evento.key === 'ArrowDown' ? 1 : evento.key === 'ArrowUp' ? -1 : 0;
    if (!paso) return;
    evento.preventDefault();
    const todos = this.commits();
    const actual = todos.findIndex((c) => c.hash === this.seleccionado());
    const destino = Math.min(todos.length - 1, Math.max(0, actual + paso));
    if (destino === actual || !todos[destino]) return;
    void this.seleccionar(todos[destino].hash);
    const el = this.lista()?.nativeElement;
    if (!el) return;
    const arriba = this.bordes()[destino];
    const abajo = this.bordes()[destino + 1];
    if (arriba < el.scrollTop) el.scrollTop = arriba;
    else if (abajo > el.scrollTop + el.clientHeight) el.scrollTop = abajo - el.clientHeight;
  }

  // ---- presentación ----

  protected fecha(iso: string): string {
    return fechaCorta(iso);
  }

  protected fechaCompleta(iso: string): string {
    return fechaLarga(iso);
  }

  protected iconoEstado(estado: EstadoArchivo): NombreIcono {
    return ICONO_ESTADO[estado];
  }

  protected nombreEstado(estado: EstadoArchivo): string {
    return NOMBRE_ESTADO[estado];
  }

  protected nombreArchivo(ruta: string): string {
    return ruta.slice(ruta.lastIndexOf('/') + 1);
  }

  protected carpetaDe(ruta: string): string {
    return ruta.slice(0, ruta.lastIndexOf('/') + 1);
  }

  protected x(carril: number): number {
    return 10 + carril * ANCHO_CARRIL;
  }

  protected color(indice: number): string {
    return PALETA[indice % PALETA.length];
  }

  protected esActual(commit: Commit): boolean {
    return commit.refs.some((r) => r.actual);
  }

  protected curva(carrilNodo: number, conector: ConectorGrafo, alto: number): string {
    const medio = alto / 2;
    const x1 = this.x(carrilNodo);
    const x2 = this.x(conector.carril);
    return conector.sentido === 'abajo'
      ? `M${x1} ${medio} C${x1} ${alto - 2} ${x2} ${medio + 2} ${x2} ${alto}`
      : `M${x2} 0 C${x2} ${medio - 2} ${x1} ${medio - 2} ${x1} ${medio}`;
  }
}
