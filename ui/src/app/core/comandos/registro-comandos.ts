import { Injectable, computed, signal } from '@angular/core';
import { Comando } from './comando';

/**
 * Orden de los grupos en la paleta, el de la maqueta (`commands()`). El grupo es
 * el texto antes de `:` en el nombre; los comandos sin grupo se ubican por su
 * nombre en `SIN_GRUPO`. Un grupo desconocido va antes de `Abrir configuración`.
 */
const ORDEN_GRUPOS = [
  'JSON',
  'Archivo',
  'Pestaña',
  'Workspace',
  'Editor',
  'Comparar',
  'Comparación',
  'Buscar',
  'Texto',
  'Ver',
  'Tema',
  'Ventana',
  'Diseño',
  'Ir a',
];
const SIN_GRUPO: Readonly<Record<string, string>> = {
  'Buscar en el archivo': 'Buscar',
  'Reemplazar en el archivo': 'Buscar',
  'Ir a la línea…': 'Buscar',
  'Abrir configuración': 'Configuración',
};

/** Grupo de un comando: el texto antes de `:`, o el de `SIN_GRUPO`; `Otros` si no tiene. */
export function grupoDe(nombre: string): string {
  const dosPuntos = nombre.indexOf(':');
  return SIN_GRUPO[nombre] ?? (dosPuntos > 0 ? nombre.slice(0, dosPuntos) : 'Otros');
}

/** Nombre sin el grupo delante: `Ordenar líneas (A → Z)`. */
export function nombreCorto(nombre: string): string {
  const dosPuntos = nombre.indexOf(':');
  return dosPuntos > 0 && !(nombre in SIN_GRUPO) ? nombre.slice(dosPuntos + 1).trimStart() : nombre;
}

/** Posición del grupo de un comando; los desconocidos van al final, antes de Configuración. */
export function ordenDeGrupo(nombre: string): number {
  const grupo = grupoDe(nombre);
  if (grupo === 'Configuración') return ORDEN_GRUPOS.length + 1;
  const i = ORDEN_GRUPOS.indexOf(grupo);
  return i < 0 ? ORDEN_GRUPOS.length : i;
}

/**
 * Registro de comandos de la app. Cada módulo registra los suyos con
 * `registrar` y recibe la función para quitarlos. La paleta lista solo los
 * que aplican en ese momento.
 */
@Injectable({ providedIn: 'root' })
export class RegistroComandos {
  /** En el módulo todos los comandos registrados aplican: Core filtra los suyos. */
  private permitido(_id: string) {
    return true;
  }
  private readonly porId = signal<ReadonlyMap<string, Comando>>(new Map());

  /**
   * Todos los comandos registrados, aplique o no, agrupados en el orden de la
   * maqueta. Dentro de un grupo conservan el orden en que se registraron.
   */
  readonly todos = computed(() =>
    [...this.porId().values()]
      .filter((c) => this.permitido(c.id))
      .map((comando, i) => ({ comando, i, grupo: ordenDeGrupo(comando.nombre) }))
      .sort((a, b) => a.grupo - b.grupo || a.i - b.i)
      .map((x) => x.comando),
  );

  /** Los que aplican ahora. Se recalcula cuando cambian las señales de `cuando`. */
  readonly disponibles = computed(() => this.todos().filter((c) => c.cuando?.() ?? true));

  /** Un id repetido reemplaza al anterior. Devuelve la función para quitarlos. */
  registrar(comandos: readonly Comando[]): () => void {
    this.porId.update((actual) => {
      const nuevo = new Map(actual);
      for (const comando of comandos) nuevo.set(comando.id, comando);
      return nuevo;
    });
    return () =>
      this.porId.update((actual) => {
        const nuevo = new Map(actual);
        for (const comando of comandos)
          if (nuevo.get(comando.id) === comando) nuevo.delete(comando.id);
        return nuevo;
      });
  }

  /** Ejecuta un comando si existe y aplica. Devuelve si lo ejecutó. */
  ejecutar(id: string): boolean {
    const comando = this.porId().get(id);
    if (!this.permitido(id) || !comando || !(comando.cuando?.() ?? true)) return false;
    comando.ejecutar();
    return true;
  }
}
