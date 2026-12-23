import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';
import { IpcService } from '../../core/ipc/ipc.service';
import { ErrorArgos } from '../../core/ipc/tipos';
import { WorkspacesService } from '../../core/workspaces/workspaces.service';
import { Repo } from './tipos';

const CLAVE_REPO = 'argos.repo.';
type VistaRepo = 'cambios' | 'historial';

interface PestanasWorkspace {
  abiertas: Map<string, VistaRepo>;
  activa: string | null;
}

/** Lo que Cambios sabe del repo y la cabecera necesita: contador de la pestaña y aviso de rama protegida. */
export interface ResumenCambios {
  repo: string;
  archivos: number;
  rama: string | null;
  protegida: boolean;
  porSubir: number;
}

/**
 * Repositorios del workspace activo y cuál está seleccionado. Todos los
 * componentes del módulo Repos leen `actual()`; solo el lote F lo llena.
 * Carga al cambiar de workspace y recuerda el repositorio elegido en cada uno.
 */
@Injectable({ providedIn: 'root' })
export class ReposStore {
  private readonly ipc = inject(IpcService);
  private readonly workspaces = inject(WorkspacesService);
  private readonly sesiones = new Map<string, PestanasWorkspace>();
  private workspaceCargado: string | null = null;
  private readonly idsAbiertos = signal<string[]>([]);

  readonly repos = signal<Repo[]>([]);
  readonly pestanas = computed(() => {
    const porId = new Map(this.repos().map((repo) => [repo.id, repo]));
    return this.idsAbiertos().flatMap((id) => {
      const repo = porId.get(id);
      return repo ? [repo] : [];
    });
  });
  readonly actualId = signal<string | null>(null);
  readonly actual = computed(() => this.repos().find((r) => r.id === this.actualId()) ?? null);
  readonly cargando = signal(false);
  readonly error = signal<string | null>(null);
  /** Vista del módulo: Cambios o Historial. */
  readonly vista = signal<VistaRepo>('cambios');
  /** Lo publica Cambios cada vez que lee el estado del repo. */
  private readonly resumenes = signal(new Map<string, ResumenCambios>());
  readonly resumen = computed(() => this.resumenDe(this.actualId() ?? ''));

  resumenDe(repo: string): ResumenCambios | null {
    return this.resumenes().get(repo) ?? null;
  }

  guardarResumen(resumen: ResumenCambios): void {
    this.resumenes.update((actual) => new Map(actual).set(resumen.repo, resumen));
  }

  /** Descarta respuestas de una carga anterior si el workspace cambió mientras tanto. */
  private version = 0;

  constructor() {
    effect(() => {
      const id = this.workspaces.actual()?.id ?? null;
      untracked(() => void this.cargar(id));
    });
  }

  seleccionar(id: string): void {
    const ws = this.workspaceCargado;
    if (!ws || this.workspaces.actual()?.id !== ws || !this.repos().some((r) => r.id === id))
      return;
    const sesion = this.sesiones.get(ws) ?? { abiertas: new Map(), activa: null };
    this.sesiones.set(ws, sesion);
    this.guardarVista(sesion);
    if (!sesion.abiertas.has(id)) sesion.abiertas.set(id, 'cambios');
    sesion.activa = id;
    this.mostrar(sesion);
    this.recordar(id);
  }

  cerrarPestana(id: string): void {
    const sesion = this.sesionActiva();
    if (!sesion?.abiertas.has(id)) return;
    if (sesion.activa === id) {
      const abiertas = [...sesion.abiertas.keys()];
      const indice = abiertas.indexOf(id);
      sesion.activa = abiertas[indice + 1] ?? abiertas[indice - 1] ?? null;
      if (sesion.activa) this.recordar(sesion.activa);
    } else {
      this.guardarVista(sesion);
    }
    sesion.abiertas.delete(id);
    this.resumenes.update((actual) => {
      const restantes = new Map(actual);
      restantes.delete(id);
      return restantes;
    });
    this.mostrar(sesion);
  }

  private sesionActiva(): PestanasWorkspace | undefined {
    return this.workspaceCargado ? this.sesiones.get(this.workspaceCargado) : undefined;
  }

  private guardarVista(sesion: PestanasWorkspace | undefined): void {
    if (sesion?.activa && sesion.activa === this.actualId() && sesion.abiertas.has(sesion.activa)) {
      sesion.abiertas.set(sesion.activa, this.vista());
    }
  }

  private mostrar(sesion: PestanasWorkspace | undefined): void {
    this.idsAbiertos.set([...(sesion?.abiertas.keys() ?? [])]);
    this.actualId.set(sesion?.activa ?? null);
    this.vista.set((sesion?.activa ? sesion.abiertas.get(sesion.activa) : undefined) ?? 'cambios');
  }

  /** Vuelve a pedir la lista de repositorios del workspace activo. */
  async recargar(): Promise<void> {
    await this.cargar(this.workspaces.actual()?.id ?? null);
  }

