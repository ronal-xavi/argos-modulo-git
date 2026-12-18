//! Lote H: historial de commits y detalle de un commit.

use crate::adapters::git::historial::{DetalleCommit, DiffArchivo, PaginaLog};
use crate::application::historial;
use crate::application::repos::RegistroRepos;
use crate::error::Resultado;
use crate::tauri::State;

/// Una página del historial. `desde` es cuántos commits se saltan; `limite`, cuántos se piden (máximo 500).
pub async fn git_log(
    repos: State<'_, RegistroRepos>,
    repo: String,
    todas: bool,
    desde: Option<usize>,
    limite: Option<usize>,
) -> Resultado<PaginaLog> {
    historial::log(&repos.git(&repo)?, todas, desde, limite)
}

/// Autor, mensaje y archivos de un commit (sin diff).
pub async fn git_show(
    repos: State<'_, RegistroRepos>,
    repo: String,
    hash: String,
) -> Resultado<DetalleCommit> {
    historial::show(&repos.git(&repo)?, &hash)
}

/// Diff de un archivo del commit. Falla con `protegido` si el archivo lo está.
pub async fn git_show_archivo(
    repos: State<'_, RegistroRepos>,
    repo: String,
    hash: String,
    ruta: String,
) -> Resultado<DiffArchivo> {
    historial::diff_archivo(&repos.git(&repo)?, &hash, &ruta)
}

// --- rpc generado ---
// Lo genera scripts/generar-rpc.py: un método del sidecar por comando, con sus parámetros.
#[allow(unused_variables, clippy::redundant_locals)]
pub mod rpc {
    use super::*;
    use crate::sidecar::{Servicios, responder};
    use argos_sidecar::{Contexto, Error};
    use serde::Deserialize;
    use serde_json::Value;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitLog {
        repo: String,
        todas: bool,
        desde: Option<usize>,
        limite: Option<usize>,
    }

    pub fn git_log(ctx: &Contexto, p: PGitLog) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(s.bloquear(super::git_log(State(&*s.repos), p.repo, p.todas, p.desde, p.limite)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitShow {
        repo: String,
        hash: String,
    }

    pub fn git_show(ctx: &Contexto, p: PGitShow) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(s.bloquear(super::git_show(State(&*s.repos), p.repo, p.hash)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitShowArchivo {
        repo: String,
        hash: String,
        ruta: String,
    }

    pub fn git_show_archivo(ctx: &Contexto, p: PGitShowArchivo) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(s.bloquear(super::git_show_archivo(State(&*s.repos), p.repo, p.hash, p.ruta)))
    }
}
