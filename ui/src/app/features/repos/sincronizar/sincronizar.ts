import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  viewChild,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';
import { RegistroComandos } from '../../../core/comandos/registro-comandos';
import { IpcService } from '../../../core/ipc/ipc.service';
import { ErrorArgos } from '../../../core/ipc/tipos';
import { Icono } from '../../../shared/ui/icono/icono';
import { AvisosService } from '../../../shell/avisos.service';
import { ReposEventos } from '../repos-eventos';
import { ReposStore } from '../repos.store';
import { comandosSincronizar } from './comandos-sincronizar';
import { SincronizarService } from './sincronizar.service';
import { EstadoSync, ResultadoPull } from './tipos-sync';

type Operacion = 'fetch' | 'pull' | 'push';

/**
 * Fetch, pull y push (lote H). Los contadores salen de `git_sync_estado`.
 * Subir pide confirmar mostrando el destino (`origin/<rama>`); una rama sin
 * publicar se publica con `push -u`. Pull solo avanza (`--ff-only`). El
 * resultado de cada operación va a los avisos de abajo (`AvisosService`).
 */
@Component({
  selector: 'ar-sincronizar',
  imports: [Icono],
  templateUrl: './sincronizar.html',
  styleUrl: './sincronizar.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Sincronizar {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(ReposStore);
  private readonly eventos = inject(ReposEventos);
  private readonly sincronizar = inject(SincronizarService);
  private readonly avisos = inject(AvisosService);

  protected readonly repo = this.store.actual;
  protected readonly estado = signal<EstadoSync | null>(null);
  protected readonly ocupado = signal<Operacion | null>(null);
  private readonly dialogo = viewChild.required<ElementRef<HTMLDialogElement>>('confirmacion');

  protected readonly disponible = computed(() => {
    const e = this.estado();
    return !!this.repo() && !!e?.hayOrigin && !this.ocupado();
  });
  protected readonly puedeSubir = computed(() => {
    const e = this.estado();
    return this.disponible() && !!e?.rama && (!e.publicada || e.porSubir > 0);
  });
  protected readonly publicar = computed(() => {
    const e = this.estado();
    return !!e && !e.publicada;
  });
  /** Como la maqueta: «Fetch origin · última vez: 14:32» o «nunca», por repo. */
  protected readonly tituloFetch = computed(() => {
    if (this.estado()?.hayOrigin === false) return 'Este repositorio no tiene remoto origin';
    const id = this.repo()?.id;
    const cuando = id ? this.sincronizar.ultimoFetch()[id] : undefined;
    const hora = cuando
      ? new Date(cuando).toLocaleTimeString('es', { hour: '2-digit', minute: '2-digit' })
      : 'nunca';
    return `Fetch origin · última vez: ${hora}`;
  });

  private pedido = 0;
  private repoAnterior: string | null = null;

  constructor() {
    const quitar = inject(RegistroComandos).registrar(
      comandosSincronizar(
        {
          fetch: () => void this.fetch(),
          pull: () => void this.pull(),
          push: () => this.pedirSubida(),
        },
        () => this.store.actual() !== null,
      ),
    );
    inject(DestroyRef).onDestroy(quitar);

    // Pedidos de otras zonas del módulo, por ejemplo el estado vacío de Cambios.
    const pedidos = this.sincronizar.pedido;
    let atendido = pedidos()?.id ?? 0;
    effect(() => {
      const pedido = pedidos();
      if (!pedido || pedido.id === atendido) return;
      atendido = pedido.id;
      untracked(() => {
        if (pedido.operacion === 'fetch') void this.fetch();
        else this.pedirSubida();
      });
    });

    // Contadores al cambiar de repo y cuando cualquier lote avisa de un cambio.
    const cambio = this.eventos.de('commits', 'remoto', 'ramas');
    effect(() => {
      const repo = this.repo();
      cambio();
      untracked(() => {
        if ((repo?.id ?? null) !== this.repoAnterior) {
          this.repoAnterior = repo?.id ?? null;
          this.estado.set(null);
          this.cerrarPanel();
        }
        void this.cargar(repo?.id ?? null);
      });
    });
  }

  private async cargar(repo: string | null): Promise<void> {
    const pedido = ++this.pedido;
    if (!repo) {
      this.estado.set(null);
      return;
    }
    try {
      const estado = await this.ipc.call<EstadoSync>('git_sync_estado', { repo });
      if (pedido !== this.pedido) return;
      const anterior = this.estado();
      if (
        anterior?.rama !== estado.rama ||
        anterior.destino !== estado.destino ||
        anterior.publicada !== estado.publicada ||
        anterior.porSubir !== estado.porSubir
      ) this.cerrarPanel();
      this.estado.set(estado);
    } catch (e) {
      if (pedido !== this.pedido) return;
      this.cerrarPanel();
      this.estado.set(null);
      this.avisos.avisar(ErrorArgos.desde(e).message, 'bad');
    }
  }

  /** Ejecuta una operación de red y avisa el resultado: verde si salió bien, amarillo o rojo si no. */
  private async operar<T>(
    operacion: Operacion,
    comando: string,
    exito: (r: T) => { texto: string; estado: EstadoSync },
  ): Promise<void> {
    const repo = this.repo();
    if (!repo || this.ocupado()) return;
    this.ocupado.set(operacion);
    this.cerrarPanel();
    try {
      const r = await this.ipc.call<T>(comando, { repo: repo.id });
      const { texto, estado } = exito(r);
      if (this.repo()?.id === repo.id) this.estado.set(estado);
      this.avisos.avisar(texto, 'ok');
    } catch (e) {
      const error = ErrorArgos.desde(e);
      const esperable = [
        'conflicto',
        'rechazado',
        'sin_credenciales',
        'cambios_locales',
        'no_publicada',
      ];
      this.avisos.avisar(
        error.message,
        esperable.includes(error.codigo as string) ? 'warn' : 'bad',
      );
    } finally {
      this.ocupado.set(null);
      // Tanto si salió bien como si no, algo pudo cambiar (por ejemplo ramas remotas).
      // Un pull toca todo; fetch y push, solo lo remoto (push además publica la rama).
      this.eventos.avisar(
        repo.id,
        operacion === 'pull' ? undefined : operacion === 'fetch' ? ['remoto'] : ['remoto', 'ramas'],
      );
    }
  }

  protected fetch(): Promise<void> {
    const repo = this.repo()?.id;
    return this.operar<EstadoSync>('fetch', 'git_fetch', (estado) => {
      if (repo) this.sincronizar.registrarFetch(repo);
      return {
        estado,
        texto: estado.porBajar
          ? `Hay ${estado.porBajar} ${estado.porBajar === 1 ? 'commit nuevo' : 'commits nuevos'} en origin`
          : 'Sin novedades en origin',
      };
    });
  }

  protected pull(): Promise<void> {
    return this.operar<ResultadoPull>('pull', 'git_pull', (r) => ({
      estado: r.estado,
      texto: r.traidos
        ? `Actualizado desde origin: ${r.traidos} ${r.traidos === 1 ? 'commit' : 'commits'}`
        : 'Ya estabas al día con origin',
    }));
  }

  protected pedirSubida(): void {
    if (!this.puedeSubir()) return;
    this.dialogo().nativeElement.showModal();
  }

  protected async confirmarSubida(): Promise<void> {
    if (!this.dialogo().nativeElement.open || !this.puedeSubir()) return;
    const comando = this.publicar() ? 'git_publicar' : 'git_push';
    const destino = this.estado()?.destino ?? 'origin';
    await this.operar<EstadoSync>('push', comando, (estado) => ({
      estado,
      texto: `Subido a ${destino}`,
    }));
  }

  protected cerrarPanel(): void {
    this.dialogo().nativeElement.close();
  }

  protected tituloSubir(): string {
    const e = this.estado();
    if (!e?.hayOrigin) return 'Este repositorio no tiene remoto origin';
    if (!e.rama) return 'HEAD no está sobre una rama';
    return this.publicar() ? `Publicar ${e.rama} en origin` : `Subir a ${e.destino}`;
  }
}
