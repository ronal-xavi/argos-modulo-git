import { Injectable, signal } from '@angular/core';

export type PedidoSync = 'fetch' | 'push';

/**
 * Pide a `ar-sincronizar` un fetch o un push desde otro lugar del módulo
 * (por ejemplo, el estado vacío de Cambios). El push sigue pidiendo confirmar
 * el destino en la cabecera.
 */
@Injectable({ providedIn: 'root' })
export class SincronizarService {
  private contador = 0;
  readonly pedido = signal<{ operacion: PedidoSync; id: number } | null>(null);

  pedir(operacion: PedidoSync): void {
    this.pedido.set({ operacion, id: ++this.contador });
  }

  /**
   * Hora del último fetch correcto de cada repo (milisegundos). Vive solo en la
   * memoria de la sesión, como `rs.fetched` de la maqueta.
   */
  private readonly fetches = signal<Readonly<Record<string, number>>>({});
  readonly ultimoFetch = this.fetches.asReadonly();

  registrarFetch(repo: string, cuando = Date.now()): void {
    this.fetches.update((f) => ({ ...f, [repo]: cuando }));
  }
}
