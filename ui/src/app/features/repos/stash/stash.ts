import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  signal,
  untracked,
  viewChild,
  ElementRef,
} from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { RegistroComandos } from '../../../core/comandos/registro-comandos';
import { IpcService } from '../../../core/ipc/ipc.service';
import { ErrorArgos } from '../../../core/ipc/tipos';
import { Icono } from '../../../shared/ui/icono/icono';
import {
  FilaResaltable,
  TokenLinea,
  plano,
  resaltarDiff,
} from '../../../shared/diff/resaltar-diff';
import { cargarResaltado, resaltadoListo } from '../../archivos/editor/cargar-editor';
import { DiffGit, sumarCifras } from '../cambios/tipos';
import { QueCambio, ReposEventos } from '../repos-eventos';
import { ReposStore } from '../repos.store';
import { comandosStash } from './comandos-stash';
import { StashService } from './stash.service';
import {
  ArchivoCambiado,
  ArchivoStash,
  DiffStash,
  EstadoGit,
  PestanaStash,
  ResultadoDescarte,
  StashGuardado,
  fechaCorta,
  lineasDeDiff,
  textoArchivos,
} from './tipos-stash';

type Confirmacion = 'eliminar' | 'reemplazar' | 'descartar';

/**
 * Stash y descartar (lote I). Como en la maqueta, se abre desde el menú «⋯»
 * de Cambios, desde el menú de cada archivo o desde la paleta: el diálogo de
 * Stash tiene dos pestañas, Guardar (elegir archivos y nombre) y Guardados
 * (recuperar, renombrar, eliminar); Descartar es un diálogo propio que vuelve
 * los archivos marcados al estado de HEAD. Lee el repositorio con
 * `ReposStore.actual()` y avisa cada cambio con `ReposEventos.avisar`.
 */
