import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  DOCUMENT,
  Injector,
  afterNextRender,
  computed,
  effect,
  inject,
  linkedSignal,
  signal,
  untracked,
} from '@angular/core';
import { RegistroComandos } from '../../../core/comandos/registro-comandos';
import { cargarResaltado, resaltadoListo } from '../../archivos/editor/cargar-editor';
import { IpcService } from '../../../core/ipc/ipc.service';
import { ErrorArgos } from '../../../core/ipc/tipos';
import { copiarTexto } from '../../../shared/portapapeles';
import { AvisosService } from '../../../shell/avisos.service';
import { Icono } from '../../../shared/ui/icono/icono';
import { ItemMenu, MenuContextual } from '../../../shared/ui/menu-contextual/menu-contextual';
import { Redimensionar } from '../../../shared/ui/redimensionar/redimensionar';
import { Resaltador, TokenLinea, plano } from '../../../shared/diff/resaltar-diff';
import { medirDiff } from '../../../shared/diff/medir-diff';
import { ANCHO_REPOS, AnchoRepos } from '../ancho-repos';
import { ReposEventos } from '../repos-eventos';
import { ReposStore } from '../repos.store';
import { SincronizarService } from '../sincronizar/sincronizar.service';
import { StashService } from '../stash/stash.service';
import { registrarComandosCambios } from './comandos-g';
import { ResultadoHook, SalidaHook } from './salida-hook';
import {
  Colores,
  DiffsEnMemoria,
  MAX_LINEAS_PRECARGA,
  MAX_PRECARGA,
  colorear,
  firmaArchivo,
  gruposParaColorear,
} from './diffs';
import {
  ArchivoGit,
  BloqueDiff,
  Cifras,
  DiffGit,
  LineaDiff,
  EstadoGit,
  MarcaGit,
  SalidaCommit,
  ValidacionCommit,
  inicial,
  sumarCifras,
} from './tipos';
import {
  NADA,
  SeleccionArchivo,
  TODO,
  alternarLineas,
  firmaIndice,
  inicialDesdeIndice,
  lineasElegidas,
  nivel,
  paraCommit,
} from './seleccion';

interface Fila {
  ruta: string;
  nombre: string;
  carpeta: string;
  pendiente?: ArchivoGit;
  incluido?: ArchivoGit;
  protegido: boolean;
  /** `+a −d` de la parte pendiente más la incluida. */
  cifras?: Cifras | null;
}

const MARCAS = {
  M: { nombre: 'Modificado', icono: 'stM' },
  A: { nombre: 'Nuevo', icono: 'stA' },
  D: { nombre: 'Eliminado', icono: 'stD' },
  R: { nombre: 'Renombrado', icono: 'stM' },
  '?': { nombre: 'Nuevo', icono: 'stA' },
  U: { nombre: 'En conflicto', icono: 'stM' },
} as const satisfies Record<MarcaGit, { nombre: string; icono: string }>;

function marcaVisible(fila: Fila): MarcaGit {
  const pendiente = fila.pendiente?.estado;
  const incluido = fila.incluido?.estado;
  if (pendiente === 'M' && (incluido === 'A' || incluido === 'R')) return incluido;
  return pendiente ?? incluido ?? 'M';
}

function agrupar(archivos: ArchivoGit[]): Fila[] {
  const filas = new Map<string, Fila>();
  for (const archivo of archivos) {
    const { ruta } = archivo;
    const separador = ruta.lastIndexOf('/') + 1;
    const fila: Fila = filas.get(ruta) ?? {
      ruta,
      nombre: ruta.slice(separador),
      carpeta: ruta.slice(0, separador),
      protegido: false,
    };
    fila.protegido ||= archivo.protegido;
    if (archivo.staged) fila.incluido = archivo;
    else fila.pendiente = archivo;
    filas.set(ruta, fila);
  }
  for (const fila of filas.values()) fila.cifras = sumarCifras([fila.pendiente, fila.incluido]);
  return [...filas.values()];
}

/** Sin respuesta en este tiempo, el diff anterior deja paso a «Cargando diff…». */
export const ESPERA_CARGANDO = 150;
/** Líneas del diff que se pintan de entrada; el resto llega por lotes (RP-05). */
export const PRIMERAS_LINEAS = 300;
export const LOTE_LINEAS = 300;

/** Un bloque del diff con las líneas que ya se pintan. */
interface ParteDiff {
  bloque: BloqueDiff;
  lineas: LineaDiff[];
}

/** Cuando el navegador está libre (WebKit no tiene `requestIdleCallback`). */
function enReposo(): Promise<void> {
  return new Promise((listo) => {
    if (typeof requestIdleCallback === 'function')
      requestIdleCallback(() => listo(), { timeout: 300 });
    else setTimeout(listo, 16);
  });
}

/** Menú abierto: el de «⋯» (sin fila) o el de un archivo. */
interface MenuAbierto {
  x: number;
  y: number;
  fila: Fila | null;
}

