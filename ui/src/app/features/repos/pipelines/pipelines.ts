import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  ElementRef,
  inject,
  output,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { IpcService } from '../../../core/ipc/ipc.service';
import { Icono } from '../../../shared/ui/icono/icono';
import { mensajeJ, registrarComandoJ } from '../pull-requests/comandos-j';
import { ReposEventos } from '../repos-eventos';
import { ReposStore } from '../repos.store';
import { EstadoPipeline as Estado, EstadoPipelineIcono, NOMBRES_ESTADO } from './estado-pipeline';

interface Ejecucion {
  id: number;
  nombre: string;
  numero: string;
  rama: string;
  commit: string;
  fecha: string;
  disparador: string;
  solicitante: string;
  estado: Estado;
}

interface Lista {
  proveedor: string;
  ejecuciones: Ejecucion[];
  limitada: boolean;
}

interface Nodo {
  id: string;
  padre: string | null;
  nombre: string;
  tipo: string;
  estado: Estado;
  inicio: string | null;
  fin: string | null;
  tieneLog: boolean;
}

interface Detalle {
  ejecucion: Ejecucion;
  nodos: Nodo[];
}

interface Log {
  texto: string;
  truncado: boolean;
}

/** Cómo se ve la fila: la etapa es una franja, el trabajo agrupa y la tarea muestra su log. */
type ClaseFila = 'etapa' | 'trabajo' | 'tarea';

interface Fila {
  nodo: Nodo;
  nivel: number;
  clase: ClaseFila;
  tieneHijos: boolean;
  expandido: boolean;
  duracion: string;
}

const FECHA = new Intl.DateTimeFormat('es-PE', { dateStyle: 'short', timeStyle: 'short' });

function claseDe(nodo: Nodo): ClaseFila {
  if (nodo.tipo === 'Etapa') return 'etapa';
  return nodo.tipo === 'Trabajo' || nodo.tipo === 'Fase' ? 'trabajo' : 'tarea';
}

/** Duración como la muestra Azure DevOps: `<1s`, `42s`, `5m 13s`, `1h 4m`. */
export function duracion(inicio: string | null, fin: string | null): string {
  if (!inicio || !fin) return '';
  const ms = Date.parse(fin) - Date.parse(inicio);
  if (!Number.isFinite(ms) || ms < 0) return '';
  if (ms < 1000) return '<1s';
  const segundos = Math.floor(ms / 1000);
  const horas = Math.floor(segundos / 3600);
  const minutos = Math.floor((segundos % 3600) / 60);
  if (horas) return `${horas}h ${minutos}m`;
  return minutos ? `${minutos}m ${segundos % 60}s` : `${segundos}s`;
}

