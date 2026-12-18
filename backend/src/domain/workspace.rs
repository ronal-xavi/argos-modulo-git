use serde::Serialize;
use std::path::PathBuf;

/// Carpeta raíz que el usuario eligió abrir. Todas las rutas que maneja Argos
/// son relativas a una de estas raíces.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub nombre: String,
    /// Ruta absoluta y canónica (sin enlaces simbólicos ni `..`).
    pub raiz: PathBuf,
}
