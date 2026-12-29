/** Un repositorio de Git agregado a un workspace. Igual a `domain/repo.rs`. */
export interface Repo {
  id: string;
  nombre: string;
  workspace: string;
  raiz: string;
  /** Relativa a la raíz del workspace, con `/`. En un repo externo, la absoluta. */
  ruta: string;
  /** Agregado a mano desde fuera del workspace («Otras ubicaciones»). */
  externo?: boolean;
}

export type Proveedor = 'azure' | 'github';

/** Configuración de Git de un workspace. Igual a `ConfigWorkspace` en Rust. */
export interface ConfigWorkspace {
  automatico: boolean;
  proveedor: Proveedor;
  /** Expresión regular; vacío = ninguna rama protegida. */
  ramasProtegidas: string;
  /** Expresión regular del mensaje de commit; vacío = cualquiera. */
  convencion: string;
  convencionEjemplo: string;
  origenTuneles: string;
  /** Azure DevOps. */
  organizacion: string;
  proyecto: string;
  /** GitHub. */
  cuenta: string;
}

/** Lo único que la interfaz sabe de un token: si está guardado. */
export interface EstadoCredencial {
  guardado: boolean;
}
