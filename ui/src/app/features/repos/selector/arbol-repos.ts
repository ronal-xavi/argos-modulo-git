import { Repo } from '../tipos';

/** Una fila del selector: una carpeta que agrupa repos o un repositorio. */
export type FilaSelector =
  | {
      tipo: 'carpeta';
      clave: string;
      nombre: string;
      nivel: number;
      abierta: boolean;
      total: number;
    }
  | { tipo: 'repo'; repo: Repo; nivel: number };

interface Nodo {
  total: number;
  carpetas: Map<string, Nodo>;
  repos: Repo[];
}

/**
 * Arma el árbol de carpetas del selector a partir de la ruta relativa de cada
 * repo, como `repoModel` de la maqueta: primero las carpetas en orden
 * alfabético y después los repos de ese nivel, en el orden de la lista.
 * Las carpetas de `cerradas` no muestran su contenido.
 */
export function arbolDeRepos(
  repos: Repo[],
  cerradas: ReadonlySet<string>,
  workspace?: string,
): FilaSelector[] {
  const raiz: Nodo = { total: 0, carpetas: new Map(), repos: [] };
  for (const repo of repos) {
    const partes = repo.ruta.split('/').filter(Boolean);
    partes.pop();
    let nodo = raiz;
    for (const parte of partes) {
      let hijo = nodo.carpetas.get(parte);
      if (!hijo) {
        hijo = { total: 0, carpetas: new Map(), repos: [] };
        nodo.carpetas.set(parte, hijo);
      }
      hijo.total++;
      nodo = hijo;
    }
    nodo.repos.push(repo);
  }

  const filas: FilaSelector[] = [];
  const recorrer = (nodo: Nodo, nivel: number, prefijo: string) => {
    for (const [nombre, hijo] of [...nodo.carpetas].sort((a, b) => a[0].localeCompare(b[0]))) {
      const clave = `${prefijo}/${nombre}`;
      const abierta = !cerradas.has(clave);
      filas.push({ tipo: 'carpeta', clave, nombre, nivel, abierta, total: hijo.total });
      if (abierta) recorrer(hijo, nivel + 1, clave);
    }
    for (const repo of nodo.repos) filas.push({ tipo: 'repo', repo, nivel });
  };
  if (workspace && repos.length) {
    const abierta = !cerradas.has('');
    filas.push({
      tipo: 'carpeta',
      clave: '',
      nombre: workspace,
      nivel: 0,
      abierta,
      total: repos.length,
    });
    if (!abierta) return filas;
  }
  recorrer(raiz, workspace ? 1 : 0, '');
  return filas;
}
