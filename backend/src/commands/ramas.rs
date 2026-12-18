//! Lote H: ramas locales y remotas.

use crate::adapters::git::Git;
use crate::adapters::git::ramas::{Fusion, Rama};
use crate::application::config_workspace::{AlmacenConfigWorkspace, ConfigWorkspace};
use crate::application::credenciales::Tokens;
use crate::application::ramas;
use crate::application::repos::RegistroRepos;
use crate::application::sincronizar;
use crate::application::workspaces::RegistroWorkspaces;
use crate::error::Resultado;
use crate::tauri::State;

/// El `Git` del repo y la configuración de su workspace (ramas protegidas).
fn contexto(
    repos: &RegistroRepos,
    workspaces: &RegistroWorkspaces,
    almacen: &AlmacenConfigWorkspace,
    repo: &str,
) -> Resultado<(Git, ConfigWorkspace)> {
    let r = repos.obtener(repo)?;
    let config = almacen.obtener(&workspaces.obtener(&r.workspace)?);
    Ok((repos.git(repo)?, config))
}

pub async fn git_ramas(
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    almacen: State<'_, AlmacenConfigWorkspace>,
    repo: String,
) -> Resultado<Vec<Rama>> {
    let (git, config) = contexto(&repos, &workspaces, &almacen, &repo)?;
    ramas::listar(&git, &config)
}

/// Cambia de rama; si solo existe en origin crea la local.
pub async fn git_cambiar_rama(
    repos: State<'_, RegistroRepos>,
    repo: String,
    rama: String,
) -> Resultado<()> {
    ramas::cambiar(&repos.git(&repo)?, &rama)
}

pub async fn git_crear_rama(
    repos: State<'_, RegistroRepos>,
    repo: String,
    rama: String,
    desde: String,
    cambiar: bool,
) -> Resultado<()> {
    ramas::crear(&repos.git(&repo)?, &rama, &desde, cambiar)
}

pub async fn git_renombrar_rama(
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    almacen: State<'_, AlmacenConfigWorkspace>,
    repo: String,
    rama: String,
    nuevo: String,
) -> Resultado<()> {
    let (git, config) = contexto(&repos, &workspaces, &almacen, &repo)?;
    ramas::renombrar(&git, &config, &rama, &nuevo)
}

/// Fusiona `origen` en la rama actual.
pub async fn git_merge(
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    almacen: State<'_, AlmacenConfigWorkspace>,
    repo: String,
    origen: String,
) -> Resultado<Fusion> {
    let (git, config) = contexto(&repos, &workspaces, &almacen, &repo)?;
    ramas::fusionar(&git, &config, &origen)
}

/// Elimina una rama local (`git branch -d`, nunca forzado).
pub async fn git_eliminar_rama(
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    almacen: State<'_, AlmacenConfigWorkspace>,
    repo: String,
    rama: String,
) -> Resultado<()> {
    let (git, config) = contexto(&repos, &workspaces, &almacen, &repo)?;
    ramas::eliminar_local(&git, &config, &rama)
}

/// Elimina `origin/<rama>` del servidor. `rama` va sin el prefijo `origin/`.
pub async fn git_eliminar_rama_remota(
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    almacen: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
    repo: String,
    rama: String,
) -> Resultado<()> {
    let (git, config) = contexto(&repos, &workspaces, &almacen, &repo)?;
    let git = sincronizar::con_credencial(git, &config, &tokens)?;
    ramas::eliminar_remota(&git, &config, &rama)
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
    pub struct PGitRamas {
        repo: String,
    }

    pub fn git_ramas(ctx: &Contexto, p: PGitRamas) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(s.bloquear(super::git_ramas(State(&*s.repos), State(&s.workspaces), State(s.configs), p.repo)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitCambiarRama {
        repo: String,
        rama: String,
    }

    pub fn git_cambiar_rama(ctx: &Contexto, p: PGitCambiarRama) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, false, false)?;
        responder(s.bloquear(super::git_cambiar_rama(State(&*s.repos), p.repo, p.rama)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitCrearRama {
        repo: String,
        rama: String,
        desde: String,
        cambiar: bool,
    }

    pub fn git_crear_rama(ctx: &Contexto, p: PGitCrearRama) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, false, false)?;
        responder(s.bloquear(super::git_crear_rama(State(&*s.repos), p.repo, p.rama, p.desde, p.cambiar)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitRenombrarRama {
        repo: String,
        rama: String,
        nuevo: String,
    }

    pub fn git_renombrar_rama(ctx: &Contexto, p: PGitRenombrarRama) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, false, false)?;
        responder(s.bloquear(super::git_renombrar_rama(State(&*s.repos), State(&s.workspaces), State(s.configs), p.repo, p.rama, p.nuevo)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitMerge {
        repo: String,
        origen: String,
    }

    pub fn git_merge(ctx: &Contexto, p: PGitMerge) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, false, false)?;
        responder(s.bloquear(super::git_merge(State(&*s.repos), State(&s.workspaces), State(s.configs), p.repo, p.origen)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitEliminarRama {
        repo: String,
        rama: String,
    }

    pub fn git_eliminar_rama(ctx: &Contexto, p: PGitEliminarRama) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, false, false)?;
        responder(s.bloquear(super::git_eliminar_rama(State(&*s.repos), State(&s.workspaces), State(s.configs), p.repo, p.rama)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitEliminarRamaRemota {
        repo: String,
        rama: String,
    }

    pub fn git_eliminar_rama_remota(ctx: &Contexto, p: PGitEliminarRamaRemota) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, true, false)?;
        responder(s.bloquear(super::git_eliminar_rama_remota(State(&*s.repos), State(&s.workspaces), State(s.configs), State(&s.tokens), p.repo, p.rama)))
    }
}
