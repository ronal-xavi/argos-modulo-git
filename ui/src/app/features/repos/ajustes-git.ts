import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { ARGOS } from '@argos/ui';
import { ErrorArgos } from '../../core/ipc/tipos';
import { Icono } from '../../shared/ui/icono/icono';
import { ReposStore } from './repos.store';
import { ReposEventos } from './repos-eventos';
import { ConfigWorkspace, Proveedor } from './tipos';

interface Datos {
  config: ConfigWorkspace;
  workspace: string;
  nombre: string;
  aviso?: string;
  origen?: { tipo: Proveedor; organizacion: string; proyecto: string; repo: string };
}
type Accion = 'guardar' | 'probar' | 'borrar_token';
@Component({
  selector: 'ar-ajustes-git',
  imports: [Icono],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './ajustes-git.html',
  styleUrl: './ajustes-git.scss',
})
export class AjustesGit {
  private readonly api = inject(ARGOS);
  private readonly store = inject(ReposStore);
  private readonly eventos = inject(ReposEventos);
  private readonly dialogo = viewChild.required<ElementRef<HTMLDialogElement>>('dialogo');
  private readonly pat = viewChild<ElementRef<HTMLInputElement>>('pat');
  private repo?: string;
  private revision = 0;
  protected readonly datos = signal<Datos | null>(null);
  protected readonly ocupado = signal(false);
  protected readonly error = signal('');
  protected readonly aviso = signal('');
  protected readonly modos = [
    ['auto', 'Automático'],
    ['azure', 'Azure DevOps'],
    ['github', 'GitHub'],
  ] as const;
  constructor() {
    inject(DestroyRef).onDestroy(this.api.workspace.alCambiar(() => this.cerrar()));
  }
  async abrir() {
    if (!this.api.workspace.actual()) {
      this.api.avisos.info('Abre un workspace para configurar Git.');
      return;
    }
    if (this.dialogo().nativeElement.open) return;
    const rev = ++this.revision;
    this.repo = this.store.actual()?.id;
    this.error.set('');
    this.aviso.set('');
    this.datos.set(null);
    this.dialogo().nativeElement.showModal();
    try {
      const d = await this.api.invocar<Datos>('git_config_leer', { repo: this.repo });
      if (rev === this.revision) this.datos.set(d);
    } catch (e) {
      if (rev === this.revision) this.error.set(ErrorArgos.desde(e).message);
    }
  }
  protected cerrar() {
    this.revision++;
    this.limpiar();
    this.dialogo().nativeElement.close();
    this.datos.set(null);
    this.ocupado.set(false);
  }
  protected limpiar() {
    const input = this.pat()?.nativeElement;
    if (input) input.value = '';
    this.aviso.set('');
    this.error.set('');
  }
  protected modo(d: Datos, m: 'auto' | Proveedor) {
    this.limpiar();
    d.config.automatico = m === 'auto';
    if (m !== 'auto') d.config.proveedor = m;
  }
  protected destino(d: Datos) {
    const o = d.origen,
      c = d.config;
    if (!this.repo && !c.automatico && c.proveedor === 'azure' && c.organizacion.trim()) {
      return 'azure:' + c.organizacion.trim();
    }
    if (!o || (!c.automatico && c.proveedor !== o.tipo)) return '';
    const cuenta = o.tipo === 'azure' ? c.organizacion : c.cuenta;
    return o.tipo + ':' + (c.automatico ? o.organizacion : cuenta.trim() || o.organizacion);
  }
  protected async ejecutar(d: Datos, accion: Accion) {
    if (this.ocupado()) return;
    const rev = this.revision;
    const destino = this.destino(d);
    this.ocupado.set(true);
    this.error.set('');
    this.aviso.set('');
    try {
      if (
        accion === 'borrar_token' &&
        !(await this.api.avisos.confirmar(
          '¿Eliminar el token de ' + destino + '? Se usa en todos sus repositorios.',
        ))
      )
        return;
      if (rev !== this.revision) return;
      const token = accion === 'borrar_token' ? undefined : this.pat()?.nativeElement.value.trim();
      await this.api.invocar('git_config_' + accion, {
        workspace: d.workspace,
        repo: this.repo,
        config: d.config,
        destino,
        token,
      });
      if (rev !== this.revision) return;
      if (accion === 'probar') {
        this.aviso.set('Conexión correcta. Se pudo consultar el repositorio.');
        return;
      }
      this.limpiar();
      if (this.repo) this.eventos.avisar(this.repo);
      if (accion === 'guardar') {
        this.api.avisos.info('Configuración de Git guardada.');
        this.cerrar();
      } else this.aviso.set('Token eliminado.');
    } catch (e) {
      if (rev === this.revision) this.error.set(ErrorArgos.desde(e).message);
    } finally {
      if (rev === this.revision) this.ocupado.set(false);
    }
  }
}