@Component({
  selector: 'ar-cambios',
  imports: [Icono, MenuContextual, Redimensionar, AnchoRepos, SalidaHook],
  templateUrl: './cambios.html',
  styleUrl: './cambios.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Cambios {
  private readonly doc = inject(DOCUMENT);
  private readonly avisos = inject(AvisosService);
  private readonly ipc = inject(IpcService);
  private readonly eventos = inject(ReposEventos);
  private readonly destruccion = inject(DestroyRef);
  private readonly registro = inject(RegistroComandos);
  private readonly store = inject(ReposStore);
  private readonly stash = inject(StashService);
  private readonly sincronizar = inject(SincronizarService);
  private readonly injector = inject(Injector);
  protected readonly ancho = ANCHO_REPOS;
  protected readonly repo = computed(() => this.store.actual()?.id);
  protected readonly menu = signal<MenuAbierto | null>(null);
  protected readonly porSubir = computed(() => this.estado()?.ahead ?? 0);

  protected readonly marcas = MARCAS;
  private readonly estado = linkedSignal<string | undefined, EstadoGit | null>({
    source: this.repo,
    computation: () => null,
  });
  protected readonly errorEstado = linkedSignal<string | undefined, string>({
    source: this.repo,
    computation: () => '',
  });
  /** Carga visible: la inicial o al cambiar de repo. */
  protected readonly cargando = signal(false);
  /** Recarga silenciosa tras un aviso: la lista y el diff se quedan mientras tanto. */
  private readonly refrescando = signal(false);
  /** Repo y archivo del diff que se pide; al cambiar de repo se vacía el diff. */
  private claveDiff: string | null = null;
  /** Último pedido de diff (archivo, su estado y avisos): no se repite si no cambió. */
  private ultimoDiff: string | null = null;
  /** El diff frente a `HEAD` solo cambia con el disco o con un commit. */
  private readonly avisosDiff = this.eventos.de('arbol', 'commits');
  private ultimoAviso = this.avisosDiff().version;
  /** Firma de lo preparado de cada archivo (`repo\0ruta`) en el último estado. */
  private firmas = new Map<string, string>();
  /** Diffs y colores por archivo (RP-03): elegir uno guardado no llama a Rust. */
  private readonly diffs = new DiffsEnMemoria();
  /** Pedidos de `git_diff` en camino, para no repetirlos entre la precarga y el clic. */
  private readonly enCurso = new Map<string, Promise<DiffGit>>();
  protected readonly ocupado = signal(false);
  protected readonly filtro = linkedSignal(() => {
    this.repo();
    return '';
  });
  protected readonly mensaje = linkedSignal(() => {
    this.repo();
    return '';
  });
  protected readonly descripcion = linkedSignal(() => {
    this.repo();
    return '';
  });
  protected readonly errorOperacion = linkedSignal(() => {
    this.repo();
    return '';
  });
  protected readonly hook = linkedSignal<string | undefined, ResultadoHook | null>({
    source: this.repo,
    computation: () => null,
  });
  /** La salida de los hooks se ve en un diálogo; se abre sola tras el commit. */
  protected readonly verHook = linkedSignal({ source: this.repo, computation: () => false });
  protected readonly nombreRepo = computed(() => this.store.actual()?.nombre ?? '');

  protected readonly filas = computed(() => agrupar(this.estado()?.archivos ?? []));
  protected readonly marcaVisible = marcaVisible;
  protected readonly filtradas = computed(() => {
    const texto = this.filtro().trim().toLowerCase();
    return this.filas().filter((fila) => fila.ruta.toLowerCase().includes(texto));
  });
  /** Archivo elegido en la lista. */
  private readonly elegida = linkedSignal<string | undefined, string | null>({
    source: this.repo,
    computation: () => null,
  });
  protected readonly filaActiva = computed(() => {
    const filtradas = this.filtradas();
    return filtradas.find((fila) => fila.ruta === this.elegida()) ?? filtradas[0];
  });
  /**
   * Lo que entra en el commit, en memoria y por ruta, como GitHub Desktop:
   * marcar no llama a Rust. Empieza con lo que ya está en el índice y se arma
   * en Git solo al hacer commit (`git_commit` con la selección).
   */
  private readonly seleccion = linkedSignal<
    string | undefined,
    ReadonlyMap<string, SeleccionArchivo>
  >({ source: this.repo, computation: () => new Map() });
  /** Archivos cuya selección de líneas se reinició porque cambiaron en el disco. */
  protected readonly reiniciadas = linkedSignal<string | undefined, ReadonlySet<string>>({
    source: this.repo,
    computation: () => new Set(),
  });
  /** Líneas elegidas del diff que se muestra (del archivo de ese diff). */
  protected readonly elegidas = computed<ReadonlySet<number>>(() => {
    const ruta = this.rutaDiff();
    const fila = this.filas().find((f) => f.ruta === ruta);
    const diff = this.diff();
    return fila && diff && !diff.aviso ? lineasElegidas(this.seleccionDe(fila), diff) : new Set();
  });

  protected readonly diff = signal<DiffGit | null>(null);
  /** Archivo del diff que se muestra. */
  private readonly rutaDiff = signal<string | null>(null);
  /**
   * El diff a la vista es del archivo anterior: el del elegido aún no llega
   * (RP-04). Se ve atenuado y sin casillas activas.
   */
  protected readonly diffViejo = computed(
    () => !!this.diff() && this.rutaDiff() !== this.filaActiva()?.ruta,
  );
  /** El diff tarda más de `ESPERA_CARGANDO`: se muestra «Cargando diff…». */
  protected readonly cargandoDiff = signal(false);
  protected readonly errorDiff = signal('');
  /** Líneas que ya se pintan; un diff grande llega por lotes (RP-05). */
  private readonly limite = linkedSignal<DiffGit | null, number>({
    source: this.diff,
    computation: () => PRIMERAS_LINEAS,
  });
  protected readonly partes = computed<ParteDiff[]>(() => {
    const diff = this.diff();
    if (!diff || diff.aviso) return [];
    let resto = this.limite();
    const partes: ParteDiff[] = [];
    for (const bloque of diff.bloques) {
      if (resto <= 0) break;
      partes.push({
        bloque,
        lineas: bloque.lineas.length <= resto ? bloque.lineas : bloque.lineas.slice(0, resto),
      });
      resto -= bloque.lineas.length;
    }
    return partes;
  });
  /** Colores de sintaxis por id de línea; llegan después del diff plano. */
  private readonly colores = signal<ReadonlyMap<number, TokenLinea[]> | null>(null);
  /** Trozos de cada línea del diff: planos hasta que llega el resaltado. */
  protected readonly trozos = computed(() => {
    const colores = this.colores();
    const mapa = new Map<number, TokenLinea[]>();
    for (const bloque of this.diff()?.bloques ?? []) {
      for (const linea of bloque.lineas) {
        mapa.set(linea.id, colores?.get(linea.id) ?? plano(linea.texto));
      }
    }
    return mapa;
  });
  private readonly resultadoValidacion = signal<{
    repo: string;
    version: number;
    reglas: ValidacionCommit;
  } | null>(null);
  /**
   * Las reglas de la rama (si está protegida). No dependen del mensaje: se piden
   * al cambiar de repo o de rama, no en cada tecla, así escribir no apaga el botón.
   */
  protected readonly validacion = computed(() => {
    const resultado = this.resultadoValidacion();
    return resultado && resultado.repo === this.repo() && resultado.version === this.versionReglas()
      ? resultado.reglas
      : null;
  });
  /**
   * El mensaje es libre (decisión del usuario del 2026-11-23): una línea que no
   * esté vacía, la misma regla que aplica Rust al hacer el commit.
   */
  protected readonly mensajeValido = computed(() => {
    const mensaje = this.mensaje();
    return mensaje.trim() !== '' && !/[\r\n\0]/.test(mensaje);
  });
  /**
   * Las últimas reglas del repo, aunque sean de la rama anterior: mientras llegan
   * las nuevas, los avisos del formulario no desaparecen (la caja no salta). El
   * botón usa `validacion`.
   */
  protected readonly reglasVisibles = computed(() => {
    const resultado = this.resultadoValidacion();
    return resultado && resultado.repo === this.repo() ? resultado.reglas : null;
  });
  protected readonly errorValidacion = signal('');
  private readonly versionRepo = computed(() => {
    const cambio = this.eventos.cambio();
    return cambio.repo === this.repo() ? cambio.version : 0;
  });
  /** Las reglas del commit dependen de la rama, no del índice: marcar no las vuelve a pedir. */
  private readonly avisosReglas = this.eventos.de('ramas', 'arbol', 'commits');
  private readonly versionReglas = computed(() => {
    const cambio = this.avisosReglas();
    return cambio.repo === this.repo() ? cambio.version : 0;
  });
  protected readonly rama = computed(() => this.estado()?.rama);
  /** Inicial del usuario de Git junto al mensaje (`ghav` de la maqueta). */
  protected readonly avatar = computed(() => inicial(this.estado()?.usuario));
  protected readonly usuario = computed(() => this.estado()?.usuario ?? '');
  protected readonly totalMarcados = computed(
    () => this.filas().filter((fila) => this.nivelDe(fila) > 0).length,
  );
  protected readonly conflicto = computed(() =>
    this.filas().some((fila) => fila.pendiente?.estado === 'U'),
  );
  protected readonly tieneProtegidosMarcados = computed(() =>
    this.filas().some((fila) => fila.protegido && this.nivelDe(fila) > 0),
  );
  protected readonly todosMarcados = computed(() => {
    const filas = this.filas().filter((fila) => !fila.protegido && fila.pendiente?.estado !== 'U');
    return filas.length > 0 && filas.every((fila) => this.nivelDe(fila) === 1);
  });
  protected readonly puedeMarcarTodos = computed(() =>
    this.filas().some((fila) => !fila.protegido && fila.pendiente?.estado !== 'U'),
  );
  protected readonly puedeCommit = computed(() =>
    Boolean(
      this.repo() &&
      !this.ocupado() &&
      !this.cargando() &&
      !this.errorEstado() &&
      this.totalMarcados() &&
      !this.conflicto() &&
      !this.tieneProtegidosMarcados() &&
      this.mensajeValido() &&
      this.validacion() &&
      !this.validacion()?.rama_protegida,
    ),
  );

  /** Elementos del menú abierto, como en `changesMenu` y `fileMenu` de la maqueta. */
  protected readonly itemsMenu = computed<ItemMenu[]>(() => {
    const abierto = this.menu();
    if (!abierto) return [];
    const sinCambios = this.filas().length === 0;
    const stash: ItemMenu = { id: 'stash', etiqueta: 'Stash', icono: 'stash' };
    const descartar: ItemMenu = {
      id: 'descartar',
      etiqueta: 'Descartar',
      icono: 'trash',
      deshabilitado: sinCambios,
      motivo: sinCambios ? 'No hay cambios para descartar' : undefined,
    };
    const fila = abierto.fila;
    if (!fila) return [stash, descartar];
    const marcado = this.nivelDe(fila) === 1;
    const bloqueado =
      fila.pendiente?.estado === 'U' || (fila.protegido && this.nivelDe(fila) === 0);
    return [
      {
        id: 'marcar',
        etiqueta: marcado ? 'Quitar del commit' : 'Incluir en el commit',
        icono: 'pick',
        deshabilitado: bloqueado || this.ocupado(),
        motivo: fila.protegido ? 'Los archivos protegidos no entran en un commit' : undefined,
      },
      { ...stash, separador: true },
      descartar,
      { id: 'nombre', etiqueta: 'Copiar nombre del archivo', icono: 'copy', separador: true },
      { id: 'copiar', etiqueta: 'Copiar ruta', icono: 'copy' },
    ];
  });

  constructor() {
    // La cabecera muestra el contador de la pestaña y el aviso de rama protegida.
    effect(() => {
      const repo = this.repo();
      const estado = this.estado();
      const reglas = this.validacion();
      const archivos = this.filas().length;
      if (!repo || !estado) return;
      untracked(() => {
        const previo = this.store.resumen();
        const protegida = reglas
          ? reglas.rama_protegida
          : previo?.repo === repo && previo.rama === estado.rama && previo.protegida;
        this.store.resumen.set({
          repo,
          archivos,
          rama: estado.rama,
          protegida,
          porSubir: estado.ahead,
        });
      });
    });

    this.destruccion.onDestroy(
      registrarComandosCambios(this.registro, {
        actualizar: () => this.eventos.avisar(this.repo() ?? ''),
        hayRepo: () => this.store.vista() === 'cambios' && !!this.repo() && !this.ocupado(),
        commit: () => void this.commit(),
        puedeCommit: () => this.store.vista() === 'cambios' && this.puedeCommit(),
      }),
    );

    effect((limpiar) => {
      const repo = this.repo();
      this.versionRepo();
      let vigente = true;
      limpiar(() => {
        vigente = false;
      });
      if (!repo) {
        this.cargando.set(false);
        return;
      }

      // El indicador solo se ve en la carga inicial o al cambiar de repo; después,
      // la lista se recarga en silencio y se reemplaza al llegar.
      const previo = untracked(this.estado);
      if (previo === null) this.cargando.set(true);
      else this.refrescando.set(true);
      this.errorEstado.set('');
      void this.ipc
        .call<EstadoGit>('git_estado', { repo })
        .then(
          (estado) => {
            if (vigente) this.estado.set(estado);
          },
          (error: unknown) => {
            if (vigente) this.errorEstado.set(ErrorArgos.desde(error).message);
          },
        )
        .finally(() => {
          if (vigente) {
            this.cargando.set(false);
            this.refrescando.set(false);
          }
        });
    });

    // La selección sigue al estado: lo nuevo empieza con lo que tiene el índice y,
    // si el índice de un archivo cambió por fuera (terminal, stash, un commit), su
    // selección vuelve a la del índice. Va antes que el diff: así el diff nuevo
    // ya encuentra la selección al día.
    effect(() => {
      const repo = this.repo();
      const filas = this.filas();
      if (!repo || !untracked(this.estado)) return;
      untracked(() => {
        const previa = this.seleccion();
        const nueva = new Map<string, SeleccionArchivo>();
        const firmas = new Map<string, string>();
        for (const fila of filas) {
          const clave = `${repo}\0${fila.ruta}`;
          const firma = firmaIndice(fila);
          firmas.set(clave, firma);
          const actual = previa.get(fila.ruta);
          nueva.set(
            fila.ruta,
            actual && this.firmas.get(clave) === firma ? actual : inicialDesdeIndice(fila),
          );
        }
        this.firmas = firmas;
        this.seleccion.set(nueva);
      });
    });

    // El diff (frente a `HEAD`) del archivo activo. No cambia al marcar: solo se
    // pide al elegir otro archivo, cuando el archivo cambió en el estado o con un
    // aviso del disco o de un commit. Si ya está en memoria se pinta en el mismo
    // cuadro; si no, el anterior sigue a la vista (atenuado) hasta que llega.
    effect((limpiar) => {
      const repo = this.repo();
      const fila = this.filaActiva();
      const espera = this.cargando() || this.refrescando();
      const aviso = this.avisosDiff();
      const clave = repo && fila ? `${repo}\0${fila.ruta}` : null;
      untracked(() => this.vaciarConAviso(aviso));
      if (clave !== this.claveDiff) {
        const mismoRepo = !!clave && this.claveDiff?.startsWith(`${repo}\0`);
        this.claveDiff = clave;
        this.ultimoDiff = null;
        this.errorDiff.set('');
        this.cargandoDiff.set(false);
        if (!mismoRepo) {
          this.diff.set(null);
          this.rutaDiff.set(null);
        }
      }
      if (!repo || !fila || !clave || fila.protegido) return;
      const firma = firmaArchivo(fila);
      const pedido = JSON.stringify([clave, firma, aviso.version]);
      if (pedido === this.ultimoDiff) return;
      const listo = this.diffs.obtener(clave, firma);
      if (listo) {
        this.ultimoDiff = pedido;
        untracked(() => this.mostrar(fila.ruta, listo.diff, listo.colores));
        return;
      }
      if (espera) return;
      this.ultimoDiff = pedido;

      let vigente = true;
      const lento = setTimeout(() => {
        if (vigente) this.cargandoDiff.set(true);
      }, ESPERA_CARGANDO);
      limpiar(() => {
        vigente = false;
        clearTimeout(lento);
        // Si se corta antes de llegar, la próxima vuelta lo vuelve a pedir (o
        // se une al pedido en camino).
        if (this.ultimoDiff === pedido) this.ultimoDiff = null;
      });
      const inicio = performance.now();
      void this.pedirDiff(repo, fila.ruta, firma).then(
        (diff) => {
          if (!vigente) return;
          medirDiff.etapa('ipc', inicio);
          vigente = false;
          clearTimeout(lento);
          this.cargandoDiff.set(false);
          this.errorDiff.set('');
          this.mostrar(fila.ruta, diff, this.diffs.colores(clave, diff.version));
        },
        (error: unknown) => {
          if (!vigente) return;
          vigente = false;
          clearTimeout(lento);
          this.cargandoDiff.set(false);
          this.ultimoDiff = null;
          const fallo = ErrorArgos.desde(error);
          this.errorDiff.set(fallo.codigo === 'protegido' ? 'Contenido protegido' : fallo.message);
        },
      );
    });

    // Precarga (RP-03): después de cada estado, los diffs y colores de los
    // archivos cambiados, de uno en uno y cuando el navegador está libre. Se
    // corta al cambiar de repo o al llegar otro estado (y sigue con ese).
    effect((limpiar) => {
      const repo = this.repo();
      const filas = this.filas();
      const aviso = this.avisosDiff();
      if (!repo || !untracked(this.estado)) return;
      let vigente = true;
      limpiar(() => {
        vigente = false;
      });
      untracked(() => {
        this.vaciarConAviso(aviso);
        void this.precargar(repo, filas, () => vigente);
      });
    });

    // Colores de sintaxis del diff (misma gramática que el editor de Archivos).
    effect((limpiar) => {
      const diff = this.diff();
      const ruta = this.rutaDiff();
      const repo = untracked(this.repo);
      if (!diff || diff.aviso || !ruta || !repo) {
        this.colores.set(null);
        return;
      }
      const clave = `${repo}\0${ruta}`;
      const guardados = this.diffs.colores(clave, diff.version);
      if (guardados) {
        this.colores.set(guardados);
        return;
      }
      let vigente = true;
      limpiar(() => {
        vigente = false;
      });
      // Los bloques de las primeras líneas se colorean antes de pintar; los
      // demás, por grupos cuando el navegador está libre (RP-05).
      const aplicar = (resaltar: Resaltador): void => {
        const inicio = performance.now();
        const [primero, ...resto] = gruposParaColorear(diff, PRIMERAS_LINEAS);
        let mapa = colorear(primero, ruta, resaltar);
        medirDiff.etapa('resaltado', inicio);
        this.colores.set(mapa);
        this.medirPintado();
        void (async () => {
          for (const grupo of resto) {
            await enReposo();
            if (!vigente) return;
            mapa = new Map([...mapa, ...colorear(grupo, ruta, resaltar)]);
            this.colores.set(mapa);
          }
          this.diffs.guardarColores(clave, diff.version, mapa);
        })();
      };
      // Con el motor ya cargado se colorea antes de pintar: sin parpadeo.
      const listo = resaltadoListo();
      if (listo) {
        aplicar(listo);
        return;
      }
      this.colores.set(null);
      void cargarResaltado().then(
        (resaltar) => {
          if (vigente) aplicar(resaltar);
        },
        // Sin el motor del editor, el diff se queda plano.
        () => undefined,
      );
    });

    // Un diff grande se pinta por partes (RP-05): las primeras líneas en el
    // mismo cuadro y el resto por lotes, cuando el navegador está libre.
    effect((limpiar) => {
      const diff = this.diff();
      const limite = this.limite();
      const total = diff?.bloques.reduce((n, b) => n + b.lineas.length, 0) ?? 0;
      if (limite >= total) {
        if (medirDiff.activa && total > PRIMERAS_LINEAS) {
          afterNextRender(() => medirDiff.completo(), { injector: this.injector });
        }
        return;
      }
      let vigente = true;
      limpiar(() => {
        vigente = false;
      });
      void enReposo().then(() => {
        if (vigente) this.limite.set(limite + LOTE_LINEAS);
      });
    });

    effect((limpiar) => {
      const repo = this.repo();
      const version = this.versionReglas();
      this.errorValidacion.set('');
      if (!repo) return;

      let vigente = true;
      limpiar(() => {
        vigente = false;
      });
      const mensaje = untracked(this.mensaje);
      void this.ipc.call<ValidacionCommit>('git_validar_commit', { repo, mensaje }).then(
        (validacion) => {
          if (vigente) this.resultadoValidacion.set({ repo, version, reglas: validacion });
        },
        (error: unknown) => {
          if (vigente) this.errorValidacion.set(ErrorArgos.desde(error).message);
        },
      );
    });
  }

  /** Pone a la vista el diff de un archivo, con sus colores si ya están. */
  private mostrar(ruta: string, diff: DiffGit, colores: Colores | null): void {
    medirDiff.marcar('datos');
    this.diff.set(diff);
    this.rutaDiff.set(ruta);
    this.colores.set(colores);
    this.revisarVersion(ruta, diff);
    if (colores) this.medirPintado();
  }

  private medirPintado(): void {
    if (medirDiff.activa) afterNextRender(() => medirDiff.pintado(), { injector: this.injector });
  }

  /** Un aviso del disco o de un commit deja viejos los diffs guardados de ese repo. */
  private vaciarConAviso(aviso: { repo: string; version: number }): void {
    if (aviso.version === this.ultimoAviso) return;
    this.ultimoAviso = aviso.version;
    this.diffs.vaciar(aviso.repo || undefined);
  }

  /** `git_diff` de un archivo; se guarda en memoria y no se repite mientras está en camino. */
  private pedirDiff(repo: string, ruta: string, firma: string): Promise<DiffGit> {
    const clave = `${repo}\0${ruta}`;
    const version = this.diffs.version;
    const llave = `${clave}\0${firma}\0${version}`;
    let pedido = this.enCurso.get(llave);
    if (!pedido) {
      pedido = this.ipc.call<DiffGit>('git_diff', { repo, ruta }).then(
        (diff) => {
          this.enCurso.delete(llave);
          this.diffs.guardar(clave, firma, diff, version);
          return diff;
        },
        (error: unknown) => {
          this.enCurso.delete(llave);
          throw error;
        },
      );
      this.enCurso.set(llave, pedido);
    }
    return pedido;
  }

  /** Diffs y colores de los archivos cambiados que aún no están en memoria (RP-03). */
  private async precargar(repo: string, filas: Fila[], vigente: () => boolean): Promise<void> {
    const candidatas = filas
      .filter(
        (fila) =>
          !fila.protegido &&
          fila.pendiente?.estado !== 'U' &&
          fila.cifras &&
          fila.cifras.agregadas + fila.cifras.quitadas <= MAX_LINEAS_PRECARGA,
      )
      .slice(0, MAX_PRECARGA);
    for (const fila of candidatas) {
      await enReposo();
      if (!vigente()) return;
      const clave = `${repo}\0${fila.ruta}`;
      const firma = firmaArchivo(fila);
      let listo = this.diffs.obtener(clave, firma);
      if (!listo) {
        try {
          await this.pedirDiff(repo, fila.ruta, firma);
        } catch {
          continue;
        }
        if (!vigente()) return;
        listo = this.diffs.obtener(clave, firma);
      }
      if (!listo || listo.diff.aviso || listo.colores) continue;
      const resaltar = resaltadoListo() ?? (await cargarResaltado().catch(() => null));
      if (!resaltar) return;
      await enReposo();
      if (!vigente()) return;
      this.diffs.guardarColores(
        clave,
        listo.diff.version,
        colorear(listo.diff, fila.ruta, resaltar),
      );
    }
  }

  protected async copiar(texto: string, tipo: 'nombre' | 'ruta'): Promise<void> {
    const ok = await copiarTexto(this.doc, texto);
    this.avisos.avisar(
      ok
        ? tipo === 'nombre'
          ? 'Nombre copiado'
          : 'Ruta copiada'
        : 'No se pudo copiar al portapapeles',
      ok ? 'ok' : 'bad',
    );
  }

  protected seleccionar(ruta: string, evento: MouseEvent): void {
    const seleccion = this.doc.getSelection();
    if (
      evento.detail &&
      seleccion &&
      !seleccion.isCollapsed &&
      (evento.currentTarget as HTMLElement).contains(seleccion.anchorNode)
    )
      return;
    medirDiff.marcar('clic');
    this.elegida.set(ruta);
  }

  /** Lo elegido de un archivo; si aún no está en la selección, lo que tiene el índice. */
  protected seleccionDe(fila: Fila): SeleccionArchivo {
    return this.seleccion().get(fila.ruta) ?? inicialDesdeIndice(fila);
  }

  /** 0 = fuera del commit, 1 = completo, 2 = en parte. */
  protected nivelDe(fila: Fila): 0 | 1 | 2 {
    return nivel(this.seleccionDe(fila));
  }

  /** Casilla de un bloque: todas sus líneas, ninguna o algunas. */
  protected estadoBloque(bloque: BloqueDiff): 'true' | 'false' | 'mixed' {
    const ids = bloque.lineas.filter((l) => l.tipo !== ' ').map((l) => l.id);
    const elegidas = ids.filter((id) => this.elegidas().has(id)).length;
    return elegidas === 0 ? 'false' : elegidas === ids.length ? 'true' : 'mixed';
  }

  private cambiar(ruta: string, valor: SeleccionArchivo): void {
    this.seleccion.update((actual) => new Map(actual).set(ruta, valor));
    this.reiniciadas.update((r) => {
      if (!r.has(ruta)) return r;
      const sin = new Set(r);
      sin.delete(ruta);
      return sin;
    });
  }

  /**
   * Si el archivo cambió en el disco, sus líneas elegidas ya no corresponden:
   * vuelve a lo que tiene el índice y se avisa en la fila (como GitHub Desktop).
   */
  private revisarVersion(ruta: string, diff: DiffGit): void {
    const actual = this.seleccion().get(ruta);
    const fila = this.filas().find((f) => f.ruta === ruta);
    if (actual?.tipo !== 'lineas' || actual.version === diff.version || !fila) return;
    this.seleccion.update((m) => new Map(m).set(ruta, inicialDesdeIndice(fila)));
    this.reiniciadas.update((r) => new Set(r).add(ruta));
  }

  protected abrirMenuMas(evento: MouseEvent): void {
    const caja = (evento.currentTarget as HTMLElement).getBoundingClientRect();
    this.menu.set({ x: caja.left, y: caja.bottom + 4, fila: null });
  }

  protected abrirMenuFila(evento: Event, fila: Fila): void {
    evento.preventDefault();
    if (evento instanceof MouseEvent && evento.type === 'contextmenu') {
      this.menu.set({ x: evento.clientX, y: evento.clientY, fila });
    } else {
      const caja = (evento.target as HTMLElement).getBoundingClientRect();
      this.menu.set({ x: caja.left + 24, y: caja.bottom, fila });
    }
  }

  protected elegirEnMenu(id: string): void {
    const fila = this.menu()?.fila ?? null;
    this.menu.set(null);
    const rutas = fila ? [fila.ruta] : null;
    if (id === 'stash') this.stash.abrir('guardar', rutas);
    else if (id === 'descartar') this.stash.abrir('descartar', rutas);
    else if (id === 'marcar' && fila) void this.marcarFila(fila);
    else if (id === 'nombre' && fila) void this.copiar(fila.nombre, 'nombre');
    else if (id === 'copiar' && fila) void this.copiar(fila.ruta, 'ruta');
  }

  protected verHistorial(): void {
    this.store.vista.set('historial');
  }

  protected pedirSync(operacion: 'fetch' | 'push'): void {
    this.sincronizar.pedir(operacion);
  }

  /** Por qué el botón de commit está apagado, como en `commitUi` de la maqueta. */
  protected readonly motivoCommit = computed(() => {
    if (this.validacion()?.rama_protegida) return 'Commit bloqueado en rama protegida';
    if (!this.totalMarcados()) return 'Marca al menos un archivo';
    if (!this.mensaje().trim()) return 'Escribe un mensaje';
    return '';
  });

  /** Marcar o quitar un archivo entero. No llama a Rust: solo cambia la selección. */
  protected marcarFila(fila: Fila): void {
    if (fila.pendiente?.estado === 'U') return;
    const actual = this.nivelDe(fila);
    if (fila.protegido && actual === 0) return;
    // Como GitHub Desktop: un archivo en parte pasa a completo; uno completo, a nada.
    this.cambiar(fila.ruta, actual === 1 || fila.protegido ? NADA : TODO);
  }

  protected marcarTodos(): void {
    const incluir = !this.todosMarcados();
    const filas = this.filas().filter((fila) => !fila.protegido && fila.pendiente?.estado !== 'U');
    this.seleccion.update((actual) => {
      const nueva = new Map(actual);
      for (const fila of filas) nueva.set(fila.ruta, incluir ? TODO : NADA);
      return nueva;
    });
    this.reiniciadas.set(new Set());
  }

  protected marcarBloque(bloque: BloqueDiff): void {
    this.marcarLineas(bloque.lineas.filter((linea) => linea.tipo !== ' ').map((linea) => linea.id));
  }

  protected marcarLineas(lineas: number[]): void {
    const fila = this.filaActiva();
    const diff = this.diff();
    if (!fila || !diff || diff.aviso || fila.protegido || this.diffViejo()) return;
    this.cambiar(fila.ruta, alternarLineas(this.seleccionDe(fila), diff, lineas));
  }

  /** Un archivo cambió en el disco antes del commit: las líneas elegidas vuelven a las del índice. */
  private reiniciarLineas(): void {
    const reiniciadas = new Set(this.reiniciadas());
    const nueva = new Map(this.seleccion());
    for (const fila of this.filas()) {
      if (nueva.get(fila.ruta)?.tipo !== 'lineas') continue;
      nueva.set(fila.ruta, inicialDesdeIndice(fila));
      reiniciadas.add(fila.ruta);
    }
    this.seleccion.set(nueva);
    this.reiniciadas.set(reiniciadas);
  }

  protected async commit(): Promise<void> {
    const repo = this.repo();
    if (!repo || !this.puedeCommit()) return;
    this.ocupado.set(true);
    this.errorOperacion.set('');
    this.hook.set(null);
    const mensaje = this.mensaje();
    const descripcion = this.descripcion();
    let desuscribir: (() => void) | undefined;
    let desuscribirSalida: (() => void) | undefined;
    let modifico = false;
    // La salida de los hooks llega en vivo; la ventana se abre con lo primero
    // que escriben y, si se cierra, no vuelve a abrirse sola hasta el final.
    let enVivo = '';
    let mostrado = false;
    let terminado = false;
    try {
      desuscribir = await this.ipc.escuchar<{ repo: string; archivos_modificados: boolean }>(
        'git-hook-rechazado',
        (evento) => {
          if (evento.repo === repo) modifico = evento.archivos_modificados;
        },
      );
      desuscribirSalida = await this.ipc.escuchar<{ repo: string; texto: string }>(
        'git-commit-salida',
        (evento) => {
          if (terminado || evento.repo !== repo || this.repo() !== repo) return;
          enVivo += evento.texto;
          this.hook.set({ salida: enVivo, fallo: false, modifico: false, enCurso: true });
          if (!mostrado) {
            mostrado = true;
            this.verHook.set(true);
          }
        },
      );
      const resultado = await this.ipc.call<SalidaCommit>('git_commit', {
        repo,
        mensaje,
        descripcion,
        seleccion: paraCommit(this.seleccion()),
      });
      terminado = true;
      if (this.repo() === repo) {
        // Lo que queda vuelve a empezar desde el índice en la próxima recarga.
        this.firmas = new Map();
        this.mensaje.set('');
        this.descripcion.set('');
        if (resultado.salida || resultado.archivos_modificados) {
          this.hook.set({
            salida: resultado.salida,
            fallo: false,
            modifico: resultado.archivos_modificados,
          });
          if (!mostrado) this.verHook.set(true);
        } else {
          this.hook.set(null);
        }
      }
    } catch (error) {
      terminado = true;
      if (this.repo() !== repo) return;
      const fallo = ErrorArgos.desde(error);
      if (String(fallo.codigo) === 'hook_rechazo') {
        this.hook.set({ salida: fallo.message, fallo: true, modifico });
        this.verHook.set(true);
      } else {
        if (String(fallo.codigo) === 'cambio_en_disco') this.reiniciarLineas();
        this.errorOperacion.set(fallo.message);
        // Por ejemplo, el tiempo máximo: lo que alcanzaron a escribir los hooks sigue a la vista.
        this.hook.set(enVivo ? { salida: enVivo, fallo: true, modifico } : null);
      }
    } finally {
      desuscribir?.();
      desuscribirSalida?.();
      // Un hook puede cambiar archivos además de crear el commit.
      this.eventos.avisar(repo, ['commits', 'indice', 'arbol']);
      this.ocupado.set(false);
    }
  }
}
