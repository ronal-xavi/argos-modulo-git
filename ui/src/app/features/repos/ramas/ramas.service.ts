import { Injectable, signal } from '@angular/core';

/** Si el diálogo de ramas está abierto y si trae el formulario de rama nueva. Lo usan el botón y la paleta. */
@Injectable({ providedIn: 'root' })
export class RamasService {
  readonly abierto = signal(false);
  /** `true` abre el diálogo con el formulario de «Nueva rama» a la vista. */
  readonly creando = signal(false);

  abrir(creando = false): void {
    this.creando.set(creando);
    this.abierto.set(true);
  }

  cerrar(): void {
    this.abierto.set(false);
  }
}
