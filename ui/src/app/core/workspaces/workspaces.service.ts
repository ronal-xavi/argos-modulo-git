import { DestroyRef, Injectable, computed, inject, signal } from '@angular/core';
import { ARGOS, type Workspace as WorkspaceArgos } from '@argos/ui';
import { Workspace } from '../ipc/tipos';

function convertir(ws: WorkspaceArgos | null): Workspace | null {
  return ws ? { id: ws.id, nombre: ws.nombre, raiz: ws.ruta } : null;
}

/**
 * En el módulo, el workspace es el que Core tiene activo (`argos.workspace`). Abrir,
 * quitar o cambiar de workspace se hace desde Core.
 */
@Injectable({ providedIn: 'root' })
export class WorkspacesService {
  private readonly argos = inject(ARGOS);
  private readonly _actual = signal<Workspace | null>(convertir(this.argos.workspace.actual()));
  readonly actual = this._actual.asReadonly();
  readonly lista = computed(() => {
    const ws = this._actual();
    return ws ? [ws] : [];
  });
  readonly error = signal<string | null>(null);

  constructor() {
    const quitar = this.argos.workspace.alCambiar((ws) => this._actual.set(convertir(ws)));
    inject(DestroyRef).onDestroy(quitar);
  }

  async cargar(): Promise<void> {}

  async abrir(): Promise<void> {
    this.argos.avisos.info('Abre o cambia el workspace desde la barra de Argos Core.');
  }
}
