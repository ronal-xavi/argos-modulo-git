// Tipos que devuelve Rust. Deben coincidir con los `#[derive(Serialize)]` de src-tauri.

export interface AppInfo {
  name: string;
  version: string;
  os: string;
}

export interface Workspace {
  id: string;
  nombre: string;
  raiz: string;
}

export type TipoEntrada = 'carpeta' | 'archivo';

export interface Entrada {
  nombre: string;
  /** Relativa a la raíz del workspace, con `/`. */
  ruta: string;
  tipo: TipoEntrada;
  tamano: number;
  modificado: number | null;
  oculto: boolean;
  protegido: boolean;
  enlace: boolean;
}

export interface Contenido {
  texto: string;
  codificacion: string;
  finDeLinea: 'LF' | 'CRLF' | 'mixto' | 'ninguno';
  tamano: number;
  lineas: number;
}

export interface Coincidencia {
  ruta: string;
  nombre: string;
  posiciones: number[];
}

export type CodigoError =
  | 'ruta_invalida'
  | 'fuera_del_workspace'
  | 'no_encontrado'
  | 'protegido'
  | 'workspace_desconocido'
  | 'demasiado_grande'
  | 'no_es_texto'
  | 'no_es_carpeta'
  | 'no_es_archivo'
  | 'io'
  | 'sin_tauri'
  | 'sin_token'
  // Logs (AWS)
  | 'aws_sesion_vencida'
  | 'aws_sin_sesion'
  | 'aws_sin_permiso'
  | 'aws_sin_conexion'
  | 'aws_limite'
  | 'aws_parametros'
  | 'aws_no_encontrado'
  | 'aws_fallo'
  | 'aws_sin_config'
  | 'aws_perfil_desconocido'
  | 'aws_cancelado'
  | 'aws_sin_cli'
  | 'logs_cancelada'
  | 'logs_live_tail_cerrada'
  | 'logs_live_tail_limite'
  // Túneles
  | 'tunel_invalido'
  | 'tunel_desconocido'
  | 'tunel_activo'
  | 'prueba_invalida'
  | 'prueba_desconocida'
  | 'prueba_red'
  | 'pruebas_sin_claude'
  | 'pruebas_cancelado'
  | 'pruebas_agente'
  | 'puerto_ocupado'
  | 'terminal'
  | 'desconocido';

/** Error que llega de Rust como `{ codigo, mensaje }`. */
export class ErrorArgos extends Error {
  constructor(
    readonly codigo: CodigoError,
    mensaje: string,
  ) {
    super(mensaje);
    this.name = 'ErrorArgos';
  }

  static desde(valor: unknown): ErrorArgos {
    if (valor instanceof ErrorArgos) return valor;
    if (valor && typeof valor === 'object' && 'codigo' in valor && 'mensaje' in valor) {
      const v = valor as { codigo: CodigoError; mensaje: string };
      return new ErrorArgos(v.codigo, v.mensaje);
    }
    return new ErrorArgos('desconocido', valor instanceof Error ? valor.message : String(valor));
  }
}
