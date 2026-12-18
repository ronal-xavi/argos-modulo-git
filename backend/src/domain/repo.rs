// Temporal: lo usan los comandos de los lotes F a J.

use serde::Serialize;
use std::path::PathBuf;

/// Un repositorio de Git agregado a un workspace.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Repo {
    /// Estable: sale de la ruta canónica.
    pub id: String,
    pub nombre: String,
    /// Identificador del workspace al que pertenece.
    pub workspace: String,
    /// Ruta absoluta y canónica de la raíz del repositorio.
    pub raiz: PathBuf,
    /// Ruta relativa a la raíz del workspace, con `/`. En un repo externo, la absoluta.
    pub ruta: String,
    /// Agregado a mano desde fuera del workspace («Otras ubicaciones»). Su raíz
    /// es el límite de sus rutas, como en cualquier otro repo.
    pub externo: bool,
}
