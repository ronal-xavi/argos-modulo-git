import { Injectable, signal } from '@angular/core';

/**
 * Lo que Archivos usaba de las ventanas de Core. En el módulo no hay ventanas propias:
 * Core desacopla el módulo entero, así que todo esto es fijo.
 */
@Injectable({ providedIn: 'root' })
export class VentanasService {
  readonly disponible = false;
  readonly iniciada = signal(true).asReadonly();
  readonly ocupado = signal(false).asReadonly();
  readonly propia = signal<{ tipo: string } | null>(null).asReadonly();
  /** Archivos está a la vista mientras su elemento está montado. */
  readonly archivosActivos = signal(true).asReadonly();

  modulo(_modulo?: string): undefined {
    return undefined;
  }

  desacoplarArchivo(_ruta: string): void {}
}
