use super::proveedor::{abrir, cliente_repo, contexto_git, en_hilo};
use crate::application::config_workspace::AlmacenConfigWorkspace;
use crate::application::credenciales::Tokens;
use crate::application::proveedor::{Cliente, Remoto};
use crate::application::pull_requests::{self as pr, Creado, ListaPr, NuevoPr, RamasPr, Revision};
use crate::application::repos::RegistroRepos;
use crate::application::workspaces::RegistroWorkspaces;
use crate::error::Resultado;
use crate::tauri::{AppHandle, State};

pub async fn pr_listar(
    repo: String,
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
) -> Resultado<ListaPr> {
    let (cliente, remoto) = cliente_repo(&repo, &repos, &workspaces, &configs, &tokens).await?;
    pr::listar(cliente, remoto).await
}

pub async fn pr_ramas(
    repo: String,
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
) -> Resultado<RamasPr> {
    let (git, _) = contexto_git(&repo, &repos, &workspaces, &configs)?;
    en_hilo(move || pr::ramas(&git)).await
}

pub async fn pr_revisar(
    repo: String,
    origen: String,
    destino: String,
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
) -> Resultado<Revision> {
    let (git, _) = contexto_git(&repo, &repos, &workspaces, &configs)?;
    en_hilo(move || pr::revisar(&git, &origen, &destino)).await
}

pub async fn pr_crear(
    repo: String,
    nuevo: NuevoPr,
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
) -> Resultado<Creado> {
    let (git, config) = contexto_git(&repo, &repos, &workspaces, &configs)?;
    let tokens = tokens.inner().clone();
    let (cliente, remoto, nuevo) = en_hilo(move || {
        let remoto = Remoto::de_git(&git, config.proveedor)?;
        let cliente = Cliente::para_repo(&config, &tokens, &remoto)?;
        pr::revisar(&git, &nuevo.origen, &nuevo.destino)?.verificar_publicacion()?;
        Ok((cliente, remoto, nuevo))
    })
    .await?;
    pr::crear(&cliente, &remoto, nuevo).await
}

pub async fn pr_vincular(
    repo: String,
    id: u64,
    work_items: Vec<u64>,
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
) -> Resultado<Creado> {
    let (cliente, remoto) = cliente_repo(&repo, &repos, &workspaces, &configs, &tokens).await?;
    pr::vincular(&cliente, &remoto, id, &work_items).await
}

/// Quita el borrador de un PR (RC-12). Nunca lo completa ni lo fusiona.
pub async fn pr_publicar(
    repo: String,
    id: u64,
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
) -> Resultado<()> {
    let (cliente, remoto) = cliente_repo(&repo, &repos, &workspaces, &configs, &tokens).await?;
    pr::publicar(&cliente, &remoto, id).await
}

pub async fn pr_abrir(
    app: AppHandle,
    repo: String,
    id: u64,
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
) -> Resultado<()> {
    let (git, config) = contexto_git(&repo, &repos, &workspaces, &configs)?;
    let url = en_hilo(move || {
        let remoto = Remoto::de_git(&git, config.proveedor)?;
        pr::url_web(config.proveedor, &remoto, Some(id), None)
    })
    .await?;
    abrir(&app, url)
}

pub async fn pr_abrir_formulario(
    app: AppHandle,
    repo: String,
    origen: String,
    destino: String,
    repos: State<'_, RegistroRepos>,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
) -> Resultado<()> {
    let (git, config) = contexto_git(&repo, &repos, &workspaces, &configs)?;
    let url = en_hilo(move || {
        let remoto = Remoto::de_git(&git, config.proveedor)?;
        pr::validar_ramas(&git, &origen, &destino)?;
        pr::url_web(config.proveedor, &remoto, None, Some((&origen, &destino)))
    })
    .await?;
    abrir(&app, url)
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
    pub struct PPrListar {
        repo: String,
    }

    pub fn pr_listar(ctx: &Contexto, p: PPrListar) -> Result<Value, Error> {
        let (s, config) = crate::ajustes::remoto(ctx, &p.repo, true)?;
        responder(s.bloquear(super::pr_listar(p.repo, State(&*s.repos), State(&s.workspaces), State(&config), State(&s.tokens))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PPrRamas {
        repo: String,
    }

    pub fn pr_ramas(ctx: &Contexto, p: PPrRamas) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(s.bloquear(super::pr_ramas(p.repo, State(&*s.repos), State(&s.workspaces), State(s.configs))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PPrRevisar {
        repo: String,
        origen: String,
        destino: String,
    }

    pub fn pr_revisar(ctx: &Contexto, p: PPrRevisar) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(s.bloquear(super::pr_revisar(p.repo, p.origen, p.destino, State(&*s.repos), State(&s.workspaces), State(s.configs))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PPrCrear {
        repo: String,
        nuevo: NuevoPr,
    }

    pub fn pr_crear(ctx: &Contexto, p: PPrCrear) -> Result<Value, Error> {
        let (s, config) = crate::ajustes::remoto(ctx, &p.repo, true)?;
        responder(s.bloquear(super::pr_crear(p.repo, p.nuevo, State(&*s.repos), State(&s.workspaces), State(&config), State(&s.tokens))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PPrVincular {
        repo: String,
        id: u64,
        work_items: Vec<u64>,
    }

    pub fn pr_vincular(ctx: &Contexto, p: PPrVincular) -> Result<Value, Error> {
        let (s, config) = crate::ajustes::remoto(ctx, &p.repo, true)?;
        responder(s.bloquear(super::pr_vincular(p.repo, p.id, p.work_items, State(&*s.repos), State(&s.workspaces), State(&config), State(&s.tokens))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PPrPublicar {
        repo: String,
        id: u64,
    }

    pub fn pr_publicar(ctx: &Contexto, p: PPrPublicar) -> Result<Value, Error> {
        let (s, config) = crate::ajustes::remoto(ctx, &p.repo, true)?;
        responder(s.bloquear(super::pr_publicar(p.repo, p.id, State(&*s.repos), State(&s.workspaces), State(&config), State(&s.tokens))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PPrAbrir {
        repo: String,
        id: u64,
    }

    pub fn pr_abrir(ctx: &Contexto, p: PPrAbrir) -> Result<Value, Error> {
        let (s, config) = crate::ajustes::remoto(ctx, &p.repo, false)?;
        responder(s.bloquear(super::pr_abrir(crate::tauri::AppHandle, p.repo, p.id, State(&*s.repos), State(&s.workspaces), State(&config))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PPrAbrirFormulario {
        repo: String,
        origen: String,
        destino: String,
    }

    pub fn pr_abrir_formulario(ctx: &Contexto, p: PPrAbrirFormulario) -> Result<Value, Error> {
        let (s, config) = crate::ajustes::remoto(ctx, &p.repo, false)?;
        responder(s.bloquear(super::pr_abrir_formulario(crate::tauri::AppHandle, p.repo, p.origen, p.destino, State(&*s.repos), State(&s.workspaces), State(&config))))
    }
}