@Component({
  selector: 'ar-pipelines',
  imports: [Icono, EstadoPipelineIcono],
  templateUrl: './pipelines.html',
  styleUrls: ['../pull-requests/dialogo-repos.scss', './pipelines.scss'],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Pipelines {
  private readonly ipc = inject(IpcService);
  private readonly eventos = inject(ReposEventos);
  private readonly store = inject(ReposStore);
  readonly mostrar = output<void>();
  readonly configurar = output<void>();
  readonly salir = output<void>();
  private readonly dialogo = viewChild.required<ElementRef<HTMLDialogElement>>('dialogo');
  private turno = 0;
  private turnoLog = 0;
  private sesion = 0;

  protected readonly repo = this.store.actual;
  protected readonly abierta = signal(false);
  protected readonly lista = signal<Lista | null>(null);
  protected readonly seleccion = signal<Ejecucion | null>(null);
  protected readonly detalle = signal<Detalle | null>(null);
  protected readonly nodo = signal<Nodo | null>(null);
  protected readonly log = signal<Log | null>(null);
  protected readonly lineas = computed(() =>
    this.log()?.texto ? (this.log()?.texto.split('\n') ?? []) : [],
  );
  protected readonly cargando = signal(false);
  protected readonly leyendo = signal(false);
  protected readonly error = signal('');
  protected readonly errorLog = signal('');
  protected readonly rama = signal('');
  protected readonly commit = signal('');
  protected readonly actualizada = signal<Date | null>(null);
  protected readonly fallidas = computed(
    () => this.lista()?.ejecuciones.filter((e) => e.estado === 'fallida').length ?? 0,
  );
  protected readonly colapsados = signal<ReadonlySet<string>>(new Set());
  protected readonly filas = computed(() => {
    const nodos = this.detalle()?.nodos ?? [];
    const ids = new Set(nodos.map((n) => n.id));
    const hijos = new Map<string | null, Nodo[]>();
    for (const nodo of nodos) {
      const padre = nodo.padre && ids.has(nodo.padre) ? nodo.padre : null;
      const familia = hijos.get(padre) ?? [];
      familia.push(nodo);
      hijos.set(padre, familia);
    }
    const colapsados = this.colapsados();
    const filas: Fila[] = [];
    const vistos = new Set<string>();
    function agregar(nodo: Nodo, nivel: number): void {
      if (vistos.has(nodo.id)) return;
      vistos.add(nodo.id);
      const descendientes = hijos.get(nodo.id) ?? [];
      // Como en Azure DevOps, la fase no se ve: sus trabajos quedan en su lugar.
      // Una fase sin trabajos (la de una etapa omitida) se muestra como trabajo.
      if (nodo.tipo === 'Fase' && descendientes.length) {
        for (const hijo of descendientes) agregar(hijo, nivel);
        return;
      }
      const expandido = !colapsados.has(nodo.id);
      filas.push({
        nodo,
        nivel,
        clase: claseDe(nodo),
        tieneHijos: !!descendientes.length,
        expandido,
        duracion: duracion(nodo.inicio, nodo.fin),
      });
      if (expandido) for (const hijo of descendientes) agregar(hijo, nivel + 1);
    }
    for (const raiz of hijos.get(null) ?? []) agregar(raiz, 0);
    return filas;
  });
  /** Arriba del árbol: cuántas tareas hay, cuántas fallaron y cuánto duró la ejecución. */
  protected readonly resumenArbol = computed(() => {
    const nodos = this.detalle()?.nodos ?? [];
    const tareas = nodos.filter((n) => claseDe(n) === 'tarea');
    const inicios = nodos
      .map((n) => n.inicio)
      .filter((v): v is string => !!v)
      .sort();
    const fines = nodos
      .map((n) => n.fin)
      .filter((v): v is string => !!v)
      .sort();
    return {
      tareas: tareas.length,
      fallidas: tareas.filter((n) => n.estado === 'fallida').length,
      duracion: duracion(inicios[0] ?? null, fines.at(-1) ?? null),
    };
  });
  protected readonly duracion = duracion;

  protected readonly estados = NOMBRES_ESTADO;

  constructor() {
    registrarComandoJ('pipelines', 'Ver pipelines', () => this.abrir());
    let anterior: string | undefined;
    // Solo un push o un commit pueden lanzar pipelines; y solo si el diálogo está abierto.
    const avisos = this.eventos.de('remoto', 'commits');
    effect(() => {
      const id = this.repo()?.id;
      const cambio = avisos();
      untracked(() => {
        if (anterior !== id) {
          anterior = id;
          this.cerrar();
        } else if (this.abierta() && cambio.version && cambio.repo === id) {
          this.actualizar();
        }
      });
    });
  }

  activar(): void {
    if (this.dialogo().nativeElement.open) this.mostrar.emit();
    else this.abrir();
  }

  protected abrir(): void {
    const dialogo = this.dialogo().nativeElement;
    // Manda el `<dialog>`, no la señal: si se cerró por otra vía o la vista se
    // recargó con el diálogo abierto, la señal queda en `true` y el botón no abría.
    if (!this.repo() || dialogo.open) return;
    this.cerrar();
    this.abierta.set(true);
    dialogo.open = true;
    this.mostrar.emit();
    requestAnimationFrame(() => {
      if (dialogo.open) dialogo.querySelector<HTMLElement>('[data-foco]')?.focus();
    });
    void this.cargarLista();
  }

  protected cancelar(evento: Event): void {
    evento.preventDefault();
    this.cerrar();
  }

  protected cerrar(): void {
    if (!this.abierta()) return;
    this.sesion++;
    this.turno++;
    this.turnoLog++;
    this.abierta.set(false);
    this.dialogo().nativeElement.open = false;
    this.salir.emit();
    this.seleccion.set(null);
    this.detalle.set(null);
    this.nodo.set(null);
    this.lista.set(null);
    this.actualizada.set(null);
    this.rama.set('');
    this.commit.set('');
  }

  protected actualizar(): void {
    const ejecucion = this.seleccion();
    if (ejecucion) void this.verDetalle(ejecucion);
    else void this.cargarLista();
  }

  protected async cargarLista(): Promise<void> {
    const repo = this.repo()?.id;
    if (!repo) return;
    const turno = ++this.turno;
    this.cargando.set(true);
    this.error.set('');
    try {
      const lista = await this.ipc.call<Lista>('pipelines_listar', {
        repo,
        filtros: { rama: this.rama().trim() || null, commit: this.commit().trim() || null },
      });
      if (this.turno === turno) {
        this.lista.set(lista);
        this.actualizada.set(new Date());
      }
    } catch (error) {
      if (this.turno === turno) this.error.set(mensajeJ(error));
    } finally {
      if (this.turno === turno) this.cargando.set(false);
    }
  }

  protected async verDetalle(ejecucion: Ejecucion): Promise<void> {
    const repo = this.repo()?.id;
    if (!repo) return;
    const turno = ++this.turno;
    this.turnoLog++;
    const mismo = this.seleccion()?.id === ejecucion.id;
    if (!mismo) {
      this.detalle.set(null);
      this.nodo.set(null);
      this.log.set(null);
      this.errorLog.set('');
      this.leyendo.set(false);
      this.colapsados.set(new Set());
    }
    this.seleccion.set(ejecucion);
    this.cargando.set(true);
    this.error.set('');
    try {
      const detalle = await this.ipc.call<Detalle>('pipelines_detalle', {
        repo,
        ejecucion: ejecucion.id,
      });
      if (this.turno !== turno) return;
      this.detalle.set(detalle);
      const disponibles = detalle.nodos.filter((n) => n.tieneLog);
      const nodo =
        detalle.nodos.find((n) => n.id === this.nodo()?.id) ??
        disponibles.find((n) => n.estado === 'fallida' || n.estado === 'enCurso') ??
        disponibles[0];
      if (nodo) void this.verLog(nodo);
    } catch (error) {
      if (this.turno === turno) this.error.set(mensajeJ(error));
    } finally {
      if (this.turno === turno) this.cargando.set(false);
    }
  }

  protected volver(): void {
    this.turno++;
    this.turnoLog++;
    this.seleccion.set(null);
    this.detalle.set(null);
    this.error.set('');
    this.cargando.set(false);
  }

  protected alternar(id: string): void {
    const siguiente = new Set(this.colapsados());
    if (siguiente.has(id)) siguiente.delete(id);
    else siguiente.add(id);
    this.colapsados.set(siguiente);
  }

  protected async verLog(nodo: Nodo): Promise<void> {
    const repo = this.repo()?.id;
    const ejecucion = this.seleccion()?.id;
    if (!repo || !ejecucion) return;
    const turno = ++this.turnoLog;
    this.nodo.set(nodo);
    this.log.set(null);
    this.errorLog.set('');
    this.leyendo.set(nodo.tieneLog);
    if (!nodo.tieneLog) return;
    try {
      const log = await this.ipc.call<Log>('pipelines_log', { repo, ejecucion, nodo: nodo.id });
      if (this.turnoLog === turno) this.log.set(log);
    } catch (error) {
      if (this.turnoLog === turno) this.errorLog.set(mensajeJ(error));
    } finally {
      if (this.turnoLog === turno) this.leyendo.set(false);
    }
  }

  protected async abrirEnProveedor(ejecucion: number, nodo: string | null = null): Promise<void> {
    const repo = this.repo()?.id;
    if (!repo) return;
    const sesion = this.sesion;
    try {
      await this.ipc.call('pipelines_abrir', { repo, ejecucion, nodo });
    } catch (error) {
      if (this.sesion === sesion) this.error.set(mensajeJ(error));
    }
  }

  protected fecha(valor: string | Date | null): string {
    if (!valor) return '';
    const fecha = new Date(valor);
    return Number.isFinite(fecha.getTime()) ? FECHA.format(fecha) : '';
  }
}
