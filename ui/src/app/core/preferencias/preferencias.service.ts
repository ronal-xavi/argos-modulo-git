import { DOCUMENT, Injectable, computed, effect, inject, signal } from '@angular/core';
import { IpcService } from '../ipc/ipc.service';

export type Tema = 'system' | 'light' | 'dark';
export type Acento = 'ambar' | 'azul' | 'verde' | 'violeta' | 'rosa' | 'ramal';
export type Densidad = 'comoda' | 'compacta';
export type FuenteEditor = 'jetbrains' | 'sistema';
export type ModoMarkdown = 'vista' | 'codigo' | 'dividido';
/** Bloques de código de Markdown: ventana oscura (por defecto) o con el color del tema. */
export type CodigoMarkdown = 'ventana' | 'tema';
export type AnchoMarkdown = 'lectura' | 'completo';
/** `''`: la cuenta todavía no tiene ambiente; se agrupa en «Cuentas». */
export type AmbienteAws = 'DESA' | 'QA' | '';

/** Un perfil de `~/.aws/config` que Logs usa, con el nombre y el ambiente que eligió la persona. */
export interface CuentaAwsConfigurada {
  perfil: string;
  nombre: string;
  ambiente: AmbienteAws;
}

/** Tope de cuentas de Logs: el valor guardado no puede pasar de 4096 bytes. */
export const MAXIMO_CUENTAS_LOGS = 20;
export const LARGO_NOMBRE_CUENTA = 40;

export interface Preferencias {
  tema: Tema;
  acento: Acento;
  densidad: Densidad;
  /** Zoom de toda la interfaz (1 es el 100 %), de `PASOS_ZOOM_INTERFAZ`. */
  zoom: number;
  verOcultos: boolean;
  fuenteEditor: FuenteEditor;
  /** En píxeles, de 11 a 16. */
  tamanoEditor: number;
  ajusteLinea: boolean;
  numerosLinea: boolean;
  lineaActual: boolean;
  sangria: 2 | 4;
  formatearJsonAlGuardar: boolean;
  modoMarkdown: ModoMarkdown;
  mdCodigo: CodigoMarkdown;
  mdNumeros: boolean;
  mdAncho: AnchoMarkdown;
  /** Tamaño del texto de la vista de Markdown, en px. */
  mdTamano: number;
  confirmarEliminar: boolean;
  /** Herramienta que abre Utilidades la primera vez; `''` es su inicio. */
  utilidadInicial: string;
  /** Cuentas de AWS de Logs; `null` mientras no se configuren en Configuración > Logs. */
  cuentasLogs: readonly CuentaAwsConfigurada[] | null;
  /** Perfil con el que abre Logs; `''` es la última cuenta usada. */
  cuentaInicialLogs: string;
}

/** Colores de acento: [claro, oscuro]. Iguales a la identidad visual. */
export const ACENTOS: Record<Acento, { nombre: string; claro: string; oscuro: string }> = {
  ambar: { nombre: 'Ámbar', claro: '#c76a12', oscuro: '#f0a04b' },
  azul: { nombre: 'Azul', claro: '#2f6db3', oscuro: '#6ea8ec' },
  verde: { nombre: 'Verde', claro: '#2f7d4f', oscuro: '#5fbf86' },
  violeta: { nombre: 'Violeta', claro: '#6a4fb3', oscuro: '#a993f0' },
  rosa: { nombre: 'Rosa', claro: '#b8326b', oscuro: '#ef7aa8' },
  ramal: { nombre: 'Ramal', claro: '#168a6b', oscuro: '#65d9b4' },
};

/** Pasos de ⌘+ y ⌘−: de 80 % a 150 %. Más zoom deja a Argos sin espacio (ver «Diseño de un módulo»). */
export const PASOS_ZOOM_INTERFAZ = [0.8, 0.9, 1, 1.1, 1.2, 1.3, 1.4, 1.5] as const;
export const TAMANO_EDITOR_MIN = 11;
export const TAMANO_EDITOR_MAX = 16;
export const TAMANO_MD_MIN = 12;
export const TAMANO_MD_MAX = 18;

export const PREFERENCIAS_POR_DEFECTO: Readonly<Preferencias> = {
  tema: 'system',
  acento: 'ambar',
  densidad: 'comoda',
  zoom: 1,
  verOcultos: false,
  fuenteEditor: 'jetbrains',
  tamanoEditor: 12.5,
  ajusteLinea: false,
  numerosLinea: true,
  lineaActual: true,
  sangria: 2,
  formatearJsonAlGuardar: false,
  modoMarkdown: 'dividido',
  mdCodigo: 'ventana',
  mdNumeros: true,
  mdAncho: 'lectura',
  mdTamano: 14.5,
  confirmarEliminar: true,
  utilidadInicial: '',
  cuentasLogs: null,
  cuentaInicialLogs: '',
};

