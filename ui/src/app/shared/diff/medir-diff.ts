/**
 * Medición del camino «clic en un archivo → diff pintado y coloreado» con
 * `performance.mark/measure`. Solo mide con la bandera `argos.medirDiff = '1'`
 * en `localStorage` (se activa a mano en las herramientas de desarrollo); sin
 * ella, cada llamada es un `return`.
 *
 * Etapas (`performance.getEntriesByName('diff:<etapa>')`):
 * - `ipc`: pedido de `git_diff` hasta la respuesta (Git en Rust incluido).
 * - `resaltado`: colores de sintaxis del diff.
 * - `pintado`: del diff listo hasta que Angular termina de pintarlo.
 * - `cuadro`: de ahí hasta el siguiente cuadro del navegador (estilo y layout).
 * - `total`: del clic al cuadro con el diff coloreado.
 * - `completo`: del clic al cuadro con la última línea de un diff pintado por partes.
 */
const BANDERA = 'argos.medirDiff';

function leerBandera(): boolean {
  try {
    return globalThis.localStorage?.getItem(BANDERA) === '1';
  } catch {
    return false;
  }
}

const activa = leerBandera();

export const medirDiff = {
  activa,

  /** Marca un momento (`diff:clic`, `diff:datos`...). Un clic empieza de cero. */
  marcar(nombre: string): void {
    if (!activa) return;
    if (nombre === 'clic') {
      for (const marca of ['clic', 'datos', 'render', 'cuadro']) {
        performance.clearMarks(`diff:${marca}`);
      }
    }
    performance.mark(`diff:${nombre}`);
  },

  /** Guarda la duración de una etapa desde `inicio` (`performance.now()`) hasta ahora. */
  etapa(nombre: string, inicio: number): void {
    if (activa) performance.measure(`diff:${nombre}`, { start: inicio, end: performance.now() });
  },

  /**
   * Cierra la medición después de que Angular pintó el diff: `pintado` desde
   * `diff:datos`, y en el siguiente cuadro `cuadro` y `total` desde `diff:clic`.
   */
  pintado(): void {
    if (!activa || !performance.getEntriesByName('diff:datos').length) return;
    performance.mark('diff:render');
    performance.measure('diff:pintado', 'diff:datos', 'diff:render');
    requestAnimationFrame(() =>
      setTimeout(() => {
        performance.mark('diff:cuadro');
        performance.measure('diff:cuadro', 'diff:render', 'diff:cuadro');
        if (performance.getEntriesByName('diff:clic').length) {
          performance.measure('diff:total', 'diff:clic', 'diff:cuadro');
        }
        performance.clearMarks('diff:datos');
      }),
    );
  },

  /** Después de pintar la última parte de un diff grande: `completo` desde el clic. */
  completo(): void {
    if (!activa) return;
    requestAnimationFrame(() =>
      setTimeout(() => {
        if (performance.getEntriesByName('diff:clic').length) {
          performance.measure('diff:completo', { start: 'diff:clic', end: performance.now() });
        }
      }),
    );
  },
};
