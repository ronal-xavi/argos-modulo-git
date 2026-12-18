//! Lote H: casos de uso del historial. La lógica de Git vive en `adapters/git/historial.rs`.

use crate::adapters::git::Git;
use crate::adapters::git::historial::{self, DetalleCommit, DiffArchivo, PaginaLog};
use crate::error::Resultado;

/// Una página del historial: `todas` incluye todas las ramas; `desde` es el
/// número de commits ya cargados.
pub fn log(
    git: &Git,
    todas: bool,
    desde: Option<usize>,
    limite: Option<usize>,
) -> Resultado<PaginaLog> {
    historial::log(git, todas, desde.unwrap_or(0), limite.unwrap_or(200))
}

pub fn show(git: &Git, hash: &str) -> Resultado<DetalleCommit> {
    historial::detalle(git, hash)
}

pub fn diff_archivo(git: &Git, hash: &str, ruta: &str) -> Resultado<DiffArchivo> {
    historial::diff_archivo(git, hash, ruta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::git::pruebas::repo_temporal;

    #[test]
    fn usa_valores_por_defecto() {
        let (_t, git) = repo_temporal();
        let p = log(&git, true, None, None).unwrap();
        assert_eq!(p.commits.len(), 1);
        let d = show(&git, &p.commits[0].hash).unwrap();
        assert_eq!(d.commit.asunto, "feat: commit inicial");
        let diff = diff_archivo(&git, &p.commits[0].hash, "README.md").unwrap();
        assert!(diff.diff.contains("+# prueba"));
    }
}