const en =
  <T>(...valores: readonly T[]) =>
  (v: unknown): v is T =>
    valores.includes(v as T);
const booleano = (v: unknown): v is boolean => typeof v === 'boolean';
/** Nombres de perfil de AWS CLI: letras, números y `_ . @ + -`. */
const PERFIL_AWS = /^[\w.@+-]{1,64}$/;
const perfilAws = (v: unknown): v is string => typeof v === 'string' && PERFIL_AWS.test(v);
const cuentaAws = (v: unknown): v is CuentaAwsConfigurada => {
  if (!v || typeof v !== 'object') return false;
  const c = v as Record<string, unknown>;
  return (
    perfilAws(c['perfil']) &&
    typeof c['nombre'] === 'string' &&
    c['nombre'].length <= LARGO_NOMBRE_CUENTA &&
    (c['ambiente'] === 'DESA' || c['ambiente'] === 'QA' || c['ambiente'] === '')
  );
};

/** Acepta solo valores del tipo y rango esperados; lo demás se descarta. */
const VALIDADORES: { [K in keyof Preferencias]: (v: unknown) => v is Preferencias[K] } = {
  tema: en<Tema>('system', 'light', 'dark'),
  acento: en<Acento>('ambar', 'azul', 'verde', 'violeta', 'rosa', 'ramal'),
  densidad: en<Densidad>('comoda', 'compacta'),
  zoom: (v): v is number => PASOS_ZOOM_INTERFAZ.some((paso) => paso === v),
  verOcultos: booleano,
  fuenteEditor: en<FuenteEditor>('jetbrains', 'sistema'),
  tamanoEditor: (v): v is number =>
    typeof v === 'number' && v >= TAMANO_EDITOR_MIN && v <= TAMANO_EDITOR_MAX,
  ajusteLinea: booleano,
  numerosLinea: booleano,
  lineaActual: booleano,
  sangria: en<2 | 4>(2, 4),
  formatearJsonAlGuardar: booleano,
  modoMarkdown: en<ModoMarkdown>('vista', 'codigo', 'dividido'),
  mdCodigo: en<CodigoMarkdown>('ventana', 'tema'),
  mdNumeros: booleano,
  mdAncho: en<AnchoMarkdown>('lectura', 'completo'),
  mdTamano: (v): v is number => typeof v === 'number' && v >= TAMANO_MD_MIN && v <= TAMANO_MD_MAX,
  confirmarEliminar: booleano,
  utilidadInicial: (v): v is string => typeof v === 'string' && /^[a-z0-9-]{0,40}$/.test(v),
  cuentasLogs: (v): v is readonly CuentaAwsConfigurada[] | null =>
    v === null || (Array.isArray(v) && v.length <= MAXIMO_CUENTAS_LOGS && v.every(cuentaAws)),
  cuentaInicialLogs: (v): v is string => v === '' || perfilAws(v),
};

const CLAVES = Object.keys(VALIDADORES) as (keyof Preferencias)[];

/** Clave del navegador donde vivían las preferencias antes de SQLite. */
const CLAVE_LOCAL = 'argos.preferencias';
/** Se guarda al terminar de migrar `localStorage`, para no repetirlo. */
const CLAVE_MIGRADO = 'migradoDeLocalStorage';

const FUENTE_SISTEMA = "ui-monospace, 'SF Mono', Menlo, monospace";

/** Deja solo las claves conocidas con valores válidos. */
function limpiar(crudo: unknown): Partial<Preferencias> {
  const limpio: Record<string, unknown> = {};
  if (crudo && typeof crudo === 'object') {
    for (const clave of CLAVES) {
      const valor = (crudo as Record<string, unknown>)[clave];
      if (VALIDADORES[clave](valor)) limpio[clave] = valor;
    }
  }
  return limpio as Partial<Preferencias>;
}

function leerLocal(): Partial<Preferencias> | null {
  try {
    const texto = localStorage.getItem(CLAVE_LOCAL);
    return texto ? limpiar(JSON.parse(texto)) : null;
  } catch {
    return null;
  }
}

/**
 * Preferencias de la interfaz. Dentro de Tauri viven en SQLite (comandos
 * `preferencias_*`); en el navegador, que solo sirve para desarrollar, se
 * quedan en `localStorage`. Si hay valores viejos en `localStorage`, se pasan
 * a SQLite una sola vez.
 */
@Injectable({ providedIn: 'root' })
export class PreferenciasService {
  private readonly doc = inject(DOCUMENT);
  private readonly ipc = inject(IpcService);
  private readonly oscuroDelSistema = this.doc.defaultView?.matchMedia?.(
    '(prefers-color-scheme: dark)',
  );
  private readonly sistemaOscuro = signal(this.oscuroDelSistema?.matches ?? false);

