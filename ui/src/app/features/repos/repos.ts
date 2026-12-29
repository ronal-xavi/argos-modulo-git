import {
  ChangeDetectionStrategy,
  Component,
  DOCUMENT,
  DestroyRef,
  ElementRef,
  afterRenderEffect,
  computed,
  inject,
  linkedSignal,
  signal,
  viewChildren,
  viewChild,
  effect,
  untracked,
} from '@angular/core';
import { AjustesGit } from './ajustes-git';
import { ARGOS } from '@argos/ui';
import { ErrorArgos } from '../../core/ipc/tipos';
import { Icono } from '../../shared/ui/icono/icono';
import { Cambios } from './cambios/cambios';
import { ClonarDialogo } from './clonar/clonar-dialogo';
import { Historial } from './historial/historial';
import { Pipelines } from './pipelines/pipelines';
import { PullRequests } from './pull-requests/pull-requests';
import { Ramas } from './ramas/ramas';
import { RamasService } from './ramas/ramas.service';
import { ReposEventos } from './repos-eventos';
import { ReposStore } from './repos.store';
import { Sincronizar } from './sincronizar/sincronizar';
import { SelectorRepos } from './selector/selector-repos';
import { StashService } from './stash/stash.service';
import { Stash } from './stash/stash';

type PanelGit = 'pr' | 'pipelines' | 'stash';

