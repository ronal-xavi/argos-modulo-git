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
import { NgTemplateOutlet } from '@angular/common';
import { IpcService } from '../../../core/ipc/ipc.service';
import { Icono } from '../../../shared/ui/icono/icono';
import { ReposEventos } from '../repos-eventos';
import { ReposStore } from '../repos.store';
import { mensajeJ, registrarComandoJ } from './comandos-j';

interface PullRequest {
  id: number;
  titulo: string;
  descripcion: string;
  origen: string;
  destino: string;
  estado: string;
  build: 'sinDatos' | 'correcto' | 'enCurso' | 'fallido';
  aprobaciones: number | null;
  workItems: number[];
}

interface ListaPr {
  proveedor: string;
  pullRequests: PullRequest[];
}

interface RamasPr {
  actual: string | null;
  origenes: string[];
  destinos: Record<string, string[]>;
}

interface Revision {
  conflictos: boolean;
  publicado: boolean;
  destino_publicado: boolean;
  cantidad: number;
  commits: { id: string; titulo: string }[];
  /** Archivos desde la base común; la lista llega recortada a 500. */
  cantidad_archivos?: number;
  archivos?: { estado: string; ruta: string }[];
}

/** Una línea con marca, como `mark` y `.prchk` de la maqueta. */
interface Verificacion {
  estado: 'ok' | 'bad' | 'run' | 'wait';
  texto: string;
  detalle?: string;
}

function plural(n: number, uno: string, varios: string): string {
  return `${n} ${n === 1 ? uno : varios}`;
}

interface Vinculo {
  id: number;
  verificado: boolean;
  mensaje: string;
}

interface Creado {
  id: number;
  proveedor: string;
  vinculos: Vinculo[];
}

const DESCRIPCION = `## Historia relacionada

## Descripción

## Cambios realizados

## Lista de validaciones mínimas

- [ ] Compila correctamente.
- [ ] Pruebas unitarias exitosas.
- [ ] Validado en Local / Validado en ambiente DEV.
- [ ] Sin credenciales en el código.
- [ ] Se verificaron vulnerabilidades.`;