  private readonly _valores = signal<Preferencias>({
    ...PREFERENCIAS_POR_DEFECTO,
    ...(this.ipc.disponible ? null : leerLocal()),
  });
  readonly valores = this._valores.asReadonly();
  /** Si se ve el tema oscuro, elegido o porque el sistema lo usa. */
  readonly oscuro = computed(() => {
    const { tema } = this._valores();
    return tema === 'dark' || (tema === 'system' && this.sistemaOscuro());
  });

  /** Claves que la persona cambió mientras se leía la base. */
  private readonly tocadas = new Set<keyof Preferencias>();

  private carga: Promise<void> | null = null;

  constructor() {
    this.oscuroDelSistema?.addEventListener?.('change', (e) => this.sistemaOscuro.set(e.matches));
    // Core aplica el tema y las variables en <html>; el módulo solo lee. Cuando Core las
    // vuelve a aplicar, cambió alguna preferencia: se releen de la base.
    let espera: ReturnType<typeof setTimeout> | undefined;
    new MutationObserver(() => {
      clearTimeout(espera);
      espera = setTimeout(() => void this.recargar(), 150);
    }).observe(this.doc.documentElement, { attributes: true });
  }

  /** Vuelve a leer las preferencias que guardó Core. */
  recargar(): Promise<void> {
    if (!this.ipc.disponible) return Promise.resolve();
    this.tocadas.clear();
    this.carga = this.cargar();
    return this.carga;
  }

  /**
   * Lee las preferencias guardadas en SQLite y migra las de `localStorage`.
   * Se llama una vez al arrancar la ventana; llamarlo de nuevo devuelve la
   * misma promesa. Hasta entonces los cambios no se guardan en Rust.
   */
  iniciar(): Promise<void> {
    this.carga ??= this.ipc.disponible ? this.cargar() : Promise.resolve();
    return this.carga;
  }

  cambiar<K extends keyof Preferencias>(clave: K, valor: Preferencias[K]): void {
    this.tocadas.add(clave);
    this._valores.update((p) => ({ ...p, [clave]: valor }));
    if (!this.ipc.disponible) {
      this.guardarLocal();
      return;
    }
    if (!this.carga) return;
    this.enviar('preferencias_guardar', { clave, valor: JSON.stringify(valor) });
  }

  /** Vuelve solo esas preferencias a su valor inicial (el «Restablecer» de cada sección). */
  restablecerClaves(claves: readonly (keyof Preferencias)[]): void {
    for (const clave of claves) this.cambiar(clave, PREFERENCIAS_POR_DEFECTO[clave]);
  }

  /** Vuelve todo a los valores iniciales y borra lo guardado. */
  restablecer(): void {
    this._valores.set({ ...PREFERENCIAS_POR_DEFECTO });
    for (const clave of CLAVES) this.tocadas.add(clave);
    if (!this.ipc.disponible) {
      try {
        localStorage.removeItem(CLAVE_LOCAL);
      } catch {
        // Sin almacenamiento: nada que borrar.
      }
      return;
    }
    if (this.carga) this.enviar('preferencias_restablecer');
  }

  /**
   * Estado de la app que no es una preferencia de Configuración: pestañas de
   * cada workspace, opciones de la comparación... Se guarda en la misma base
   * con la clave `estado.<clave>` (letras, números, `.`, `_` o `-`; hasta 64
   * caracteres en total) y un valor de hasta 4096 bytes en JSON. «Restablecer
   * preferencias» también lo borra. Sin Rust, dura la sesión del navegador.
   */
  async leerEstado<T>(clave: string): Promise<T | null> {
    const completa = `estado.${clave}`;
    try {
      if (!this.ipc.disponible) {
        const texto = sessionStorage.getItem(`argos.${completa}`);
        return texto === null ? null : (JSON.parse(texto) as T);
      }
      const guardado = await this.ipc.call<Record<string, string>>('preferencias_leer');
      const texto = guardado[completa];
      return texto === undefined ? null : (JSON.parse(texto) as T);
    } catch {
      return null;
    }
  }

  guardarEstado(clave: string, valor: unknown): void {
    const completa = `estado.${clave}`;
    const texto = JSON.stringify(valor);
    if (!this.ipc.disponible) {
      try {
        sessionStorage.setItem(`argos.${completa}`, texto);
      } catch {
        // Sin almacenamiento: dura solo esta vista.
      }
      return;
    }
    this.enviar('preferencias_guardar', { clave: completa, valor: texto });
  }

  /** Sin base, las preferencias duran la sesión: el error no se propaga. */
  private enviar(comando: string, args: Record<string, unknown> = {}): void {
    Promise.resolve()
      .then(() => this.ipc.call(comando, args))
      .catch(() => undefined);
  }

