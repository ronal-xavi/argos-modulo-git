import { Injectable, inject, signal } from '@angular/core';
import { ARGOS } from '@argos/ui';

export type TipoAviso = 'ok' | 'bad' | 'warn' | 'info';

export interface Aviso {
  id: number;
  mensaje: string;
  tipo: TipoAviso;
}

/** Cuánto dura un aviso en pantalla. Se pausa mientras el mouse está encima. */
export const DURACION_AVISO = 5000;
const MAXIMO = 4;

/** Deduce el tipo del texto, como la maqueta, cuando quien avisa no lo indica. */
export function tipoDeAviso(mensaje: string): TipoAviso {
  if (
    /no se pudo|\(línea \d+\)|no es un archivo de texto|pesa más de|^no se puede|error|falló/i.test(
      mensaje,
    )
  )
    return 'bad';
  if (
    /^(Escribe|Empieza|Esa |Ese |Tienes|Haz |Elige|Marca|Agranda|No hay|Solo se pueden)/.test(
      mensaje,
    )
  )
    return 'warn';
  if (
    /creado|creada|guardado|copiad|actualizado|agregado|restablecid|renombrado|quitado|eliminado|descartad|fijada|^listo|válido|reemplazo|formateado|minificado|ordenadas|papelera|volvieron|desacopl/i.test(
      mensaje,
    ) &&
    !/^Ya /.test(mensaje)
  )
    return 'ok';
  return 'info';
}

/** En el módulo, los avisos los muestra Core (`argos.avisos`). */
@Injectable({ providedIn: 'root' })
export class AvisosService {
  private readonly argos = inject(ARGOS);
  private siguiente = 1;
  readonly lista = signal<Aviso[]>([]).asReadonly();

  avisar(mensaje: string, tipo: TipoAviso = tipoDeAviso(mensaje)): number {
    if (tipo === 'bad') this.argos.avisos.error(mensaje);
    else this.argos.avisos.info(mensaje);
    return this.siguiente++;
  }

  cerrar(_id: number): void {}
}