@Component({
  selector: 'ar-pull-requests',
  imports: [Icono, NgTemplateOutlet],
  templateUrl: './pull-requests.html',
  styleUrls: ['./dialogo-repos.scss', './pull-requests.scss'],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class PullRequests {
  private readonly ipc = inject(IpcService);
  private readonly eventos = inject(ReposEventos);
  private readonly store = inject(ReposStore);
  readonly mostrar = output<void>();
  readonly configurar = output<void>();
  readonly salir = output<void>();
  private readonly dialogo = viewChild.required<ElementRef<HTMLDialogElement>>('dialogo');
  private listaTurno = 0;
  private revisionTurno = 0;
  private sesion = 0;

  protected readonly repo = this.store.actual;
  protected readonly vista = signal<'lista' | 'formulario' | null>(null);
  protected readonly lista = signal<ListaPr | null>(null);
  protected readonly seleccionado = signal<number | null>(null);
  protected readonly pr = computed(
    () =>
      this.lista()?.pullRequests.find((pr) => pr.id === this.seleccionado()) ??
      this.lista()?.pullRequests[0],
  );
  protected readonly ramas = signal<RamasPr | null>(null);
  protected readonly origen = signal('');
  protected readonly destino = signal('');
  protected readonly destinos = computed(() => this.ramas()?.destinos[this.origen()] ?? []);
  protected readonly revision = signal<Revision | null>(null);
  protected readonly titulo = signal('');
  protected readonly descripcion = signal(DESCRIPCION);
  protected readonly items = signal<number[]>([]);
  protected readonly itemError = signal('');
  protected readonly cargando = signal(false);
  protected readonly revisando = signal(false);
  protected readonly mutando = signal(false);
  protected readonly error = signal('');
  protected readonly resultado = signal<Creado | null>(null);
  /** Proveedor del workspace para el botón «Crear borrador en …» (`Azure` o `GitHub`). */
  protected readonly proveedorCorto = signal('');
  /** PR en borrador que espera confirmación para publicarse. */
  protected readonly porPublicar = signal<PullRequest | null>(null);
  protected readonly publicado = signal<number | null>(null);
  protected readonly pendientes = computed(() =>
    (this.resultado()?.vinculos ?? []).filter((vinculo) => !vinculo.verificado).map(({ id }) => id),
  );
  protected readonly puedeCrear = computed(() => {
    const revision = this.revision();
    return (
      !this.revisando() &&
      !this.mutando() &&
      !!this.titulo().trim() &&
      !!revision?.publicado &&
      revision.destino_publicado &&
      revision.cantidad > 0 &&
      !revision.conflictos
    );
  });
  /** Archivos sin commit de la rama actual (los publica Cambios); no entran en el PR. */
  protected readonly sinCommit = computed(() => {
    const resumen = this.store.resumen();
    const repo = this.repo()?.id;
    if (!resumen || resumen.repo !== repo || this.origen() !== this.ramas()?.actual) return 0;
    return resumen.archivos;
  });
  /** Revisión local del formulario: publicación, Gitflow, lo que entra, sin commit y conflictos. */
  protected readonly verificaciones = computed<Verificacion[]>(() => {
    const datos = this.revision();
    if (!datos) return [];
    const lista: Verificacion[] = [
      datos.publicado
        ? { estado: 'ok', texto: 'Origen al día con la referencia local de origin.' }
        : { estado: 'bad', texto: 'Publica los commits del origen y actualiza origin.' },
    ];
    if (!datos.destino_publicado) {
      lista.push({
        estado: 'bad',
        texto: 'El destino falta en las referencias locales de origin.',
      });
    }
    if (this.origen() === 'develop') lista.push({ estado: 'ok', texto: 'Paso a QA de Gitflow.' });
    const commits = plural(datos.cantidad, 'commit', 'commits');
    const archivos = datos.cantidad_archivos;
    lista.push({
      estado: datos.cantidad ? 'ok' : 'wait',
      texto:
        archivos === undefined
          ? `Entran ${commits}.`
          : `Entran ${commits} y ${plural(archivos, 'archivo', 'archivos')}.`,
      detalle: datos.archivos?.map((a) => `${a.estado}  ${a.ruta}`).join('\n'),
    });
    const n = this.sinCommit();
    if (n) {
      lista.push({
        estado: 'wait',
        texto: `Hay ${plural(n, 'archivo', 'archivos')} sin commit: no ${n === 1 ? 'entra' : 'entran'} en el PR.`,
      });
    }
    lista.push(
      datos.conflictos
        ? { estado: 'bad', texto: 'Hay conflictos con el destino.' }
        : { estado: 'ok', texto: 'Sin conflictos en la revisión local.' },
    );
    return lista;
  });

  /** «Para completar» del PR elegido: build, aprobación y work item, como en la maqueta. */
  protected readonly paraCompletar = computed<Verificacion[]>(() => {
    const actual = this.pr();
    if (!actual) return [];
    const build: Record<PullRequest['build'], Verificacion> = {
      sinDatos: { estado: 'wait', texto: 'Sin datos del build' },
      correcto: { estado: 'ok', texto: 'Build correcto' },
      enCurso: { estado: 'run', texto: 'Build en curso' },
      fallido: { estado: 'bad', texto: 'Build fallido' },
    };
    const aprobaciones = actual.aprobaciones;
    const items = actual.workItems.length;
    return [
      build[actual.build],
      aprobaciones === null
        ? { estado: 'wait', texto: 'Aprobaciones sin datos' }
        : aprobaciones
          ? { estado: 'ok', texto: plural(aprobaciones, 'aprobación', 'aprobaciones') }
          : { estado: 'wait', texto: 'Falta 1 aprobación' },
      items
        ? {
            estado: 'ok',
            texto: items === 1 ? 'Work item asociado' : `${items} work items asociados`,
          }
        : { estado: 'bad', texto: 'Sin work item asociado' },
    ];
  });

  constructor() {
    registrarComandoJ('pull-requests', 'Ver pull requests', () => this.abrir());
    registrarComandoJ('nuevo-pr', 'Nuevo pull request', () => this.abrir('formulario'));
    let anterior: string | undefined;
    // Los PR cambian con el remoto o los commits; y solo se recargan con el diálogo abierto.
    const avisos = this.eventos.de('remoto', 'commits');
    effect(() => {
      const id = this.repo()?.id;
      const cambio = avisos();
      untracked(() => {
        if (anterior !== id) {
          this.cerrar();
          this.lista.set(null);
          this.seleccionado.set(null);
          this.resultado.set(null);
          anterior = id;
        } else if (cambio.version && cambio.repo === id) {
          if (this.vista() === 'lista') void this.cargarLista();
          if (this.vista() === 'formulario') void this.cargarRamas();
        }
      });
    });
  }

  activar(): void {
    if (this.dialogo().nativeElement.open) this.mostrar.emit();
    else this.abrir('formulario');
  }

  protected abrir(vista: 'lista' | 'formulario' = 'lista'): void {
    if (!this.repo() || this.mutando()) return;
    const dialogo = this.dialogo().nativeElement;
    this.porPublicar.set(null);
    this.publicado.set(null);
    this.vista.set(vista);
    if (!dialogo.open) {
      dialogo.open = true;
      this.mostrar.emit();
      this.enfocar();
    }
    if (vista === 'lista') void this.cargarLista();
    else this.nuevo();
  }

  protected cerrar(): void {
    if (!this.vista()) return;
    this.sesion++;
    this.listaTurno++;
    this.revisionTurno++;
    this.vista.set(null);
    this.mutando.set(false);
    this.dialogo().nativeElement.open = false;
    this.salir.emit();
  }

  protected cancelar(evento: Event): void {
    evento.preventDefault();
    if (!this.mutando()) this.cerrar();
  }

  protected async cargarLista(): Promise<void> {
    const repo = this.repo()?.id;
    if (!repo) return;
    const turno = ++this.listaTurno;
    this.vista.set('lista');
    this.error.set('');
    this.cargando.set(true);
    try {
      const lista = await this.ipc.call<ListaPr>('pr_listar', { repo });
      if (this.listaTurno === turno) this.lista.set(lista);
    } catch (error) {
      if (this.listaTurno === turno) this.error.set(mensajeJ(error));
    } finally {
      if (this.listaTurno === turno) this.cargando.set(false);
    }
  }

  protected nuevo(): void {
    this.listaTurno++;
    this.porPublicar.set(null);
    void this.cargarProveedor();
    this.vista.set('formulario');
    this.ramas.set(null);
    this.origen.set('');
    this.destino.set('');
    this.titulo.set('');
    this.descripcion.set(DESCRIPCION);
    this.items.set([]);
    this.itemError.set('');
    this.enfocar();
    void this.cargarRamas();
  }

  private async cargarProveedor(): Promise<void> {
    const workspace = this.repo()?.workspace;
    if (!workspace) return;
    try {
      const config = await this.ipc.call<{ proveedor: string }>('git_config_leer', {
        repo: this.repo()?.id,
      });
      this.proveedorCorto.set(config.proveedor === 'github' ? 'GitHub' : 'Azure');
    } catch {
      this.proveedorCorto.set('');
    }
  }

  /** Publica el borrador confirmado: queda listo para revisión. Nunca se completa ni se fusiona. */
  protected async publicar(): Promise<void> {
    const repo = this.repo()?.id;
    const pr = this.porPublicar();
    if (!repo || !pr || this.mutando()) return;
    const sesion = this.sesion;
    this.mutando.set(true);
    this.error.set('');
    try {
      await this.ipc.call('pr_publicar', { repo, id: pr.id });
      if (this.sesion !== sesion) return;
      this.porPublicar.set(null);
      this.publicado.set(pr.id);
      this.eventos.avisar(repo, 'remoto');
      await this.cargarLista();
    } catch (error) {
      if (this.sesion === sesion) this.error.set(mensajeJ(error));
    } finally {
      if (this.sesion === sesion) this.mutando.set(false);
    }
  }

  private enfocar(): void {
    const dialogo = this.dialogo().nativeElement;
    requestAnimationFrame(() => {
      if (dialogo.open) dialogo.querySelector<HTMLElement>('[data-foco]')?.focus();
    });
  }

  protected async cargarRamas(): Promise<void> {
    const repo = this.repo()?.id;
    if (!repo || this.mutando()) return;
    const turno = ++this.revisionTurno;
    this.error.set('');
    this.revision.set(null);
    this.revisando.set(true);
    try {
      const ramas = await this.ipc.call<RamasPr>('pr_ramas', { repo });
      if (this.revisionTurno !== turno || this.vista() !== 'formulario') return;
      this.ramas.set(ramas);
      const origen = ramas.origenes.includes(this.origen())
        ? this.origen()
        : (ramas.actual ?? ramas.origenes[0] ?? '');
      this.cambiarOrigen(origen);
    } catch (error) {
      if (this.revisionTurno === turno) {
        this.error.set(mensajeJ(error));
        this.revisando.set(false);
      }
    }
  }

  protected cambiarOrigen(origen: string): void {
    this.origen.set(origen);
    const rt = origen.match(/RT-\d+/i)?.[0].toUpperCase();
    if (rt && this.descripcion() === DESCRIPCION) {
      this.descripcion.set(
        DESCRIPCION.replace('## Historia relacionada\n', `## Historia relacionada\n${rt}\n`),
      );
    }
    this.cambiarDestino(
      this.destinos().includes(this.destino()) ? this.destino() : (this.destinos()[0] ?? ''),
    );
  }

  protected async cambiarDestino(destino: string): Promise<void> {
    const repo = this.repo()?.id;
    const origen = this.origen();
    const turno = ++this.revisionTurno;
    this.destino.set(destino);
    this.revision.set(null);
    this.error.set('');
    this.revisando.set(!!repo && !!destino);
    if (!repo || !destino) return;
    try {
      const revision = await this.ipc.call<Revision>('pr_revisar', { repo, origen, destino });
      if (this.revisionTurno !== turno) return;
      this.revision.set(revision);
      if (!this.titulo().trim() && revision.commits[0]) this.titulo.set(revision.commits[0].titulo);
    } catch (error) {
      if (this.revisionTurno === turno) this.error.set(mensajeJ(error));
    } finally {
      if (this.revisionTurno === turno) this.revisando.set(false);
    }
  }

  protected agregarItem(input: HTMLInputElement): void {
    const texto = input.value.trim();
    if (!texto) return;
    const id = Number(texto);
    if (!/^\d+$/.test(texto) || !Number.isSafeInteger(id) || id <= 0) {
      this.itemError.set('Escribe un identificador numérico positivo.');
      return;
    }
    if (!this.items().includes(id) && this.items().length >= 20) {
      this.itemError.set('Puedes asociar hasta 20 work items.');
      return;
    }
    this.items.update((items) => (items.includes(id) ? items : [...items, id]));
    this.itemError.set('');
    input.value = '';
  }

  protected quitarItem(id: number): void {
    this.items.update((items) => items.filter((item) => item !== id));
    this.itemError.set('');
  }

  protected async copiar(texto: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(texto);
    } catch {
      this.error.set('No se pudo copiar al portapapeles.');
    }
  }

  protected async abrirEnProveedor(
    comando: 'pr_abrir' | 'pr_abrir_formulario',
    id?: number,
  ): Promise<void> {
    const repo = this.repo()?.id;
    if (!repo) return;
    const sesion = this.sesion;
    this.error.set('');
    try {
      await this.ipc.call(
        comando,
        id === undefined ? { repo, origen: this.origen(), destino: this.destino() } : { repo, id },
      );
    } catch (error) {
      if (this.sesion === sesion) this.error.set(mensajeJ(error));
    }
  }

  protected async crear(item: HTMLInputElement): Promise<void> {
    const repo = this.repo()?.id;
    if (!repo || !this.puedeCrear()) return;
    this.agregarItem(item);
    if (this.itemError()) return;
    await this.mutar(repo, 'pr_crear', {
      nuevo: {
        origen: this.origen(),
        destino: this.destino(),
        titulo: this.titulo(),
        descripcion: this.descripcion(),
        workItems: this.items(),
      },
    });
  }

  protected async reintentar(): Promise<void> {
    const repo = this.repo()?.id;
    const id = this.resultado()?.id;
    if (repo && id && !this.mutando()) {
      await this.mutar(repo, 'pr_vincular', { id, workItems: this.pendientes() });
    }
  }

  private async mutar(repo: string, comando: string, args: Record<string, unknown>): Promise<void> {
    const sesion = this.sesion;
    this.mutando.set(true);
    this.error.set('');
    try {
      const resultado = await this.ipc.call<Creado>(comando, { repo, ...args });
      if (this.sesion !== sesion) return;
      const confirmados =
        comando === 'pr_vincular'
          ? (this.resultado()?.vinculos ?? []).filter((v) => v.verificado)
          : [];
      this.resultado.set({ ...resultado, vinculos: [...confirmados, ...resultado.vinculos] });
      this.publicado.set(null);
      this.seleccionado.set(resultado.id);
      this.vista.set('lista');
      this.eventos.avisar(repo, 'remoto');
    } catch (error) {
      if (this.sesion === sesion) this.error.set(mensajeJ(error));
    } finally {
      if (this.sesion === sesion) this.mutando.set(false);
    }
  }
}
