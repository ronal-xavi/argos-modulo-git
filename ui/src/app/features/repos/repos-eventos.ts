import { Injectable, Signal, linkedSignal, signal } from '@angular/core';

/**
 * Qué cambió en un repo:
 * - `indice`: marcar o quitar archivos del commit.
 * - `arbol`: archivos del disco (descartar, stash, pull, cambio de rama).
 * - `commits`: commit, merge, pull.
 * - `ramas`: crear, renombrar, eliminar o cambiar de rama.
 * - `remoto`: fetch, push, publicar.
 * - `stash`: guardar, recuperar, renombrar o eliminar un stash.
 */
export type QueCambio = 'indice' | 'arbol' | 'commits' | 'ramas' | 'remoto' | 'stash';

/** Un aviso: `repo` afectado y un número que crece con cada aviso que interesa. */
export interface CambioRepo {
  repo: string;
  version: number;
}

interface Aviso extends CambioRepo {
  /** `null` = cambió todo (avisos sin tipo). */
  que: readonly QueCambio[] | null;
}

/**
 * Aviso de «el repositorio cambió». Es la forma en que los lotes del módulo
 * Repos se coordinan sin llamarse entre ellos:
 *
 * - Quien **modifica** el repo llama a `avisar(repoId, que)` cuando termina,
 *   con lo que tocó (`'indice'`, `['arbol', 'stash']`...). Sin `que`, vale
 *   como «cambió todo».
 * - Quien **muestra** datos del repo lee `de(...lo que le importa)` dentro de
 *   un `effect` o `computed` y vuelve a pedir lo suyo. Así, marcar un archivo
 *   no recarga el historial, los PR ni las marcas del árbol.
 *
 * `cambio()` sigue cambiando con todos los avisos, para quien lo necesite.
 */
@Injectable({ providedIn: 'root' })
export class ReposEventos {
  private readonly _aviso = signal<Aviso>({ repo: '', version: 0, que: null });
  private readonly _cambio = signal<CambioRepo>({ repo: '', version: 0 });

  /** Cambia cada vez que algún lote avisa; `repo` es el repositorio afectado. */
  readonly cambio = this._cambio.asReadonly();

  avisar(repo: string, que?: QueCambio | readonly QueCambio[]): void {
    const version = this._cambio().version + 1;
    this._cambio.set({ repo, version });
    this._aviso.set({
      repo,
      version,
      que: que === undefined ? null : typeof que === 'string' ? [que] : que,
    });
  }

  /** Conserva el último aviso aplicable a la pestaña, incluso si cambia otro repo. */
  deRepo(repo: Signal<string>, ...tipos: QueCambio[]): Signal<CambioRepo> {
    return linkedSignal({
      source: this._aviso,
      computation: (aviso, previo): CambioRepo => {
        if (
          aviso.repo === repo() &&
          (!tipos.length || aviso.que === null || aviso.que.some((q) => tipos.includes(q)))
        ) {
          return { repo: aviso.repo, version: aviso.version };
        }
        return previo?.value ?? { repo: '', version: 0 };
      },
      equal: (a, b) => a.repo === b.repo && a.version === b.version,
    }).asReadonly();
  }

  /**
   * Señal que solo cambia con los avisos que tocan alguno de `tipos` (o que
   * no dicen qué tocaron). Su `version` es la del último aviso que le interesó.
   */
  de(...tipos: QueCambio[]): Signal<CambioRepo> {
    return linkedSignal<Aviso, CambioRepo>({
      source: this._aviso,
      computation: (aviso, previo) =>
        !previo || aviso.que === null || aviso.que.some((q) => tipos.includes(q))
          ? { repo: aviso.repo, version: aviso.version }
          : previo.value,
      equal: (a, b) => a.repo === b.repo && a.version === b.version,
    }).asReadonly();
  }
}
