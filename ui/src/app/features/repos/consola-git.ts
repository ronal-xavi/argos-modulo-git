import {
  ChangeDetectionStrategy,
  Component,
  inject,
  signal,
  ElementRef,
  viewChild,
  afterRenderEffect,
} from '@angular/core';
import { IpcService } from '../../core/ipc/ipc.service';
import { ErrorArgos } from '../../core/ipc/tipos';
import { Icono } from '../../shared/ui/icono/icono';
import { ReposStore } from './repos.store';
import type { EstadoGit } from './cambios/tipos';
import type { Rama } from './ramas/tipos-ramas';
import type { PaginaLog } from './historial/tipos-historial';
import type { StashGuardado } from './stash/tipos-stash';

@Component({
  selector: 'ar-consola-git',
  imports: [Icono],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <h2><ar-icono nombre="term" [tamano]="18" /> Terminal</h2>
    <header>
      <strong>{{ repo()?.nombre }}</strong><span>Solo lectura</span>
      <button class="btn" (click)="salida.set([])">Limpiar</button>
    </header>
    <div class="salida" #registro role="log" tabindex="0">
      @for (linea of salida(); track $index) {
        <b>› {{ linea.orden }}</b>
        <pre>{{ linea.texto }}</pre>
      }
      @if (ocupada()) {
        <span>Consultando…</span>
      }
    </div>
    <div class="atajos">
      @for (c of comandos; track c) {
        <button class="btn" [disabled]="ocupada()" (click)="ejecutar(c)">{{ c }}</button>
      }
    </div>
    <form (submit)="$event.preventDefault(); ejecutar(campo.value); campo.value = ''">
      <b>$</b
      ><input
        #campo
        autocomplete="off"
        spellcheck="false"
        placeholder="Escribe un comando de Git…"
        aria-label="Comando Git"
        (keydown.arrowup)="$event.preventDefault(); campo.value = recordar(-1)"
        (keydown.arrowdown)="$event.preventDefault(); campo.value = recordar(1)"
      />
      <button class="btn primary" [disabled]="ocupada()">Ejecutar</button>
    </form>
  `,
  styles: `
    :host {
      display: flex;
      flex-direction: column;
      height: 100%;
      min-width: 0;
      padding: 14px 20px;
      box-sizing: border-box;
    }
    h2,
    header,
    form,
    .atajos {
      display: flex;
      align-items: center;
      gap: 9px;
    }
    h2 {
      font-size: var(--section);
      margin: 0 0 14px;
    }
    header,
    form,
    .atajos {
      padding: 10px 14px;
      background: var(--panel);
      border: 1px solid var(--line);
    }
    header {
      border-radius: var(--r-lg) var(--r-lg) 0 0;
    }
    header span {
      margin-left: auto;
      font-size: var(--small);
      color: var(--muted);
    }
    .salida {
      flex: 1;
      min-height: 0;
      padding: 16px;
      overflow: auto;
      background: var(--win);
      border-inline: 1px solid var(--line);
      font: var(--small)/1.6 var(--f-mono);
    }
    pre {
      font: inherit;
      white-space: pre-wrap;
      overflow-wrap: anywhere;
    }
    b,
    ar-icono {
      color: var(--accent);
    }
    .atajos {
      flex-wrap: wrap;
      border-bottom: 0;
    }
    form {
      border-radius: 0 0 var(--r-lg) var(--r-lg);
    }
    form:focus-within {
      outline: var(--focus-ring);
    }
    input {
      flex: 1;
      min-width: 0;
      background: transparent;
      border: none;
      color: var(--fg);
      font: var(--normal) var(--f-mono);
    }
  `,
})
export class ConsolaGit {
  private readonly ipc = inject(IpcService);
  protected readonly repo = inject(ReposStore).actual;
  protected readonly comandos = [
    'git status',
    'git log --oneline',
    'git branch',
    'git branch -r',
    'git stash list',
    'help',
  ];
  protected readonly salida = signal<{ orden: string; texto: string }[]>([]);
  protected readonly ocupada = signal(false);
  private readonly registro = viewChild<ElementRef<HTMLElement>>('registro');
  private indice = 0;
  constructor() {
    void this.ejecutar('git status');
    afterRenderEffect(() => {
      this.salida();
      const el = this.registro()?.nativeElement;
      if (el) el.scrollTop = el.scrollHeight;
    });
  }
  protected recordar(paso: number) {
    this.indice = Math.min(this.salida().length, Math.max(0, this.indice + paso));
    return this.salida()[this.indice]?.orden ?? '';
  }
  protected async ejecutar(entrada: string) {
    const orden = entrada.trim().replace(/\s+/g, ' ');
    const repo = this.repo()?.id;
    if (!repo || !orden || this.ocupada()) return;
    this.ocupada.set(true);
    let texto: string;
    try {
      texto = await this.consultar(repo, orden);
    } catch (e) {
      texto = ErrorArgos.desde(e).message;
    } finally {
      this.ocupada.set(false);
    }
    this.salida.update((prev) => [...prev.slice(-29), { orden, texto }]);
    this.indice = this.salida().length;
  }
  private async consultar(repo: string, orden: string): Promise<string> {
    switch (orden) {
      case 'git status': {
        const estado = await this.ipc.call<EstadoGit>('git_estado', { repo, cifrasDe: [] });
        return [
          'Rama: ' + (estado.rama ?? 'HEAD separado'),
          ...estado.archivos.map(
            (a) => (a.staged ? 'Preparado' : 'Sin preparar') + '  ' + a.estado + '  ' + a.ruta,
          ),
          ...(!estado.archivos.length ? ['Sin cambios locales'] : []),
        ].join('\n');
      }
      case 'git log --oneline': {
        const pagina = await this.ipc.call<PaginaLog>('git_log', {
          repo,
          todas: false,
          desde: 0,
          limite: 50,
        });
        return pagina.commits.map((c) => c.abrev + ' ' + c.asunto).join('\n') || 'Sin commits';
      }
      case 'git branch':
      case 'git branch -r': {
        const remota = orden.endsWith(' -r');
        const ramas = await this.ipc.call<Rama[]>('git_ramas', { repo });
        return (
          ramas
            .filter((r) => (remota ? r.existeRemota : r.existeLocal))
            .map((r) => (remota ? 'origin/' : r.actual ? '* ' : '  ') + r.nombre)
            .join('\n') || 'Sin ramas'
        );
      }
      case 'git stash list': {
        const lista = await this.ipc.call<StashGuardado[]>('git_stash_listar', { repo });
        return lista.map((s) => s.referencia + ' ' + s.nombre).join('\n') || 'Sin stashes';
      }
      default:
        return (
          (orden === 'help' ? '' : 'Consulta no disponible. ') +
          'Comandos de solo lectura: ' +
          this.comandos.join(', ')
        );
    }
  }
}
