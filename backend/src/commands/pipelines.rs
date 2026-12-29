use super::proveedor::{abrir, cliente_repo, contexto_git, en_hilo};
use crate::application::config_workspace::AlmacenConfigWorkspace;
use crate::application::credenciales::Tokens;
use crate::application::pipelines::{self, Detalle, Ejecuciones, Filtros, Log};
use crate::application::proveedor::{Cliente, Remoto};
use crate::application::repos::RegistroRepos;
use crate::application::workspaces::RegistroWorkspaces;
use crate::error::Resultado;
use crate::tauri::{AppHandle, State};

pub async fn pipelines_listar(
    repo: String,
    filtros: Filtros,
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
) -> Resultado<Ejecuciones> {
    let (git, config) = contexto_git(&repo, &repos, &workspaces, &configs)?;
    let tokens = tokens.inner().clone();
    let (cliente, remoto, filtros) = en_hilo(move || {
        let filtros = pipelines::normalizar(&git, filtros)?;
        let remoto = Remoto::de_git(&git, config.proveedor)?;
        let cliente = Cliente::para_repo(&config, &tokens, &remoto)?;
        Ok((cliente, remoto, filtros))
    })
    .await?;
    pipelines::listar(&cliente, &remoto, &filtros).await
}

pub async fn pipelines_detalle(
    repo: String,
    ejecucion: u64,
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
) -> Resultado<Detalle> {
    let (cliente, remoto) = cliente_repo(&repo, &repos, &workspaces, &configs, &tokens).await?;
    pipelines::detalle(&cliente, &remoto, ejecucion).await
}

pub async fn pipelines_log(
    repo: String,
    ejecucion: u64,
    nodo: String,
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
) -> Resultado<Log> {
    let (cliente, remoto) = cliente_repo(&repo, &repos, &workspaces, &configs, &tokens).await?;
    pipelines::log(&cliente, &remoto, ejecucion, &nodo).await
}

// Tauri inyecta app, State y otros tipos que no podemos agrupar sin romper el contrato IPC
#[allow(clippy::too_many_arguments)]
pub async fn pipelines_abrir(
    app: AppHandle,
    repo: String,
    ejecucion: u64,
    nodo: Option<String>,
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
) -> Resultado<()> {
    let (cliente, remoto) = cliente_repo(&repo, &repos, &workspaces, &configs, &tokens).await?;
    let url = pipelines::url_ejecucion(&cliente, &remoto, ejecucion, nodo.as_deref()).await?;
    abrir(&app, url)
}

// --- rpc generado ---
// Lo genera scripts/generar-rpc.py: un método del sidecar por comando, con sus parámetros.
#[allow(unused_variables, clippy::redundant_locals)]
pub mod rpc {
    use super::*;
    use crate::sidecar::responder;
    use argos_sidecar::{Contexto, Error};
    use serde::Deserialize;
    use serde_json::Value;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PPipelinesListar {
        repo: String,
        filtros: Filtros,
    }

    pub fn pipelines_listar(ctx: &Contexto, p: PPipelinesListar) -> Result<Value, Error> {
        let (s, config) = crate::ajustes::remoto(ctx, &p.repo, true)?;
        responder(s.bloquear(super::pipelines_listar(p.repo, p.filtros, State(&*s.repos), State(&s.workspaces), State(&config), State(&s.tokens))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PPipelinesDetalle {
        repo: String,
        ejecucion: u64,
    }

    pub fn pipelines_detalle(ctx: &Contexto, p: PPipelinesDetalle) -> Result<Value, Error> {
        let (s, config) = crate::ajustes::remoto(ctx, &p.repo, true)?;
        responder(s.bloquear(super::pipelines_detalle(p.repo, p.ejecucion, State(&*s.repos), State(&s.workspaces), State(&config), State(&s.tokens))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PPipelinesLog {
        repo: String,
        ejecucion: u64,
        nodo: String,
    }

    pub fn pipelines_log(ctx: &Contexto, p: PPipelinesLog) -> Result<Value, Error> {
        let (s, config) = crate::ajustes::remoto(ctx, &p.repo, true)?;
        responder(s.bloquear(super::pipelines_log(p.repo, p.ejecucion, p.nodo, State(&*s.repos), State(&s.workspaces), State(&config), State(&s.tokens))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PPipelinesAbrir {
        repo: String,
        ejecucion: u64,
        nodo: Option<String>,
    }

    pub fn pipelines_abrir(ctx: &Contexto, p: PPipelinesAbrir) -> Result<Value, Error> {
        let (s, config) = crate::ajustes::remoto(ctx, &p.repo, true)?;
        responder(s.bloquear(super::pipelines_abrir(crate::tauri::AppHandle, p.repo, p.ejecucion, p.nodo, State(&*s.repos), State(&s.workspaces), State(&config), State(&s.tokens))))
    }
}