/** Las vistas locales conservan su estado al consultar las herramientas del repositorio. */
@Component({
  selector: 'ar-repos',
  imports: [
    Icono,
    SelectorRepos,
    AjustesGit,
    ClonarDialogo,
    Cambios,
    Historial,
    Ramas,
    Sincronizar,
    Stash,
    PullRequests,
    Pipelines,
  ],
  host: {
    '(window:focus)': 'alVolver()',
    '(document:visibilitychange)': 'alVolver()',
  },
  template: `
    @let listado = catalogo() || !store.actual();
    <ar-ajustes-git #ajustes />
    <header class="cabecera" [class.listado]="listado">
      <ar-selector-repos [pagina]="listado" (seleccionado)="catalogo.set(false)" />
      @if (listado) {
        <ar-clonar-dialogo />
      }
      <ar-ramas [hidden]="listado" />
      <div class="acciones-repo">
        <ar-sincronizar [hidden]="listado" />
        <span class="sp"></span>
        @if (!listado) {
          <button
            type="button"
            class="btn consola"
            title="Abrir terminal de Argos Core en el repositorio"
            aria-label="Abrir terminal de Argos Core en el repositorio"
            (click)="abrirTerminal()"
          >
            <ar-icono nombre="term" />
          </button>
        }
      </div>
    </header>

    <div class="barra-git">
    <div class="repos-pestanas" role="tablist" aria-label="Repositorios abiertos">
      <button
        type="button"
        class="todos"
        aria-label="Todos los repos"
        [attr.aria-pressed]="listado"
        [class.actual]="listado"
        (click)="mostrar(null); catalogo.set(true)"
      >
        <ar-icono nombre="repo" /> Todos los repos <span>{{ store.repos().length }}</span>
      </button>
      @for (repo of store.pestanas(); track repo.id) {
        <div
          class="repo-pestana"
          role="presentation"
          [class.activa]="!listado && store.actualId() === repo.id"
        >
          <button
            #pestanaRepo
            class="repo-tab"
            type="button"
            role="tab"
            [id]="'repo-tab-' + repo.id"
            [attr.data-repo]="repo.id"
            [attr.aria-selected]="!listado && store.actualId() === repo.id"
            [attr.aria-controls]="store.actualId() === repo.id ? 'repo-panel-activo' : null"
            [tabIndex]="store.actualId() === repo.id ? 0 : -1"
            [title]="repo.ruta"
            (click)="catalogo.set(false); store.seleccionar(repo.id)"
            (keydown)="tecladoPestana($event, $index, repo.id)"
          >
            <ar-icono nombre="repo" [tamano]="14" />
            <span>{{ repo.nombre }}</span>
          </button>
          <button
            class="cerrar-repo"
            type="button"
            [attr.aria-label]="'Cerrar pestaña de ' + repo.nombre"
            title="Cerrar pestaña"
            (click)="cerrarPestana(repo.id)"
          >
            <ar-icono nombre="x" [tamano]="12" />
          </button>
        </div>
      }
    </div>
        <button type="button" class="tbtn configurar-git" aria-label="Configuración de Git" title="Configuración de Git" (click)="ajustes.abrir()">
          <ar-icono nombre="mod_config" [tamano]="16" />
        </button>
    </div>
    @if (listado ? null : resumen(); as r) {
      @if (r.protegida && r.archivos) {
        <div class="banner" role="status">
          <ar-icono nombre="lock" [tamano]="14" />
          <span class="sp"
            >Estás en <b>{{ r.rama }}</b>, una rama protegida. Crea una rama antes de hacer
            commit.</span
          >
          <button class="btn" type="button" (click)="abrirRamaNueva()">Crear rama</button>
        </div>
      }
    }
    <div class="zona" [hidden]="listado">
      @if (store.actual()) {
        <aside>
          <strong>Espacio de trabajo</strong>
          <div class="vistas" role="tablist" aria-label="Vista del repositorio">
            <button
              class="tab"
              type="button"
              role="tab"
              [attr.aria-selected]="!panel() && vista() === 'cambios'"
              (click)="mostrar(null); vista.set('cambios')"
            >
              <ar-icono nombre="dirOpen" /> Cambios locales
              @if (resumen()?.archivos; as n) {
                <span class="cnt">{{ n }}</span>
              }
            </button>
            <button
              class="tab"
              type="button"
              role="tab"
              [attr.aria-selected]="!panel() && vista() === 'historial'"
              (click)="mostrar(null); vista.set('historial')"
            >
              <ar-icono nombre="branch" /> Historial
            </button>
          </div>
          <button
            type="button"
            class="tab"
            [attr.aria-pressed]="panel() === 'pr'"
            (click)="pr()?.activar()"
          >
            <ar-icono nombre="pr" />Pull Requests
          </button>
          <button
            type="button"
            class="tab"
            [attr.aria-pressed]="panel() === 'pipelines'"
            (click)="pipelines()?.activar()"
          >
            <ar-icono nombre="pipe" />Pipelines
          </button>
          <button
            class="tab"
            type="button"
            [attr.aria-pressed]="panel() === 'stash'"
            (click)="stash.abrir()"
          >
            <ar-icono nombre="stash" /> Stashes
          </button>
          <strong>Ramas</strong>
          <button
            class="tab"
            type="button"
            (click)="ramasService.abrir()"
            [title]="resumen()?.rama || 'Ramas'"
          >
            <ar-icono nombre="branch" /><span>{{ resumen()?.rama || 'Ver ramas' }}</span>
          </button>
        </aside>
      }
      <div class="principal">
        @if (store.actual() && !panel()) {
          <div class="titulo">
            <ar-icono [nombre]="vista() === 'cambios' ? 'dirOpen' : 'branch'" />
            {{ vista() === 'cambios' ? 'Cambios locales' : 'Historial de commits' }}
          </div>
        }
        <section
          class="cuerpo"
          [attr.id]="store.actualId() ? 'repo-panel-activo' : null"
          [attr.role]="store.actualId() ? 'tabpanel' : null"
          [attr.aria-labelledby]="store.actualId() ? 'repo-tab-' + store.actualId() : null"
        >
          @if (store.error(); as error) {
            <p class="error" role="alert">{{ error }}</p>
          }
          <ar-pull-requests (configurar)="ajustes.abrir()"
            [hidden]="panel() !== 'pr'"
            (mostrar)="mostrar('pr')"
            (salir)="salir('pr')"
          />
          <ar-pipelines (configurar)="ajustes.abrir()"
            [hidden]="panel() !== 'pipelines'"
            (mostrar)="mostrar('pipelines')"
            (salir)="salir('pipelines')"
          />
          <ar-stash [hidden]="panel() !== 'stash'" />
          @for (repo of store.pestanas(); track repo.id) {
            @let activa = !listado && store.actualId() === repo.id;
            @if (vistasAbiertas().get(repo.id)?.has('cambios')) {
              <ar-cambios
                [repo]="repo.id"
                [visible]="activa && !panel() && vista() === 'cambios'"
                [hidden]="!activa || !!panel() || vista() !== 'cambios'"
              />
            }
            @if (vistasAbiertas().get(repo.id)?.has('historial')) {
              <ar-historial
                [repoId]="repo.id"
                [hidden]="!activa || !!panel() || vista() !== 'historial'"
              />
            }
          }
        </section>
      </div>
    </div>
  `,
  styles: `
    :host {
      container: repos / inline-size;
      display: flex;
      flex-direction: column;
      min-width: 0;
      min-height: 0;
      height: 100%;
    }
    .cabecera {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
      padding: 6px 10px;
      border-bottom: 1px solid var(--line);
      background: var(--panel);
    }
    .repos-pestanas {
      display: flex;
      flex: 0 0 auto;
      min-width: 0;
      overflow-x: auto;
      background: var(--panel);
      border-bottom: 1px solid var(--line);
      padding-inline: 0;
    }
    .repo-pestana {
      display: flex;
      flex: 0 0 auto;
      align-items: center;
      max-width: 230px;
      border-bottom: 2px solid transparent;
      border-inline-end: 1px solid var(--line);
    }
    .repo-pestana.activa {
      background: var(--win);
      border-bottom-color: transparent;
      box-shadow: inset 0 2px 0 var(--accent);
    }
    .todos,
    .repo-tab,
    .cerrar-repo {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
      padding: 7px 8px;
      border: 0;
      background: none;
      color: var(--muted);
      font: inherit;
      cursor: pointer;
    }
    .activa .repo-tab {
      color: var(--fg);
      font-weight: 600;
    }
    .repo-tab span {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .repo-tab ar-icono,
    .cerrar-repo {
      flex-shrink: 0;
    }
    .cerrar-repo:hover {
      background: var(--raised);
      color: var(--fg);
    }
    .repo-tab:focus-visible,
    .cerrar-repo:focus-visible {
      outline: 2px solid var(--accent);
      outline-offset: -2px;
    }
    .btn {
      display: inline-flex;
      align-items: center;
      gap: 5px;
    }
    .error {
      margin: 0;
      padding: 8px 14px;
      color: var(--bad);
      font-size: var(--normal);
    }
    .vacio {
      display: grid;
      justify-items: start;
      gap: 8px;
      max-width: 460px;
      padding: 28px 20px;
    }
    .vacio p {
      margin: 0;
      color: var(--muted);
      font-size: var(--normal);
    }
    .acciones {
      display: flex;
      gap: 8px;
    }
    .sp {
      flex: 1;
    }
    .banner {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 7px 12px;
      border-bottom: 1px solid var(--line);
      background: color-mix(in srgb, var(--warn) 10%, var(--panel));
      color: var(--fg);
      font-size: var(--normal);
    }
    .banner ar-icono {
      color: var(--lock);
    }
    .cnt {
      margin-left: 4px;
      padding: 0 6px;
      border-radius: var(--r-full);
      background: var(--raised);
      color: var(--muted);
      font-size: var(--tiny);
      font-weight: 600;
    }
    .barra-git {
      display: flex;
      order: -1;
      min-width: 0;
      flex: none;
      background: var(--panel);
    }
    .configurar-git {
      flex: none;
      width: 38px;
      justify-content: center;
      border-radius: 0;
      border-bottom: 1px solid var(--line);
    }
    .repos-pestanas {
      flex: 1;
      min-height: 36px;
      padding: 0;
    }
    .cabecera {
      min-height: 54px;
      flex-wrap: wrap;
      background: var(--tint);
    }
    .zona[hidden],
    .cabecera [hidden] {
      display: none;
    }
    .todos {
      white-space: nowrap;
      flex: none;
      padding: 0 14px;
      border-right: 1px solid var(--line);
      color: var(--accent);
      background: var(--accent-soft);
      font-weight: 600;
    }
    .todos span {
      padding: 2px 6px;
      border-radius: var(--r-xs);
      font-size: var(--tiny);
      background: var(--panel);
    }
    .todos:hover,
    .todos.actual {
      background: color-mix(in srgb, var(--accent) 18%, var(--panel));
    }
    .todos.actual {
      box-shadow: inset 0 2px var(--accent);
    }
    .cabecera.listado {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: minmax(0, 1fr);
      flex: 1;
      min-height: 0;
      background: var(--win);
      border: 0;
      padding: 0;
    }
    .listado ar-selector-repos,
    .listado ar-clonar-dialogo {
      grid-area: 1/1;
    }
    .listado ar-clonar-dialogo {
      align-self: start;
      justify-self: end;
      margin: clamp(12px, 5vh, 56px) max(24px, calc(50% - 470px)) 0 0;
      z-index: 1;
    }
    .listado .sp,
    .listado ar-stash {
      display: contents;
    }
    .cabecera:not(.listado) {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1.25fr) minmax(0, 1fr);
      padding: 12px 20px;
      gap: 12px;
      flex-shrink: 0;
    }
    .listado .acciones-repo {
      display: contents;
    }
    .acciones-repo {
      display: flex;
      justify-content: flex-end;
      align-items: center;
      flex-wrap: wrap;
      min-width: 0;
      gap: 8px;
    }
    .cabecera ar-ramas {
      min-width: 0;
      justify-self: center;
      max-width: 100%;
    }
    @container repos (max-width: 1450px) {
      .cabecera:not(.listado) {
        grid-template-columns: repeat(2, minmax(0, 1fr));
      }
      .cabecera ar-ramas {
        grid-column: 1 / -1;
        grid-row: 2;
      }
    }
    ar-sincronizar {
      margin-left: auto;
    }
    .cabecera .sp {
      display: none;
    }
    .zona,
    .principal {
      display: flex;
      min-height: 0;
      min-width: 0;
      flex: 1;
    }
    .principal {
      flex-direction: column;
      background: var(--win);
    }
    aside {
      width: clamp(202px, 16vw, 228px);
      flex-shrink: 0;
      padding: 12px;
      overflow: auto;
      background: var(--panel);
      border-right: 1px solid var(--line);
    }
    aside strong {
      display: block;
      margin: 10px 8px;
      text-transform: uppercase;
      color: var(--muted);
      font-size: var(--tiny);
    }
    .tab {
      display: flex;
      align-items: center;
      gap: 9px;
      width: 100%;
      min-height: var(--row);
      padding: 0 10px;
      border: 0;
      border-radius: var(--r-xs);
      color: var(--muted);
      background: transparent;
      font: inherit;
      cursor: pointer;
    }
    .tab {
      white-space: nowrap;
      text-align: left;
    }
    .tab .cnt {
      flex: none;
      margin-left: auto;
      padding: 0 4px;
      font-size: var(--tiny);
    }
    .tab span:not(.cnt) {
      overflow: hidden;
      white-space: nowrap;
      text-overflow: ellipsis;
    }
    .tab:hover {
      background: var(--raised);
    }
    .tab[aria-pressed='true'],
    .consola[aria-pressed='true'],
    .tab[aria-selected='true'] {
      color: var(--accent);
      background: var(--sel);
      box-shadow: inset 2px 0 var(--accent);
    }
    .titulo {
      display: flex;
      gap: 10px;
      align-items: center;
      padding: 12px 20px;
      border-bottom: 1px solid var(--line);
      font-size: var(--section);
      font-weight: 700;
    }
    .titulo ar-icono {
      box-sizing: content-box;
      padding: 6px;
      border-radius: var(--r-sm);
      background: var(--sel);
      color: var(--accent);
    }
    @media (max-width: 1100px) {
      .zona {
        flex-direction: column;
      }
      aside,
      .vistas {
        display: flex;
        width: 100%;
        flex-shrink: 0;
        padding: 0;
        white-space: nowrap;
      }
      .vistas,
      .tab {
        width: fit-content;
      }
      aside strong,
      .titulo {
        display: none;
      }
    }
    .cuerpo > [hidden] {
      display: none;
    }
    .cuerpo > :is(ar-pipelines, ar-pull-requests, ar-stash):not([hidden]) {
      display: block;
      height: 100%;
      min-height: 0;
      min-width: 0;
    }
    .consola {
      min-height: 33px;
      background: var(--raised);
    }
    .cuerpo {
      flex: 1;
      min-height: 0;
      overflow: auto;
    }
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Repos {
  private readonly argos = inject(ARGOS);
  protected readonly stash = inject(StashService);

  protected async abrirTerminal(): Promise<void> {
    const repo = this.store.actual();
    if (!repo) return;
    try {
      await this.argos.terminal.abrir({ cwd: repo.ruta });
    } catch (error) {
      this.argos.avisos.error(ErrorArgos.desde(error).message);
    }
  }

  protected readonly pr = viewChild(PullRequests);
  protected readonly pipelines = viewChild(Pipelines);
  protected readonly panel = linkedSignal<string | null, PanelGit | null>({
    source: () => this.store.actualId(),
    computation: () => null,
  });
  protected mostrar(panel: PanelGit | null) {
    if (panel !== 'stash' && this.stash.abierto()) this.stash.cerrar();
    this.catalogo.set(false);
    this.panel.set(panel);
  }
  protected salir(panel: PanelGit) {
    if (this.panel() === panel) this.panel.set(null);
  }
  protected readonly catalogo = signal(false);
  protected readonly store = inject(ReposStore);
  protected readonly ramasService = inject(RamasService);
  private readonly eventos = inject(ReposEventos);
  private readonly doc = inject(DOCUMENT);
  private readonly anfitrion = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly botonesRepo = viewChildren<ElementRef<HTMLButtonElement>>('pestanaRepo');
  private ultimaRevision = 0;
  protected readonly vista = this.store.vista;
  protected readonly vistasAbiertas = linkedSignal({
    source: () => ({
      abiertas: this.store.pestanas(),
      repo: this.store.actualId(),
      vista: this.vista(),
    }),
    computation: ({ abiertas, repo, vista }, anterior): ReadonlyMap<
      string,
      ReadonlySet<'cambios' | 'historial'>
    > => {
      const vistas = new Map<string, ReadonlySet<'cambios' | 'historial'>>();
      for (const abierta of abiertas) {
        const previas = anterior?.value.get(abierta.id);
        if (abierta.id === repo) vistas.set(repo, new Set([...(previas ?? []), vista]));
        else if (previas) vistas.set(abierta.id, previas);
      }
      return vistas;
    },
  });
  /** Resumen de Cambios del repo actual: contador de la pestaña y aviso de rama protegida. */
  protected readonly resumen = computed(() => {
    const r = this.store.resumen();
    return r && r.repo === this.store.actualId() ? r : null;
  });

  private readonly ajustesGit = viewChild(AjustesGit);

  constructor() {
    inject(DestroyRef).onDestroy(this.argos.comandos.manejar('argos.repos.configurar', () => this.ajustesGit()?.abrir()));
    effect(() => {
      const abierto = this.stash.abierto();
      untracked(() => (abierto ? this.mostrar('stash') : this.salir('stash')));
    });
    afterRenderEffect(() => {
      const activo = this.store.actualId();
      this.botonesRepo()
        .find(({ nativeElement }) => nativeElement.dataset['repo'] === activo)
        ?.nativeElement.parentElement?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
    });
  }

  protected cerrarPestana(id: string): void {
    this.store.cerrarPestana(id);
    const activo = this.store.actualId();
    const destino = this.botonesRepo().find(
      ({ nativeElement }) => nativeElement.dataset['repo'] === activo,
    );
    if (destino) destino.nativeElement.focus();
    else this.anfitrion.nativeElement.querySelector<HTMLButtonElement>('.todos')?.focus();
  }

  protected tecladoPestana(evento: KeyboardEvent, indice: number, id: string): void {
    const pestanas = this.store.pestanas();
    let destino: number;
    switch (evento.key) {
      case 'ArrowLeft':
        destino = (indice - 1 + pestanas.length) % pestanas.length;
        break;
      case 'ArrowRight':
        destino = (indice + 1) % pestanas.length;
        break;
      case 'Home':
        destino = 0;
        break;
      case 'End':
        destino = pestanas.length - 1;
        break;
      case 'Delete':
        evento.preventDefault();
        this.cerrarPestana(id);
        return;
      default:
        return;
    }
    evento.preventDefault();
    this.store.seleccionar(pestanas[destino].id);
    this.botonesRepo()[destino]?.nativeElement.focus();
  }

  /**
   * Como GitHub Desktop: al volver a la ventana se relee el repo abierto, por si
   * se editó desde el IDE o la terminal. Todo local: sin `commits`, que haría
   * consultar Azure DevOps o GitHub a Pipelines y Pull Request si están abiertos.
   * El foco y la visibilidad llegan juntos al volver: cuenta solo uno por segundo.
   */
  protected alVolver(): void {
    const repo = this.store.actual()?.id;
    if (!repo || this.doc.visibilityState !== 'visible') return;
    const ahora = Date.now();
    if (ahora - this.ultimaRevision < 1000) return;
    this.ultimaRevision = ahora;
    this.eventos.avisar(repo, ['arbol', 'indice', 'ramas']);
  }

  /** Commit bloqueado en rama protegida: abre el diálogo de ramas en «Nueva rama». */
  protected abrirRamaNueva(): void {
    this.ramasService.abrir(true);
  }
}
