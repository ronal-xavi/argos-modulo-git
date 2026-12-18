//! Lote H: fetch, pull, push y publicación contra origin.

use crate::adapters::git::Git;
use crate::adapters::git::remoto::EstadoSync;
use crate::application::config_workspace::AlmacenConfigWorkspace;
use crate::application::credenciales::Tokens;
use crate::application::repos::RegistroRepos;
use crate::application::sincronizar;
use crate::application::workspaces::RegistroWorkspaces;
use crate::error::Resultado;
use serde::Serialize;
use crate::tauri::State;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoPull {
    pub traidos: u32,
    pub estado: EstadoSync,
}

/// El `Git` del repo con el PAT de Azure DevOps del workspace, si `origin` es de esa organización.
fn git_con_credencial(
    repos: &RegistroRepos,
    workspaces: &RegistroWorkspaces,
    almacen: &AlmacenConfigWorkspace,
    tokens: &Tokens,
    repo: &str,
) -> Resultado<Git> {
    let r = repos.obtener(repo)?;
    let config = almacen.obtener(&workspaces.obtener(&r.workspace)?);
    sincronizar::con_credencial(repos.git(repo)?, &config, tokens)
}

/// Rama actual, destino del push y contadores de por subir y por bajar.
pub async fn git_sync_estado(
    repos: State<'_, RegistroRepos>,
    repo: String,
) -> Resultado<EstadoSync> {
    sincronizar::estado(&repos.git(&repo)?)
}

pub async fn git_fetch(
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    almacen: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
    repo: String,
) -> Resultado<EstadoSync> {
    let git = git_con_credencial(&repos, &workspaces, &almacen, &tokens, &repo)?;
    sincronizar::fetch(&git)
}

/// Solo avances simples (`--ff-only`). Si no es posible responde `conflicto`.
pub async fn git_pull(
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    almacen: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
    repo: String,
) -> Resultado<ResultadoPull> {
    let git = git_con_credencial(&repos, &workspaces, &almacen, &tokens, &repo)?;
    let (traidos, estado) = sincronizar::pull(&git)?;
    Ok(ResultadoPull { traidos, estado })
}

/// Sube la rama actual a `origin/<rama>` (debe estar publicada). Nunca fuerza.
pub async fn git_push(
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    almacen: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
    repo: String,
) -> Resultado<EstadoSync> {
    let git = git_con_credencial(&repos, &workspaces, &almacen, &tokens, &repo)?;
    sincronizar::push(&git)
}

/// Publica una rama que aún no existe en origin (`push -u`).
pub async fn git_publicar(
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    almacen: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
    repo: String,
) -> Resultado<EstadoSync> {
    let git = git_con_credencial(&repos, &workspaces, &almacen, &tokens, &repo)?;
    sincronizar::publicar(&git)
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
    pub struct PGitSyncEstado {
        repo: String,
    }

    pub fn git_sync_estado(ctx: &Contexto, p: PGitSyncEstado) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(s.bloquear(super::git_sync_estado(State(&*s.repos), p.repo)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitFetch {
        repo: String,
    }

    pub fn git_fetch(ctx: &Contexto, p: PGitFetch) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, true, false)?;
        responder(s.bloquear(super::git_fetch(State(&*s.repos), State(&s.workspaces), State(s.configs), State(&s.tokens), p.repo)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitPull {
        repo: String,
    }

    pub fn git_pull(ctx: &Contexto, p: PGitPull) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, true, false)?;
        responder(s.bloquear(super::git_pull(State(&*s.repos), State(&s.workspaces), State(s.configs), State(&s.tokens), p.repo)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitPush {
        repo: String,
    }

    pub fn git_push(ctx: &Contexto, p: PGitPush) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, true, false)?;
        responder(s.bloquear(super::git_push(State(&*s.repos), State(&s.workspaces), State(s.configs), State(&s.tokens), p.repo)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitPublicar {
        repo: String,
    }

    pub fn git_publicar(ctx: &Contexto, p: PGitPublicar) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, true, false)?;
        responder(s.bloquear(super::git_publicar(State(&*s.repos), State(&s.workspaces), State(s.configs), State(&s.tokens), p.repo)))
    }
}