@Component({
  selector: 'ar-stash',
  imports: [Icono, NgTemplateOutlet],
  templateUrl: './stash.html',
  styleUrl: './stash.scss',
  host: { '(document:keydown.escape)': 'alEscape()' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Stash {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(ReposStore);
  private readonly eventos = inject(ReposEventos);
  private readonly servicio = inject(StashService);

  protected readonly repo = this.store.actual;
  protected readonly abierto = this.servicio.abierto;
  protected readonly pestana = this.servicio.pestana;

  protected readonly stashes = signal<StashGuardado[]>([]);
  protected readonly estado = signal<EstadoGit | null>(null);
  protected readonly ocupado = signal(false);
  protected readonly error = signal<string | null>(null);
  protected readonly aviso = signal<string | null>(null);
  protected readonly confirmar = signal<Confirmacion | null>(null);
  protected readonly motivoReemplazo = signal('');

  // Guardar
  protected readonly nombre = signal('');
  protected readonly elegidos = signal<ReadonlySet<string>>(new Set());

  // Guardados
  protected readonly indice = signal<number | null>(null);
  protected readonly rutaElegida = signal<string | null>(null);
  protected readonly diff = signal<DiffStash | null>(null);
  protected readonly errorDiff = signal<string | null>(null);
  protected readonly renombrando = signal<string | null>(null);
  /** Archivos del stash elegido que se recuperan: «N de M archivos a recuperar». */
  protected readonly aRecuperar = signal<ReadonlySet<string>>(new Set());
  private mantenerPendiente = false;
  private pedidoDiff = 0;
  private readonly dialogo = viewChild<ElementRef<HTMLElement>>('dialogo');
  private focoPrevio: HTMLElement | null = null;
  private abiertoAnterior = false;

  // Descartar
  protected readonly marcados = signal<ReadonlySet<string>>(new Set());

  // Vista previa de un archivo local (Guardar y Descartar)
  protected readonly foco = signal<string | null>(null);
  protected readonly diffLocal = signal<DiffGit | null>(null);
  protected readonly errorLocal = signal<string | null>(null);
  private pedidoLocal = 0;

  protected readonly stashActual = computed(
    () => this.stashes().find((s) => s.indice === this.indice()) ?? null,
  );
  protected readonly lineas = computed(() => lineasDeDiff(this.diff()?.texto ?? ''));
  /** Colores de sintaxis del diff de un stash, por línea; llegan después del diff plano. */
  private readonly coloresStash = signal<(TokenLinea[] | null)[] | null>(null);
  /**
   * Trozos de cada línea del diff de un stash. El texto trae el signo delante
   * (`+`, `-` o espacio): se conserva sin color y lo demás toma su color.
   */
  protected readonly trozosStash = computed(() => {
    const colores = this.coloresStash();
    return this.lineas().map((l, i) => {
      const color = colores?.[i];
      return color ? [...plano(l.texto.slice(0, 1)), ...color] : plano(l.texto);
    });
  });
  /** Colores de la vista previa local (Guardar y Descartar), por id de línea. */
  private readonly coloresLocal = signal<ReadonlyMap<number, TokenLinea[]> | null>(null);
  protected readonly trozosLocal = computed(() => {
    const colores = this.coloresLocal();
    const mapa = new Map<number, TokenLinea[]>();
    for (const bloque of this.diffLocal()?.bloques ?? []) {
      for (const linea of bloque.lineas) {
        mapa.set(linea.id, colores?.get(linea.id) ?? plano(linea.texto));
      }
    }
    return mapa;
  });
  protected readonly cuantosARecuperar = computed(
    () => this.stashActual()?.archivos.filter((a) => this.aRecuperar().has(a.ruta)).length ?? 0,
  );
  protected readonly todosARecuperar = computed(() => {
    const total = this.stashActual()?.archivos.length ?? 0;
    return total > 0 && this.cuantosARecuperar() === total;
  });
  /** Algún archivo elegido del stash tiene cambios locales: se reemplazan al recuperar. */
  protected readonly pisaLocales = computed(() => {
    const locales = new Set(this.cambios().map((a) => a.ruta));
    return [...this.aRecuperar()].some((ruta) => locales.has(ruta));
  });
  /** Un archivo por ruta: Git lo lista dos veces si tiene una parte preparada y otra no. */
  protected readonly cambios = computed<ArchivoCambiado[]>(() => {
    const porRuta = new Map<string, ArchivoCambiado>();
    for (const a of this.estado()?.archivos ?? []) {
      const previo = porRuta.get(a.ruta);
      const cifras = previo ? sumarCifras([previo, a]) : null;
      porRuta.set(
        a.ruta,
        previo
          ? {
              ...(previo.staged ? a : previo),
              staged: previo.staged || a.staged,
              protegido: previo.protegido || a.protegido,
              agregadas: cifras?.agregadas,
              quitadas: cifras?.quitadas,
            }
          : a,
      );
    }
    return [...porRuta.values()];
  });
  protected readonly cuantosElegidos = computed(
    () => this.cambios().filter((a) => this.elegidos().has(a.ruta)).length,
  );
  protected readonly todosElegidos = computed(
    () => this.cambios().length > 0 && this.cuantosElegidos() === this.cambios().length,
  );
  protected readonly archivoEnFoco = computed(
    () => this.cambios().find((a) => a.ruta === this.foco()) ?? null,
  );
  protected readonly hayCambios = computed(() => this.cambios().length > 0);
  protected readonly descartables = computed(() => this.cambios().filter((a) => !a.protegido));
  protected readonly cuantosMarcados = computed(
    () => this.descartables().filter((a) => this.marcados().has(a.ruta)).length,
  );
  protected readonly todosMarcados = computed(
    () => this.descartables().length > 0 && this.cuantosMarcados() === this.descartables().length,
  );

  protected readonly fechaCorta = fechaCorta;
  protected readonly textoArchivos = textoArchivos;

  constructor() {
    const registro = inject(RegistroComandos);
    const quitar = registro.registrar(
      comandosStash(this.servicio, () => this.store.actual() !== null),
    );
    inject(DestroyRef).onDestroy(quitar);

    // Colores de sintaxis de los diffs (misma gramática que el editor de Archivos).
    effect((limpiar) => {
      const lineas = this.lineas();
      const ruta = untracked(this.rutaElegida);
      this.coloresStash.set(null);
      if (!lineas.length || !ruta) return;
      const filas: FilaResaltable[] = lineas.map((l) => ({
        tipo: l.tipo === 'hunk' ? 'bloque' : l.tipo === 'meta' ? 'otra' : l.tipo,
        texto: l.tipo === 'hunk' || l.tipo === 'meta' ? l.texto : l.texto.slice(1),
      }));
      limpiar(resaltarAlLlegar(filas, ruta, (colores) => this.coloresStash.set(colores)));
    });
    effect((limpiar) => {
      const diff = this.diffLocal();
      const ruta = untracked(this.foco);
      this.coloresLocal.set(null);
      if (!diff || diff.aviso || !ruta) return;
      const filas: FilaResaltable[] = [];
      const ids: number[] = [];
      for (const bloque of diff.bloques) {
        filas.push({ tipo: 'bloque', texto: bloque.titulo });
        ids.push(-1);
        for (const linea of bloque.lineas) {
          filas.push({
            tipo: linea.tipo === '+' ? 'add' : linea.tipo === '-' ? 'del' : 'ctx',
            texto: linea.texto,
          });
          ids.push(linea.id);
        }
      }
      limpiar(
        resaltarAlLlegar(filas, ruta, (colores) => {
          const mapa = new Map<number, TokenLinea[]>();
          colores.forEach((trozos, i) => {
            if (trozos && ids[i] >= 0) mapa.set(ids[i], trozos);
          });
          this.coloresLocal.set(mapa);
        }),
      );
    });

    // Carga al abrir y cuando cambian los stashes o los archivos del disco.
    const cambio = this.eventos.de('stash', 'arbol');
    effect(() => {
      const abierto = this.abierto();
      const repo = this.repo();
      cambio();
      if (abierto) {
        if (!this.abiertoAnterior) {
          if (document.activeElement instanceof HTMLElement)
            this.focoPrevio = document.activeElement;
          queueMicrotask(() =>
            this.dialogo()
              ?.nativeElement.querySelector<HTMLElement>('button:not([disabled])')
              ?.focus(),
          );
        }
        if (repo) untracked(() => void this.cargar());
      } else {
        const previo = this.focoPrevio;
        this.focoPrevio = null;
        if (previo?.isConnected && this.dialogo()?.nativeElement.contains(document.activeElement))
          queueMicrotask(() => previo.focus());
      }
      this.abiertoAnterior = abierto;
    });
  }

  protected cerrar(): void {
    this.servicio.cerrar();
    this.reiniciar();
  }

  protected alEscape(): void {
    if (!this.abierto()) return;
    if (this.confirmar() || this.renombrando() !== null) {
      this.confirmar.set(null);
      this.renombrando.set(null);
    } else {
      this.cerrar();
    }
  }

  protected irA(pestana: PestanaStash): void {
    this.servicio.pestana.set(pestana);
    this.confirmar.set(null);
    this.renombrando.set(null);
    this.error.set(null);
    this.aviso.set(null);
  }

  protected tecladoPestanas(evento: KeyboardEvent, actual: PestanaStash): void {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(evento.key)) return;
    evento.preventDefault();
    // Descartar no tiene pestañas: solo se alterna entre Guardar y Guardados.
    const destino =
      evento.key === 'Home'
        ? 'guardar'
        : evento.key === 'End'
          ? 'guardados'
          : actual === 'guardar'
            ? 'guardados'
            : 'guardar';
    this.irA(destino);
    setTimeout(() =>
      this.dialogo()
        ?.nativeElement.querySelector<HTMLElement>(`[role="tab"][aria-selected="true"]`)
        ?.focus(),
    );
  }

  // ---- carga ----

  private reiniciar(): void {
    this.error.set(null);
    this.aviso.set(null);
    this.confirmar.set(null);
    this.renombrando.set(null);
    this.marcados.set(new Set());
    this.elegidos.set(new Set());
    this.nombre.set('');
    this.foco.set(null);
    this.diffLocal.set(null);
    this.errorLocal.set(null);
  }

  private async cargar(): Promise<void> {
    const repo = this.repo();
    if (!repo) return;
    try {
      this.stashes.set(await this.ipc.call<StashGuardado[]>('git_stash_listar', { repo: repo.id }));
    } catch (e) {
      this.error.set(ErrorArgos.desde(e).message);
    }
    try {
      const estado = await this.ipc.call<EstadoGit>('git_estado', { repo: repo.id });
      this.estado.set(estado);
      const rutas = this.cambios().map((a) => a.ruta);
      const vigentes = new Set(rutas);
      const pre = this.servicio.tomarPreseleccion();
      if (pre !== undefined) {
        // Recién abierto: Guardar llega con todo marcado y Descartar sin nada, salvo que
        // se haya abierto desde el menú de un archivo.
        const elegidas = (pre ?? []).filter((r) => vigentes.has(r));
        this.elegidos.set(new Set(pre ? elegidas : rutas));
        this.marcados.set(new Set(elegidas));
        if (!this.nombre()) this.nombre.set(estado.rama ? `WIP en ${estado.rama}` : 'WIP');
        const foco = elegidas[0] ?? rutas[0];
        if (foco) void this.enfocar(foco);
      } else {
        this.marcados.update((m) => new Set([...m].filter((r) => vigentes.has(r))));
        this.elegidos.update((m) => new Set([...m].filter((r) => vigentes.has(r))));
        const foco = this.foco();
        if (foco && !vigentes.has(foco)) {
          this.foco.set(null);
          this.diffLocal.set(null);
        }
      }
    } catch (e) {
      this.estado.set(null);
      this.error.set(ErrorArgos.desde(e).message);
    }
    this.ajustarSeleccion();
  }

  private ajustarSeleccion(): void {
    const lista = this.stashes();
    const actual = this.indice();
    if (lista.length === 0) {
      this.indice.set(null);
      this.rutaElegida.set(null);
      this.diff.set(null);
      return;
    }
    if (actual === null || !lista.some((s) => s.indice === actual)) {
      this.elegirStash(lista[0]);
    } else {
      const s = lista.find((x) => x.indice === actual);
      const ruta = this.rutaElegida();
      if (s && (!ruta || !s.archivos.some((a) => a.ruta === ruta))) this.elegirStash(s);
      else if (s) {
        const vigentes = new Set(s.archivos.map((a) => a.ruta));
        this.aRecuperar.update((m) => new Set([...m].filter((r) => vigentes.has(r))));
      }
    }
  }

  // ---- guardados ----

  protected elegirStash(s: StashGuardado): void {
    this.indice.set(s.indice);
    this.renombrando.set(null);
    this.confirmar.set(null);
    this.aRecuperar.set(new Set(s.archivos.map((a) => a.ruta)));
    const primero = s.archivos.find((a) => !a.protegido) ?? s.archivos[0];
    if (primero) void this.elegirArchivo(primero);
    else {
      this.rutaElegida.set(null);
      this.diff.set(null);
    }
  }

  protected async elegirArchivo(a: ArchivoStash): Promise<void> {
    const repo = this.repo();
    const s = this.stashActual();
    this.rutaElegida.set(a.ruta);
    this.diff.set(null);
    this.errorDiff.set(null);
    if (!repo || !s) return;
    if (a.protegido) {
      this.errorDiff.set('Archivo protegido: Argos no lee su contenido.');
      return;
    }
    const pedido = ++this.pedidoDiff;
    try {
      const diff = await this.ipc.call<DiffStash>('git_stash_diff', {
        repo: repo.id,
        indice: s.indice,
        ruta: a.ruta,
      });
      if (pedido === this.pedidoDiff) this.diff.set(diff);
    } catch (e) {
      if (pedido === this.pedidoDiff) this.errorDiff.set(ErrorArgos.desde(e).message);
    }
  }

  protected elegir(ruta: string, elegido: boolean): void {
    this.elegidos.update((m) => {
      const nuevo = new Set(m);
      if (elegido) nuevo.add(ruta);
      else nuevo.delete(ruta);
      return nuevo;
    });
    void this.enfocar(ruta);
  }

  protected elegirTodos(elegido: boolean): void {
    this.elegidos.set(elegido ? new Set(this.cambios().map((a) => a.ruta)) : new Set());
  }

  /** Muestra el diff local del archivo, sin leer nunca un protegido. */
  protected async enfocar(ruta: string): Promise<void> {
    const repo = this.repo();
    this.foco.set(ruta);
    this.diffLocal.set(null);
    this.errorLocal.set(null);
    const archivo = this.cambios().find((a) => a.ruta === ruta);
    if (!repo || !archivo) return;
    if (archivo.protegido) {
      this.errorLocal.set('Archivo protegido: Argos no lee su contenido.');
      return;
    }
    // El diff frente a `HEAD`: todo el cambio del archivo, preparado o no.
    const pedido = ++this.pedidoLocal;
    try {
      const diff = await this.ipc.call<DiffGit>('git_diff', { repo: repo.id, ruta });
      if (pedido === this.pedidoLocal) this.diffLocal.set(diff);
    } catch (e) {
      if (pedido === this.pedidoLocal) this.errorLocal.set(ErrorArgos.desde(e).message);
    }
  }

  protected guardar(): void {
    const repo = this.repo();
    if (!repo) return;
    const elegidos = this.cambios().filter((a) => this.elegidos().has(a.ruta));
    if (elegidos.length === 0) return;
    const nombre = this.nombre().trim();
    const todos = elegidos.length === this.cambios().length;
    void this.ejecutar(
      () =>
        this.ipc.call('git_stash_guardar', {
          repo: repo.id,
          nombre,
          incluirNoSeguidos: elegidos.some((a) => a.estado === '?'),
          rutas: todos ? null : elegidos.map((a) => a.ruta),
        }),
      nombre ? `Guardado en stash: ${nombre}` : 'Cambios guardados en stash',
      ['stash', 'arbol', 'indice'],
    ).then((ok) => {
      // Como en la maqueta, guardar cierra el diálogo y los archivos salen de Cambios.
      if (ok) this.cerrar();
    });
  }

  protected elegirRecuperar(ruta: string, elegido: boolean): void {
    this.aRecuperar.update((m) => {
      const nuevo = new Set(m);
      if (elegido) nuevo.add(ruta);
      else nuevo.delete(ruta);
      return nuevo;
    });
    this.confirmar.set(null);
  }

  protected elegirTodosARecuperar(elegido: boolean): void {
    const s = this.stashActual();
    this.aRecuperar.set(elegido && s ? new Set(s.archivos.map((a) => a.ruta)) : new Set());
    this.confirmar.set(null);
  }

  /**
   * Recupera los archivos marcados. Con todos, es el `apply` o `pop` de Git; con
   * algunos, Rust aplica esos archivos y, en un pop, rehace el stash con el resto.
   */
  protected recuperar(mantener: boolean, reemplazar = false): void {
    const repo = this.repo();
    const s = this.stashActual();
    const n = this.cuantosARecuperar();
    if (!repo || !s || n === 0) return;
    const parcial = n < s.archivos.length;
    const rutas = s.archivos.filter((a) => this.aRecuperar().has(a.ruta)).map((a) => a.ruta);
    this.mantenerPendiente = mantener;
    const exito = parcial
      ? mantener
        ? `Recuperados ${textoArchivos(n)}; el stash se conserva`
        : `Recuperados ${textoArchivos(n)}; el resto sigue en el stash`
      : mantener
        ? 'Recuperado; el stash se conserva'
        : 'Recuperado y quitado de la lista';
    void this.ejecutar(
      async () => {
        await this.ipc.call('git_stash_recuperar', {
          repo: repo.id,
          indice: s.indice,
          mantener,
          reemplazar,
          ...(parcial ? { rutas } : {}),
        });
        // Un pop parcial rehace el stash y lo deja primero en la lista.
        if (parcial && !mantener) this.indice.set(null);
      },
      exito,
      ['stash', 'arbol', 'indice'],
      (e) => {
        if ((e.codigo as string) === 'cambios_locales') {
          this.motivoReemplazo.set(e.message);
          this.confirmar.set('reemplazar');
          return true;
        }
        return false;
      },
    );
  }

  protected confirmarReemplazo(): void {
    this.confirmar.set(null);
    this.recuperar(this.mantenerPendiente, true);
  }

  protected empezarRenombre(): void {
    this.renombrando.set(this.stashActual()?.nombre ?? '');
  }

  protected renombrar(): void {
    const repo = this.repo();
    const s = this.stashActual();
    const nuevo = (this.renombrando() ?? '').trim();
    if (!repo || !s || !nuevo) return;
    this.renombrando.set(null);
    this.indice.set(null); // el renombrado pasa a la primera posición
    void this.ejecutar(
      () =>
        this.ipc.call('git_stash_renombrar', { repo: repo.id, indice: s.indice, nombre: nuevo }),
      'Stash renombrado',
      ['stash'],
    );
  }

  protected eliminar(): void {
    const repo = this.repo();
    const s = this.stashActual();
    if (!repo || !s) return;
    this.confirmar.set(null);
    void this.ejecutar(
      () => this.ipc.call('git_stash_eliminar', { repo: repo.id, indice: s.indice }),
      `Stash eliminado: ${s.nombre}`,
      ['stash'],
    );
  }

  // ---- descartar ----

  protected marcar(ruta: string, marcado: boolean): void {
    this.marcados.update((m) => {
      const nuevo = new Set(m);
      if (marcado) nuevo.add(ruta);
      else nuevo.delete(ruta);
      return nuevo;
    });
    this.confirmar.set(null);
    void this.enfocar(ruta);
  }

  protected marcarTodos(marcado: boolean): void {
    this.marcados.set(marcado ? new Set(this.descartables().map((a) => a.ruta)) : new Set());
    this.confirmar.set(null);
  }

  protected descartar(): void {
    const repo = this.repo();
    if (!repo) return;
    const rutas = this.descartables()
      .filter((a) => this.marcados().has(a.ruta))
      .map((a) => a.ruta);
    if (rutas.length === 0) return;
    this.confirmar.set(null);
    void this.ejecutar(
      () => this.ipc.call<ResultadoDescarte>('git_descartar', { repo: repo.id, rutas }),
      rutas.length === 1 ? 'Cambios descartados' : `Se descartaron ${rutas.length} archivos`,
      ['arbol', 'indice'],
    ).then((ok) => {
      if (!ok) return;
      this.marcados.set(new Set());
      // Como en la maqueta, descartar cierra el diálogo; el resultado queda en Cambios.
      this.cerrar();
    });
  }

  // ---- común ----

  /**
   * Corre una operación que modifica el repo. Al terminar avisa al módulo para
   * que los demás componentes recarguen lo que `que` toca. `manejar` puede
   * atender un error esperado.
   */
  private async ejecutar(
    operacion: () => Promise<unknown>,
    exito: string,
    que: readonly QueCambio[],
    manejar?: (e: ErrorArgos) => boolean,
  ): Promise<boolean> {
    const repo = this.repo();
    if (!repo) return false;
    this.ocupado.set(true);
    this.error.set(null);
    this.aviso.set(null);
    try {
      await operacion();
      this.aviso.set(exito);
      this.eventos.avisar(repo.id, que);
      await this.cargar();
      return true;
    } catch (e) {
      const error = ErrorArgos.desde(e);
      if (!manejar?.(error)) this.error.set(error.message);
      // Un conflicto deja cambios en el árbol aunque falle: el resto del módulo debe enterarse.
      if ((error.codigo as string) === 'conflicto') this.eventos.avisar(repo.id, que);
      return false;
    } finally {
      this.ocupado.set(false);
    }
  }

  protected estadoClase(estado: string): string {
    return `est est-${estado === '?' ? 'n' : estado.toLowerCase()}`;
  }

  protected nombreDe(ruta: string): string {
    return ruta.slice(ruta.lastIndexOf('/') + 1);
  }

  protected carpetaDe(ruta: string): string {
    const i = ruta.lastIndexOf('/');
    return i < 0 ? '' : ruta.slice(0, i + 1);
  }
}

/**
 * Resalta `filas` cuando carga el motor del editor y entrega los colores a
 * `listo`. Devuelve la función que los descarta si el diff cambió antes.
 */
function resaltarAlLlegar(
  filas: FilaResaltable[],
  ruta: string,
  listo: (colores: (TokenLinea[] | null)[]) => void,
): () => void {
  // Con el motor ya cargado se colorea antes de pintar: sin parpadeo.
  const resaltador = resaltadoListo();
  if (resaltador) {
    listo(resaltarDiff(filas, ruta, resaltador));
    return () => undefined;
  }
  let vigente = true;
  void cargarResaltado().then(
    (resaltar) => {
      if (vigente) listo(resaltarDiff(filas, ruta, resaltar));
    },
    // Sin el motor del editor, el diff se queda plano.
    () => undefined,
  );
  return () => {
    vigente = false;
  };
}
