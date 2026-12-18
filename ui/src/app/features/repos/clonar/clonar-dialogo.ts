import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { IpcService } from '../../../core/ipc/ipc.service';
import { ErrorArgos } from '../../../core/ipc/tipos';
import { WorkspacesService } from '../../../core/workspaces/workspaces.service';
import { DialogoAjustable } from '../../../shared/ui/dialogo-ajustable/dialogo-ajustable';
import { Icono } from '../../../shared/ui/icono/icono';
import { ReposStore } from '../repos.store';

interface Elemento {
  id: string;
  name: string;
}

interface Catalogo {
  organizacion: string;
  preferido: string;
  proyectos: Elemento[];
}

interface Resultado {
  nombre: string;
  error: string | null;
}

@Component({
  selector: 'ar-clonar-dialogo',
  imports: [DialogoAjustable, Icono],
  templateUrl: './clonar-dialogo.html',
  styleUrl: './clonar-dialogo.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ClonarDialogo {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(ReposStore);
  private readonly dialogo = viewChild.required<ElementRef<HTMLDialogElement>>('dialogo');
  protected readonly activo = inject(WorkspacesService).actual;
  protected readonly workspace = signal('');
  protected readonly modo = signal<'azure' | 'url'>('azure');
  protected readonly catalogo = signal<Catalogo | null>(null);
  protected readonly proyecto = signal('');
  protected readonly repos = signal<Elemento[]>([]);
  protected readonly filtro = signal('');
  protected readonly seleccion = signal<ReadonlySet<string>>(new Set());
  protected readonly url = signal('');
  protected readonly destino = signal('');
  protected readonly cargando = signal(false);
  protected readonly eligiendo = signal(false);
  protected readonly clonando = signal(false);
  protected readonly errorCatalogo = signal('');
  protected readonly error = signal('');
  protected readonly resultados = signal<Resultado[]>([]);
  protected readonly visibles = computed(() => {
    const texto = this.filtro().trim().toLocaleLowerCase();
    return this.repos().filter((repo) => repo.name.toLocaleLowerCase().includes(texto));
  });
  protected readonly todosMarcados = computed(
    () =>
      this.visibles().length > 0 && this.visibles().every((repo) => this.seleccion().has(repo.id)),
  );
  protected readonly nombreUrl = computed(() => {
    const entrada = this.url().trim().replace(/\/+$/, '');
    const ultimo = entrada.match(/[:/]([^/:?#]+?)(?:\.git)?$/)?.[1];
    if (!ultimo) return '';
    try {
      const nombre = decodeURIComponent(ultimo);
      return nombre === '.' || nombre === '..' || /[/\\]/.test(nombre) ? '' : nombre;
    } catch {
      return '';
    }
  });
  private consulta = 0;
  private sesion = 0;

  abrir(): void {
    const workspace = this.activo()?.id;
    if (!workspace || !this.ipc.disponible || this.dialogo().nativeElement.open) return;
    this.sesion++;
    this.workspace.set(workspace);
    this.modo.set('azure');
    this.catalogo.set(null);
    this.proyecto.set('');
    this.repos.set([]);
    this.seleccion.set(new Set());
    this.filtro.set('');
    this.url.set('');
    this.destino.set('');
    this.errorCatalogo.set('');
    this.error.set('');
    this.resultados.set([]);
    this.dialogo().nativeElement.showModal();
    void this.cargarProyectos();
  }

  protected cerrar(evento?: Event): void {
    evento?.preventDefault();
    if (this.clonando() || this.eligiendo()) return;
    this.consulta++;
    this.sesion++;
    this.dialogo().nativeElement.close();
  }

  protected cambiarModo(modo: 'azure' | 'url'): void {
    this.modo.set(modo);
    this.resultados.set([]);
    this.error.set('');
  }

  protected async cargarProyectos(): Promise<void> {
    const workspace = this.workspace();
    const orden = ++this.consulta;
    this.cargando.set(true);
    this.errorCatalogo.set('');
    try {
      const datos = await this.ipc.call<Catalogo>('clon_proyectos', { workspace });
      if (this.consulta !== orden) return;
      this.catalogo.set(datos);
      const inicial = datos.proyectos.find(
        (p) => p.name === datos.preferido || p.id === datos.preferido,
      );
      await this.cambiarProyecto(inicial?.id ?? datos.proyectos[0]?.id ?? '');
    } catch (error) {
      if (this.consulta === orden) this.errorCatalogo.set(ErrorArgos.desde(error).message);
    } finally {
      if (this.consulta === orden) this.cargando.set(false);
    }
  }

  protected async cambiarProyecto(proyecto: string): Promise<void> {
    const orden = ++this.consulta;
    this.proyecto.set(proyecto);
    this.repos.set([]);
    this.seleccion.set(new Set());
    this.filtro.set('');
    this.errorCatalogo.set('');
    this.cargando.set(!!proyecto);
    if (!proyecto) return;
    try {
      const repos = await this.ipc.call<Elemento[]>('clon_repos', {
        workspace: this.workspace(),
        proyecto,
      });
      if (this.consulta === orden) this.repos.set(repos);
    } catch (error) {
      if (this.consulta === orden) this.errorCatalogo.set(ErrorArgos.desde(error).message);
    } finally {
      if (this.consulta === orden) this.cargando.set(false);
    }
  }

  protected marcar(ids: string[], marcado: boolean): void {
    this.seleccion.update((seleccion) => {
      const copia = new Set(seleccion);
      for (const id of ids) {
        if (marcado) copia.add(id);
        else copia.delete(id);
      }
      return copia;
    });
  }

  protected marcarVisibles(marcado: boolean): void {
    this.marcar(
      this.visibles().map((repo) => repo.id),
      marcado,
    );
  }

  protected async elegirDestino(): Promise<void> {
    this.eligiendo.set(true);
    this.error.set('');
    try {
      const ruta = await this.ipc.call<string | null>('clon_destino', {
        workspace: this.workspace(),
      });
      if (ruta) this.destino.set(ruta);
    } catch (error) {
      this.error.set(ErrorArgos.desde(error).message);
    } finally {
      this.eligiendo.set(false);
    }
  }

  protected async clonar(): Promise<void> {
    const workspace = this.workspace();
    if (!this.destino() || this.activo()?.id !== workspace || this.clonando() || this.eligiendo())
      return;
    const secreto =
      this.modo() === 'azure'
        ? { tipo: 'azure', proyecto: this.proyecto(), repos: [...this.seleccion()] }
        : { tipo: 'url', url: this.url().trim() };
    this.clonando.set(true);
    this.error.set('');
    this.resultados.set([]);
    const sesion = this.sesion;
    try {
      const resultados = await this.ipc.call<Resultado[]>('clon_ejecutar', { workspace, secreto });
      if (this.sesion !== sesion) return;
      this.resultados.set(resultados);
      if (secreto.tipo === 'azure' && secreto.repos) {
        const exitosos = new Set(resultados.filter((r) => !r.error).map((r) => r.nombre));
        this.marcar(
          this.repos()
            .filter((r) => exitosos.has(r.name))
            .map((r) => r.id),
          false,
        );
      }
      if (this.activo()?.id === workspace) await this.store.recargar();
    } catch (error) {
      this.error.set(ErrorArgos.desde(error).message);
    } finally {
      this.clonando.set(false);
    }
  }
}
