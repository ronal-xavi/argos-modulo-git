import { Injectable, signal } from '@angular/core';
import { PestanaStash } from './tipos-stash';

/**
 * Si el diálogo de stash está abierto y en qué pestaña. Lo usan el menú de
 * Cambios, el menú de cada archivo y la paleta.
 */
@Injectable({ providedIn: 'root' })
export class StashService {
  readonly abierto = signal(false);
  readonly pestana = signal<PestanaStash>('guardados');
  /** Archivos marcados al abrir; `null` = los de siempre; `undefined` = ya se aplicaron. */
  private preseleccion: string[] | null | undefined;

  /** Abre el diálogo. Con `rutas`, solo esos archivos llegan marcados. */
  abrir(pestana: PestanaStash = 'guardados', rutas: string[] | null = null): void {
    this.preseleccion = rutas;
    this.pestana.set(pestana);
    this.abierto.set(true);
  }

  cerrar(): void {
    this.abierto.set(false);
  }

  /** Entrega la selección inicial una sola vez por apertura. */
  tomarPreseleccion(): string[] | null | undefined {
    const pre = this.preseleccion;
    this.preseleccion = undefined;
    return pre;
  }
}
