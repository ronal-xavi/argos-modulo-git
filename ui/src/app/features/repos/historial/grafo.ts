import { Commit } from './tipos-historial';

/** Un tramo vertical de un carril que cruza la fila sin tocar su commit. */
export interface TramoGrafo {
  carril: number;
  color: number;
}

/** Una curva entre el commit de la fila y otro carril. */
export interface ConectorGrafo {
  carril: number;
  color: number;
  /** `arriba`: viene de una fila anterior; `abajo`: va hacia una fila posterior. */
  sentido: 'arriba' | 'abajo';
}

export interface FilaGrafo {
  hash: string;
  carril: number;
  color: number;
  /** Hay una línea que llega al commit desde arriba. */
  llegaDesdeArriba: boolean;
  /** Hay una línea que sale del commit hacia abajo en su mismo carril. */
  sigueHaciaAbajo: boolean;
  pasan: TramoGrafo[];
  conectores: ConectorGrafo[];
}

export interface Grafo {
  filas: FilaGrafo[];
  /** Cantidad de carriles que usa el grafo entero (para el ancho de la columna). */
  carriles: number;
}

/**
 * Reparte los commits en carriles. Espera el orden de `git log --topo-order`:
 * cada commit aparece antes que sus padres. Cada carril recuerda qué commit
 * espera; un commit toma el carril que lo esperaba (o uno libre si nadie lo
 * esperaba) y reparte a sus padres: el primero sigue en el mismo carril y los
 * demás (fusiones) abren o se unen a otro.
 *
 * Es lineal en commits por carriles abiertos, así que 2 000 commits son instantáneos.
 */
export function calcularGrafo(commits: readonly Commit[]): Grafo {
  const esperando: (string | null)[] = [];
  const colorDe: number[] = [];
  let siguienteColor = 0;
  let maximo = 1;
  const filas: FilaGrafo[] = [];

  const libre = (): number => {
    const i = esperando.indexOf(null);
    if (i >= 0) return i;
    esperando.push(null);
    return esperando.length - 1;
  };

  for (const c of commits) {
    const llegan = esperando.flatMap((h, i) => (h === c.hash ? [i] : []));
    const llegaDesdeArriba = llegan.length > 0;
    let carril: number;
    if (llegaDesdeArriba) {
      carril = llegan[0];
    } else {
      carril = libre();
      colorDe[carril] = siguienteColor++;
    }
    const color = colorDe[carril];

    const pasan: TramoGrafo[] = [];
    esperando.forEach((h, i) => {
      if (h !== null && h !== c.hash) pasan.push({ carril: i, color: colorDe[i] });
    });

    const conectores: ConectorGrafo[] = [];
    for (const i of llegan.slice(1)) {
      conectores.push({ carril: i, color: colorDe[i], sentido: 'arriba' });
      esperando[i] = null;
    }
    esperando[carril] = null;

    let sigueHaciaAbajo = false;
    c.padres.forEach((padre, k) => {
      const existente = esperando.indexOf(padre);
      if (k === 0) {
        if (existente >= 0) {
          conectores.push({ carril: existente, color: colorDe[existente], sentido: 'abajo' });
        } else {
          esperando[carril] = padre;
          sigueHaciaAbajo = true;
        }
        return;
      }
      if (existente >= 0) {
        conectores.push({ carril: existente, color: colorDe[existente], sentido: 'abajo' });
      } else {
        const nuevo = libre();
        esperando[nuevo] = padre;
        colorDe[nuevo] = siguienteColor++;
        conectores.push({ carril: nuevo, color: colorDe[nuevo], sentido: 'abajo' });
      }
    });

    while (esperando.length > 0 && esperando[esperando.length - 1] === null) esperando.pop();
    const usados = Math.max(
      carril + 1,
      ...pasan.map((p) => p.carril + 1),
      ...conectores.map((k) => k.carril + 1),
    );
    maximo = Math.max(maximo, usados);
    filas.push({
      hash: c.hash,
      carril,
      color,
      llegaDesdeArriba,
      sigueHaciaAbajo,
      pasan,
      conectores,
    });
  }
  return { filas, carriles: maximo };
}
