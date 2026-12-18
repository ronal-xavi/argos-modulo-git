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
import { RegistroComandos } from '../../../core/comandos/registro-comandos';
import { IpcService } from '../../../core/ipc/ipc.service';
import { ErrorArgos } from '../../../core/ipc/tipos';
import { Icono } from '../../../shared/ui/icono/icono';
import { atraparTabulacion } from '../../../shared/ui/foco';
import { ReposEventos } from '../repos-eventos';
import { ReposStore } from '../repos.store';
import { StashService } from '../stash/stash.service';
import { comandosRamas } from './comandos-ramas';
import { AYUDA_NOMBRE_RAMA, nombreRamaValido } from './nombre-rama';
import { RamasService } from './ramas.service';
import { AccionRama, Fusion, Rama, VistaRamas } from './tipos-ramas';
import { DialogoAjustable } from '../../../shared/ui/dialogo-ajustable/dialogo-ajustable';

interface Mensaje {
  tipo: 'ok' | 'mal' | 'aviso';
  texto: string;
}

/**
 * Ramas (lote H): botón de la cabecera con la rama actual y su diálogo para
 * listar, buscar, cambiar, crear, renombrar, fusionar y eliminar. Las
 * protegidas no se eliminan ni se renombran. Cada cambio avisa con
 * `ReposEventos.avisar`.
 */
