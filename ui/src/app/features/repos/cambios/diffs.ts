import {
  FilaResaltable,
  MAX_CARACTERES_RESALTADO,
  MAX_LINEAS_RESALTADO,
  Resaltador,
  TokenLinea,
  resaltarDiff,
} from '../../../shared/diff/resaltar-diff';
import { ArchivoGit, BloqueDiff, DiffGit } from './tipos';

/** Colores de sintaxis de un diff, por id de línea. */
export type Colores = ReadonlyMap<number, TokenLinea[]>;

/** Un diff listo para pintar: el de `git_diff` y, si ya se calcularon, sus colores. */
export interface DiffListo {
  diff: DiffGit;
  colores: Colores | null;
}

/** Archivos que se precargan como máximo después de cada estado. */
export const MAX_PRECARGA = 30;
/** No se precarga un archivo con más líneas cambiadas que esto (`+a −d`). */
export const MAX_LINEAS_PRECARGA = 2000;
/** Diffs que se guardan como máximo; al pasar, se olvida el usado hace más tiempo. */
export const MAX_DIFFS = 64;

/**
 * Lo que el estado sabe de un archivo (marca, si está preparado y sus cifras).
 * Si cambia, su diff guardado ya no sirve.
 */
export function firmaArchivo(partes: { pendiente?: ArchivoGit; incluido?: ArchivoGit }): string {
  return JSON.stringify([partes.pendiente ?? null, partes.incluido ?? null]);
}

/** Colorea un diff con la gramática de su archivo (cada bloque `@@` entero, por lado). */
export function colorear(diff: DiffGit, ruta: string, resaltar: Resaltador): Colores {
  const filas: FilaResaltable[] = [];
  const ids: number[] = [];
  for (const bloque of diff.bloques) {
    filas.push({ tipo: 'bloque', texto: bloque.titulo });
    ids.push(-1);
    for (const linea of bloque.lineas) {
      filas.push({
        tipo: linea.tipo === '+' ? 'add' : linea.tipo === '-' ? 'del' : 'ctx',
        texto: linea.texto,
      });
      ids.push(linea.id);
    }
  }
  const mapa = new Map<number, TokenLinea[]>();
  resaltarDiff(filas, ruta, resaltar).forEach((trozos, i) => {
    if (trozos && ids[i] >= 0) mapa.set(ids[i], trozos);
  });
  return mapa;
}

/**
 * Parte un diff en grupos de bloques `@@` enteros de al menos `lineas` líneas,
 * para colorear primero lo que se ve y el resto después. Un bloque no se parte:
 * cada uno se colorea entero, como en `resaltarDiff`. Un diff que no se
 * colorea (pasa los límites de `resaltarDiff`) queda en un solo grupo.
 */
export function gruposParaColorear(diff: DiffGit, lineas: number): DiffGit[] {
  const total = diff.bloques.reduce((n, b) => n + b.lineas.length + 1, 0);
  const largas = diff.bloques.some((b) =>
    b.lineas.some((l) => l.texto.length > MAX_CARACTERES_RESALTADO),
  );
  if (total > MAX_LINEAS_RESALTADO || largas) return [diff];
  const grupos: DiffGit[] = [];
  let actual: BloqueDiff[] = [];
  let cuenta = 0;
  for (const bloque of diff.bloques) {
    actual.push(bloque);
    cuenta += bloque.lineas.length;
    if (cuenta >= lineas) {
      grupos.push({ ...diff, bloques: actual });
      actual = [];
      cuenta = 0;
    }
  }
  if (actual.length || !grupos.length) grupos.push({ ...diff, bloques: actual });
  return grupos;
}

interface Entrada extends DiffListo {
  firma: string;
}

/**
 * Diffs de Cambios en memoria, por repo y ruta (`repo\0ruta`), con la firma
 * del archivo en el estado con que se pidieron. Un archivo cuya entrada del
 * estado cambió no se encuentra; un aviso del disco o de un commit vacía el
 * repo entero (`vaciar`).
 */
export class DiffsEnMemoria {
  private readonly entradas = new Map<string, Entrada>();
  /** Crece con cada `vaciar`: lo pedido antes no se guarda al llegar. */
  private generacion = 0;

  get version(): number {
    return this.generacion;
  }

  obtener(clave: string, firma: string): DiffListo | undefined {
    const entrada = this.entradas.get(clave);
    if (!entrada) return undefined;
    if (entrada.firma !== firma) {
      this.entradas.delete(clave);
      return undefined;
    }
    // Al final del orden: la usada hace más tiempo es la primera.
    this.entradas.delete(clave);
    this.entradas.set(clave, entrada);
    return entrada;
  }

  /** Guarda un diff pedido en la generación `version`; si ya hubo un `vaciar`, no. */
  guardar(clave: string, firma: string, diff: DiffGit, version: number): void {
    if (version !== this.generacion) return;
    const previa = this.entradas.get(clave);
    const colores =
      previa?.firma === firma && previa.diff.version === diff.version ? previa.colores : null;
    this.entradas.delete(clave);
    this.entradas.set(clave, { firma, diff, colores });
    while (this.entradas.size > MAX_DIFFS) {
      const vieja = this.entradas.keys().next().value;
      if (vieja === undefined) break;
      this.entradas.delete(vieja);
    }
  }

  /** Colores ya calculados de un diff guardado, si es esa misma versión. */
  colores(clave: string, version: string): Colores | null {
    const entrada = this.entradas.get(clave);
    return entrada?.diff.version === version ? entrada.colores : null;
  }

  guardarColores(clave: string, version: string, colores: Colores): void {
    const entrada = this.entradas.get(clave);
    if (entrada?.diff.version === version) this.entradas.set(clave, { ...entrada, colores });
  }

  /** Olvida lo de un repo (o todo, sin repo). Lo que estaba en camino no se guarda. */
  vaciar(repo?: string): void {
    this.generacion++;
    if (repo === undefined) {
      this.entradas.clear();
      return;
    }
    for (const clave of [...this.entradas.keys()]) {
      if (clave.startsWith(`${repo}\0`)) this.entradas.delete(clave);
    }
  }
}
