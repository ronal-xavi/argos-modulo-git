import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  afterRenderEffect,
  computed,
  input,
  model,
  viewChild,
} from '@angular/core';
import { DialogoAjustable } from '../../../shared/ui/dialogo-ajustable/dialogo-ajustable';
import { Icono } from '../../../shared/ui/icono/icono';

/** Lo que dejaron los hooks de Git al hacer commit. */
export interface ResultadoHook {
  salida: string;
  /** Un hook rechazó el commit. */
  fallo: boolean;
  /** Un hook cambió archivos del árbol de trabajo. */
  modifico: boolean;
  /** Los hooks siguen corriendo: la salida llega en vivo. */
  enCurso?: boolean;
}

/** `corriendo`: el paso que pre-commit empezó y aún no tiene resultado. */
type EstadoPaso = 'ok' | 'bad' | 'omitido' | 'corriendo';

export interface LineaHook {
  texto: string;
  /** Los puntos de relleno y la nota, por ejemplo «......(no files to check)». */
  relleno: string;
  estado: EstadoPaso | null;
  /** La palabra final tal cual: Passed, Failed o Skipped. */
  marca: string;
}

/** Una línea de pre-commit: «check yaml.......(no files to check)Skipped». */
const PASO = /^(.*?)(\.{3,}.*?)?(Passed|Failed|Skipped)$/;
/** pre-commit escribe el nombre y los puntos al empezar cada paso, y el resultado al terminar. */
const EMPEZADO = /^(.*?)(\.{3,})$/;
const ESTADOS: Record<string, EstadoPaso> = { Passed: 'ok', Failed: 'bad', Skipped: 'omitido' };

/**
 * Separa la salida en líneas y reconoce el resultado de cada paso de
 * pre-commit. Con `enCurso`, la última línea sin resultado es el paso que corre.
 */
export function lineasHook(salida: string, enCurso = false): LineaHook[] {
  const texto = salida.replace(/\s+$/, '');
  if (!texto) return [];
  const lineas: LineaHook[] = texto.split(/\r?\n/).map((linea) => {
    const paso = PASO.exec(linea.trimEnd());
    return paso
      ? { texto: paso[1], relleno: paso[2] ?? '', estado: ESTADOS[paso[3]], marca: paso[3] }
      : { texto: linea, relleno: '', estado: null, marca: '' };
  });
  const ultima = lineas.at(-1);
  const empezado = enCurso && ultima && !ultima.estado ? EMPEZADO.exec(ultima.texto) : null;
  if (ultima && empezado) {
    Object.assign(ultima, { texto: empezado[1], relleno: empezado[2], estado: 'corriendo' });
  }
  return lineas;
}

/**
 * La salida de los hooks de un commit, en un diálogo que se mueve y se
 * agranda. Se abre con `abierto`; al cerrarse (botón, Esc) vuelve a `false`.
 */
@Component({
  selector: 'ar-salida-hook',
  imports: [Icono, DialogoAjustable],
  templateUrl: './salida-hook.html',
  styleUrls: ['../pull-requests/dialogo-repos.scss', './salida-hook.scss'],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SalidaHook {
  readonly resultado = input<ResultadoHook | null>(null);
  /** Nombre del repositorio, para la cabecera. */
  readonly repo = input('');
  readonly abierto = model(false);

  private readonly dialogo = viewChild.required<ElementRef<HTMLDialogElement>>('dialogo');
  private readonly salida = viewChild<ElementRef<HTMLElement>>('salida');
  /** Mientras se lee el final, cada línea nueva baja el scroll; si se sube a leer, no. */
  private pegado = true;

  protected readonly lineas = computed(() => {
    const r = this.resultado();
    return lineasHook(r?.salida ?? '', !!r?.enCurso);
  });
  /** «3 pasaron · 1 falló · 2 omitidos», solo si la salida es de pre-commit. */
  protected readonly resumen = computed(() => {
    const cuenta: Record<EstadoPaso, number> = { ok: 0, bad: 0, omitido: 0, corriendo: 0 };
    for (const linea of this.lineas())
      if (linea.estado && linea.estado !== 'corriendo') cuenta[linea.estado]++;
    const partes: { estado: EstadoPaso; texto: string }[] = [];
    if (cuenta.bad)
      partes.push({
        estado: 'bad',
        texto: `${cuenta.bad} ${cuenta.bad === 1 ? 'falló' : 'fallaron'}`,
      });
    if (cuenta.ok)
      partes.push({ estado: 'ok', texto: `${cuenta.ok} ${cuenta.ok === 1 ? 'pasó' : 'pasaron'}` });
    if (cuenta.omitido)
      partes.push({
        estado: 'omitido',
        texto: `${cuenta.omitido} ${cuenta.omitido === 1 ? 'omitido' : 'omitidos'}`,
      });
    return partes;
  });

  constructor() {
    afterRenderEffect(() => {
      const dialogo = this.dialogo().nativeElement;
      const mostrar = this.abierto() && !!this.resultado();
      if (mostrar && !dialogo.open) {
        dialogo.showModal();
        dialogo.querySelector<HTMLElement>('[data-foco]')?.focus();
      } else if (!mostrar && dialogo.open) {
        dialogo.close();
      }
    });
    afterRenderEffect(() => {
      this.lineas();
      const caja = this.salida()?.nativeElement;
      if (caja && this.pegado) caja.scrollTop = caja.scrollHeight;
    });
  }

  protected alDesplazar(caja: HTMLElement): void {
    this.pegado = caja.scrollTop + caja.clientHeight >= caja.scrollHeight - 24;
  }

  protected cerrar(): void {
    this.abierto.set(false);
    this.pegado = true;
  }
}