@Component({
  selector: 'ar-ramas',
  imports: [Icono, DialogoAjustable],
  templateUrl: './ramas.html',
  styleUrl: './ramas.scss',
  host: { '(document:keydown.escape)': 'alEscape()' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Ramas {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(ReposStore);
  private readonly eventos = inject(ReposEventos);
  private readonly servicio = inject(RamasService);
  private readonly stash = inject(StashService);

  protected readonly repo = this.store.actual;
  protected readonly abierto = this.servicio.abierto;
  protected readonly creando = this.servicio.creando;
  protected readonly ayudaNombre = AYUDA_NOMBRE_RAMA;

  protected readonly ramas = signal<Rama[]>([]);
  protected readonly error = signal<string | null>(null);
  protected readonly vista = signal<VistaRamas>('local');
  protected readonly consulta = signal('');
  protected readonly ocupado = signal(false);
  protected readonly mensaje = signal<Mensaje | null>(null);
  protected readonly ofrecerStash = signal(false);
  protected readonly confirmar = signal<AccionRama | null>(null);
  protected readonly menu = signal<string | null>(null);
  protected readonly renombrando = signal<{ rama: string; valor: string } | null>(null);

  protected readonly nombreNuevo = signal('');
  protected readonly desde = signal('');
  protected readonly cambiarAlCrear = signal(true);

  private readonly buscador = viewChild<ElementRef<HTMLInputElement>>('buscador');
  private readonly campoNombre = viewChild<ElementRef<HTMLInputElement>>('campoNombre');
  private readonly dialogo = viewChild<ElementRef<HTMLElement>>('dialogo');
  private focoPrevio: HTMLElement | null = null;

  protected readonly actual = computed(() => this.ramas().find((r) => r.actual) ?? null);
  protected readonly locales = computed(() => this.ramas().filter((r) => r.existeLocal));
  protected readonly remotas = computed(() => this.ramas().filter((r) => r.existeRemota));
  protected readonly visibles = computed(() => {
    const q = this.consulta().trim().toLowerCase();
    const base = this.vista() === 'local' ? this.locales() : this.remotas();
    return base.filter((r) => !q || r.nombre.toLowerCase().includes(q));
  });
  protected readonly nombreNuevoValido = computed(() =>
    nombreRamaValido(this.nombreNuevo().trim()),
  );
  protected readonly nombreNuevoTomado = computed(() =>
    this.ramas().some((r) => r.nombre === this.nombreNuevo().trim()),
  );
  protected readonly puedeCrear = computed(
    () => this.nombreNuevoValido() && !this.nombreNuevoTomado() && !this.ocupado(),
  );
  protected readonly renombreValido = computed(() => {
    const r = this.renombrando();
    return (
      !!r &&
      nombreRamaValido(r.valor.trim()) &&
      !this.ramas().some((x) => x.nombre === r.valor.trim())
    );
  });

  private pedido = 0;

  constructor() {
    const quitar = inject(RegistroComandos).registrar(
      comandosRamas(this.servicio, () => this.store.actual() !== null),
    );
    inject(DestroyRef).onDestroy(quitar);

    // Carga la lista al cambiar de repo y cuando cambian ramas, commits o el remoto.
    const cambio = this.eventos.de('ramas', 'commits', 'remoto');
    effect(() => {
      const repo = this.repo();
      cambio();
      untracked(() => void this.cargar(repo?.id ?? null));
    });

    // Al abrir: foco en el buscador, o en el nombre si se pidió una rama nueva.
    effect(() => {
      if (!this.abierto()) {
        const previo = this.focoPrevio;
        this.focoPrevio = null;
        if (previo?.isConnected) queueMicrotask(() => previo.focus());
        return;
      }
      if (!this.focoPrevio && document.activeElement instanceof HTMLElement)
        this.focoPrevio = document.activeElement;
      this.desde.set(untracked(() => this.actual()?.nombre ?? ''));
      const campo = this.creando() ? this.campoNombre() : this.buscador();
      campo?.nativeElement.focus();
    });
  }

  protected abrir(): void {
    this.reiniciar();
    this.servicio.abrir(false);
  }

  protected cerrar(): void {
    this.servicio.cerrar();
    this.reiniciar();
  }

  protected alEscape(): void {
    if (!this.abierto()) return;
    if (this.confirmar() || this.renombrando() || this.menu()) {
      this.confirmar.set(null);
      this.renombrando.set(null);
      this.menu.set(null);
    } else if (this.creando()) {
      this.servicio.creando.set(false);
    } else {
      this.cerrar();
    }
  }

  protected tecladoDialogo(evento: KeyboardEvent): void {
    atraparTabulacion(evento, this.dialogo()?.nativeElement ?? null);
  }

  private reiniciar(): void {
    this.consulta.set('');
    this.vista.set('local');
    this.mensaje.set(null);
    this.ofrecerStash.set(false);
    this.confirmar.set(null);
    this.menu.set(null);
    this.renombrando.set(null);
    this.nombreNuevo.set('');
    this.cambiarAlCrear.set(true);
  }

  private repoCargado: string | null = null;
  private async cargar(repo: string | null): Promise<void> {
    const pedido = ++this.pedido;
    if (repo !== this.repoCargado) {
      this.ramas.set([]);
      this.repoCargado = repo;
    }
    if (!repo) {
      this.ramas.set([]);
      this.error.set(null);
      return;
    }
    try {
      const lista = await this.ipc.call<Rama[]>('git_ramas', { repo }, (l) => `${l.length} ramas`);
      if (pedido !== this.pedido) return;
      this.ramas.set(lista);
      this.error.set(null);
    } catch (e) {
      if (pedido !== this.pedido) return;
      this.ramas.set([]);
      this.error.set(ErrorArgos.desde(e).message);
    }
  }

  /** Llama a un comando que modifica el repo, avisa a los demás lotes y refresca la lista. */
  private async modificar<T>(
    comando: string,
    args: Record<string, unknown>,
    exito: (r: T) => string,
  ): Promise<boolean> {
    const repo = this.repo();
    if (!repo) return false;
    this.ocupado.set(true);
    this.mensaje.set(null);
    this.ofrecerStash.set(false);
    try {
      const r = await this.ipc.call<T>(comando, { repo: repo.id, ...args });
      this.mensaje.set({ tipo: 'ok', texto: exito(r) });
      return true;
    } catch (e) {
      const error = ErrorArgos.desde(e);
      // Los códigos de Git no están en la unión `CodigoError` del núcleo.
      const codigo: string = error.codigo;
      if (codigo === 'cambios_locales') this.ofrecerStash.set(true);
      this.mensaje.set({
        tipo: codigo === 'cambios_locales' || codigo === 'conflicto' ? 'aviso' : 'mal',
        texto: error.message,
      });
      return false;
    } finally {
      this.ocupado.set(false);
      this.eventos.avisar(repo.id);
      await this.cargar(repo.id);
    }
  }

  protected async cambiar(rama: Rama): Promise<void> {
    const creaLocal = !rama.existeLocal;
    const ok = await this.modificar<void>('git_cambiar_rama', { rama: rama.nombre }, () =>
      creaLocal ? `Rama local ${rama.nombre} creada y activa` : `Ahora en ${rama.nombre}`,
    );
    if (ok) this.cerrarTrasExito();
  }

  protected async crear(): Promise<void> {
    if (!this.puedeCrear()) return;
    const nombre = this.nombreNuevo().trim();
    const cambiar = this.cambiarAlCrear();
    const ok = await this.modificar<void>(
      'git_crear_rama',
      { rama: nombre, desde: this.desde() || this.actual()?.nombre, cambiar },
      () => (cambiar ? `Rama ${nombre} creada y activa` : `Rama ${nombre} creada`),
    );
    if (!ok) return;
    if (cambiar) {
      this.cerrarTrasExito();
    } else {
      this.nombreNuevo.set('');
      this.servicio.creando.set(false);
      this.vista.set('local');
    }
  }

  protected async renombrar(): Promise<void> {
    const r = this.renombrando();
    if (!r || !this.renombreValido()) return;
    const nuevo = r.valor.trim();
    const ok = await this.modificar<void>(
      'git_renombrar_rama',
      { rama: r.rama, nuevo },
      () => `Rama renombrada a ${nuevo}`,
    );
    if (ok) this.renombrando.set(null);
  }

  protected async confirmarAccion(): Promise<void> {
    const accion = this.confirmar();
    if (!accion) return;
    this.confirmar.set(null);
    switch (accion.tipo) {
      case 'fusionar': {
        const destino = this.actual()?.nombre ?? 'la rama actual';
        await this.modificar<Fusion>('git_merge', { origen: accion.rama }, (f) =>
          f.yaActualizada
            ? `${destino} ya contenía ${accion.rama}`
            : `Fusionada ${accion.rama} en ${destino}`,
        );
        break;
      }
      case 'eliminar-local':
        await this.modificar<void>(
          'git_eliminar_rama',
          { rama: accion.rama },
          () => `Rama local ${accion.rama} eliminada`,
        );
        break;
      case 'eliminar-remota':
        await this.modificar<void>(
          'git_eliminar_rama_remota',
          { rama: accion.rama },
          () => `Rama origin/${accion.rama} eliminada`,
        );
        break;
    }
  }

  private cerrarTrasExito(): void {
    this.servicio.cerrar();
    this.reiniciar();
  }

  protected guardarEnStash(): void {
    this.cerrar();
    this.stash.abrir('guardados');
  }

  protected alternarMenu(rama: string): void {
    this.menu.update((m) => (m === rama ? null : rama));
    this.confirmar.set(null);
  }

  protected empezarRenombre(rama: Rama): void {
    this.menu.set(null);
    this.renombrando.set({ rama: rama.nombre, valor: rama.nombre });
  }

  protected pedirConfirmacion(accion: AccionRama): void {
    this.menu.set(null);
    this.renombrando.set(null);
    this.confirmar.set(accion);
  }

  /** Por qué una acción no está disponible, o `null` si lo está. */
  protected motivo(
    rama: Rama,
    accion: 'fusionar' | 'renombrar' | 'eliminar-local' | 'eliminar-remota',
  ): string | null {
    switch (accion) {
      case 'fusionar':
        if (rama.actual) return 'Es la rama actual';
        if (!rama.existeLocal) return 'Cámbiate a ella primero para crear la local';
        if (this.actual()?.protegida)
          return `${this.actual()?.nombre} es una rama protegida: crea un pull request`;
        return null;
      case 'renombrar':
        if (!rama.existeLocal) return 'Solo existe en origin';
        return rama.protegida ? 'Rama protegida' : null;
      case 'eliminar-local':
        if (!rama.existeLocal) return 'No existe en local';
        if (rama.actual) return 'Es la rama actual';
        return rama.protegida ? 'Rama protegida' : null;
      case 'eliminar-remota':
        if (!rama.existeRemota) return 'No existe en origin';
        return rama.protegida ? 'Rama protegida' : null;
    }
  }

  protected mostrarFormulario(mostrar: boolean): void {
    this.servicio.creando.set(mostrar);
    if (mostrar) this.nombreNuevo.set('');
  }

  protected escribirNombre(valor: string): void {
    this.nombreNuevo.set(valor);
  }

  protected opcionesDesde(): string[] {
    return this.ramas().map((r) => r.nombre);
  }

  protected etiquetaActual(): string {
    const r = this.actual();
    const resumen = this.store.resumen();
    if (!this.repo()) return 'Ramas';
    return (
      r?.nombre ??
      (resumen?.repo === this.repo()?.id ? resumen?.rama : null) ??
      (this.error() ? 'Error al leer ramas' : 'HEAD sin rama')
    );
  }
}