  private async cargar(): Promise<void> {
    try {
      const guardado = await this.ipc.call<Record<string, string>>('preferencias_leer');
      const base: Record<string, unknown> = {};
      for (const [clave, texto] of Object.entries(guardado)) {
        try {
          base[clave] = JSON.parse(texto);
        } catch {
          // Valor ilegible: se ignora y queda el inicial.
        }
      }
      const viejos = base[CLAVE_MIGRADO] === true ? null : leerLocal();
      const combinado = { ...viejos, ...limpiar(base) };
      this._valores.update((actual) => {
        const siguiente: Preferencias = { ...actual };
        for (const clave of CLAVES) {
          const valor = combinado[clave];
          if (valor !== undefined && !this.tocadas.has(clave))
            Object.assign(siguiente, { [clave]: valor });
        }
        return siguiente;
      });
      if (viejos) await this.migrar(viejos, base);
    } catch {
      // Sin Rust o sin base: se usan los valores iniciales y la sesión sigue.
    }
  }

  private async migrar(viejos: Partial<Preferencias>, existentes: Record<string, unknown>) {
    for (const clave of CLAVES) {
      const valor = viejos[clave];
      if (valor !== undefined && existentes[clave] === undefined)
        await this.ipc.call('preferencias_guardar', { clave, valor: JSON.stringify(valor) });
    }
    await this.ipc.call('preferencias_guardar', { clave: CLAVE_MIGRADO, valor: 'true' });
    try {
      localStorage.removeItem(CLAVE_LOCAL);
    } catch {
      // Sin almacenamiento: nada que borrar.
    }
  }

  private guardarLocal(): void {
    try {
      localStorage.setItem(CLAVE_LOCAL, JSON.stringify(this._valores()));
    } catch {
      // Sin almacenamiento (ventana privada): las preferencias duran la sesión.
    }
  }

  private aplicar(p: Preferencias, sistemaOscuro: boolean): void {
    const raiz = this.doc.documentElement;
    if (p.tema === 'system') raiz.dataset['theme'] = sistemaOscuro ? 'dark' : 'light';
    else raiz.dataset['theme'] = p.tema;
    raiz.dataset['density'] = p.densidad;

    if (p.fuenteEditor === 'sistema') raiz.style.setProperty('--code-font', FUENTE_SISTEMA);
    else raiz.style.removeProperty('--code-font');
    if (p.tamanoEditor === PREFERENCIAS_POR_DEFECTO.tamanoEditor)
      raiz.style.removeProperty('--code-fs');
    else raiz.style.setProperty('--code-fs', `${p.tamanoEditor}px`);

    // Markdown: `_markdown.scss` lee los atributos; el texto, las variables.
    raiz.dataset['mdCodigo'] = p.mdCodigo;
    raiz.dataset['mdNumeros'] = p.mdNumeros ? 'si' : 'no';
    if (p.mdAncho === 'completo') raiz.style.setProperty('--md-ancho', 'none');
    else raiz.style.removeProperty('--md-ancho');
    if (p.mdTamano === PREFERENCIAS_POR_DEFECTO.mdTamano) raiz.style.removeProperty('--md-fs');
    else raiz.style.setProperty('--md-fs', `${p.mdTamano}px`);

    if (p.acento === 'ambar') {
      for (const v of ['--accent', '--accent-soft', '--accent-strong'])
        raiz.style.removeProperty(v);
      raiz.style.removeProperty('--accent-fg');
      raiz.style.removeProperty('--sel');
      raiz.style.removeProperty('--sel-line');
      return;
    }
    const oscuro = p.tema === 'dark' || (p.tema === 'system' && sistemaOscuro);
    const color = oscuro ? ACENTOS[p.acento].oscuro : ACENTOS[p.acento].claro;
    raiz.style.setProperty('--accent', color);
    raiz.style.setProperty('--accent-fg', oscuro ? '#10221d' : '#ffffff');
    // Los demás acentos ya tienen contraste suficiente: el fuerte es el mismo color.
    raiz.style.setProperty('--accent-strong', color);
    raiz.style.setProperty(
      '--accent-soft',
      `color-mix(in srgb, ${color} ${oscuro ? 18 : 13}%, var(--win))`,
    );
    if (p.acento === 'ramal') {
      raiz.style.setProperty(
        '--sel',
        `color-mix(in srgb, ${color} ${oscuro ? 16 : 11}%, var(--win))`,
      );
      raiz.style.setProperty('--sel-line', `color-mix(in srgb, ${color} 55%, var(--line))`);
    } else {
      raiz.style.removeProperty('--sel');
      raiz.style.removeProperty('--sel-line');
    }
  }
}