  /** Busca repositorios en el workspace y agrega los nuevos. */
  async detectar(): Promise<void> {
    const ws = this.workspaces.actual()?.id;
    if (!ws) return;
    await this.operar(ws, async () => {
      const lista = await this.ipc.call<Repo[]>(
        'repos_detectar',
        { workspace: ws },
        (l) => `${l.length} repositorios`,
      );
      if (this.workspaces.actual()?.id === ws) this.aplicar(ws, lista);
    });
  }

  /** Agrega un repositorio; sin `ruta`, Rust abre el selector del sistema. */
  async agregar(ruta?: string): Promise<void> {
    const ws = this.workspaces.actual()?.id;
    if (!ws) return;
    await this.operar(ws, async () => {
      const repo = await this.ipc.call<Repo | null>(
        'repos_agregar',
        { workspace: ws, ruta: ruta ?? null },
        (r) => r?.nombre ?? 'cancelado',
      );
      if (!repo || this.workspaces.actual()?.id !== ws) return;
      this.repos.update((l) => (l.some((r) => r.id === repo.id) ? l : [...l, repo]));
      this.seleccionar(repo.id);
    });
  }

  /** Saca el repositorio de la lista. No borra nada del disco. */
  async quitar(id: string): Promise<void> {
    const ws = this.workspaces.actual()?.id;
    if (!ws) return;
    await this.operar(ws, async () => {
      await this.ipc.call('repos_quitar', { repo: id });
      if (this.workspaces.actual()?.id !== ws) return;
      this.aplicar(
        ws,
        this.repos().filter((r) => r.id !== id),
      );
      const actual = this.actualId();
      if (actual) this.recordar(actual);
      else if (!this.repos().length) this.olvidar(ws);
    });
  }

  private async cargar(ws: string | null): Promise<void> {
    const version = ++this.version;
    this.error.set(null);
    // Al cambiar de workspace no se muestran los repos del anterior mientras carga.
    if (this.workspaceCargado !== ws) {
      this.guardarVista(this.sesionActiva());
      this.workspaceCargado = ws;
      this.repos.set([]);
      this.mostrar(undefined);
    }
    if (!ws) {
      this.cargando.set(false);
      return;
    }
    this.cargando.set(true);
    try {
      const lista = await this.ipc.call<Repo[]>(
        'repos_listar',
        { workspace: ws },
        (l) => `${l.length} repositorios`,
      );
      if (version === this.version && this.workspaces.actual()?.id === ws) this.aplicar(ws, lista);
    } catch (e) {
      if (version === this.version && this.workspaces.actual()?.id === ws) {
        this.guardarVista(this.sesionActiva());
        this.repos.set([]);
        this.mostrar(undefined);
        this.error.set(ErrorArgos.desde(e).message);
      }
    } finally {
      if (version === this.version) this.cargando.set(false);
    }
  }

  private async operar(ws: string, accion: () => Promise<void>): Promise<void> {
    this.error.set(null);
    this.cargando.set(true);
    try {
      await accion();
    } catch (e) {
      if (this.workspaces.actual()?.id === ws) this.error.set(ErrorArgos.desde(e).message);
    } finally {
      // Si cambió el workspace, la carga nueva es la dueña del indicador.
      if (this.workspaces.actual()?.id === ws) this.cargando.set(false);
    }
  }

  /** Ajusta las pestañas al catálogo y elige una inicial para los workspaces nuevos. */
  private aplicar(ws: string, lista: Repo[]): void {
    if (this.workspaceCargado !== ws) return;
    this.repos.set(lista);
    const sesion = this.sesionActiva();
    this.guardarVista(sesion);
    if (sesion) {
      const disponibles = new Set(lista.map((repo) => repo.id));
      for (const id of sesion.abiertas.keys()) {
        if (!disponibles.has(id)) sesion.abiertas.delete(id);
      }
      if (!sesion.activa || disponibles.has(sesion.activa)) {
        this.mostrar(sesion);
        return;
      }
      const siguiente = sesion.abiertas.keys().next().value ?? lista[0]?.id;
      if (siguiente) {
        this.seleccionar(siguiente);
      } else {
        this.sesiones.delete(ws);
        this.mostrar(undefined);
      }
      return;
    }
    const elegido = lista.find((r) => r.id === this.leerRecordado(ws)) ?? lista[0];
    if (elegido) this.seleccionar(elegido.id);
  }

  private recordar(id: string): void {
    const ws = this.repos().find((r) => r.id === id)?.workspace;
    if (!ws) return;
    try {
      localStorage.setItem(CLAVE_REPO + ws, id);
    } catch {
      // Sin almacenamiento: se recuerda solo durante la sesión.
    }
  }

  private olvidar(ws: string): void {
    try {
      localStorage.removeItem(CLAVE_REPO + ws);
    } catch {
      // Nada que olvidar.
    }
  }

  private leerRecordado(ws: string): string | null {
    try {
      return localStorage.getItem(CLAVE_REPO + ws);
    } catch {
      return null;
    }
  }
}
