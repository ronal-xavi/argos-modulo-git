//! Comandos de repositorios (lote F, F-06). Reciben el workspace o el repo por
//! identificador; la única ruta libre es la que el usuario escribe o elige en el
//! selector del sistema. Dentro del workspace se valida contra su raíz; fuera,
//! debe ser la raíz de un repositorio y queda como externo (RC-13).

use crate::application::repos::RegistroRepos;
use crate::application::workspaces::RegistroWorkspaces;
use crate::domain::repo::Repo;
use crate::error::Resultado;
use std::path::PathBuf;
use crate::tauri::State;

pub fn repos_listar(
    workspaces: State<'_, RegistroWorkspaces>,
    repos: State<'_, RegistroRepos>,
    workspace: String,
) -> Resultado<Vec<Repo>> {
    let ws = workspaces.obtener(&workspace)?;
    Ok(repos.listar(&ws.id))
}

/// Busca repositorios en el workspace, agrega los nuevos y devuelve la lista completa.
pub async fn repos_detectar(
    workspaces: State<'_, RegistroWorkspaces>,
    repos: State<'_, RegistroRepos>,
    workspace: String,
) -> Resultado<Vec<Repo>> {
    repos.detectar(&workspaces.obtener(&workspace)?)
}

/// Agrega un repositorio, del workspace o de otra ubicación. Sin `ruta`, abre el
/// selector de carpetas del sistema; devuelve `None` si el usuario lo cancela.
pub async fn repos_agregar(
    workspaces: State<'_, RegistroWorkspaces>,
    repos: State<'_, RegistroRepos>,
    workspace: String,
    ruta: Option<String>,
) -> Resultado<Option<Repo>> {
    let ws = workspaces.obtener(&workspace)?;
    let carpeta = match ruta {
        Some(r) => PathBuf::from(r),
        None => match crate::dialogo::elegir_carpeta("Agregar repositorio", &ws.raiz)? {
            Some(elegida) => elegida,
            None => return Ok(None),
        },
    };
    repos.agregar(&ws, &carpeta).map(Some)
}

/// Saca el repositorio de la lista. No borra nada del disco.
pub fn repos_quitar(repos: State<'_, RegistroRepos>, repo: String) -> Resultado<()> {
    repos.quitar(&repo)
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
    pub struct PReposListar {
        workspace: String,
    }

    pub fn repos_listar(ctx: &Contexto, p: PReposListar) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(super::repos_listar(State(&s.workspaces), State(&*s.repos), p.workspace))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PReposDetectar {
        workspace: String,
    }

    pub fn repos_detectar(ctx: &Contexto, p: PReposDetectar) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, true)?;
        responder(s.bloquear(super::repos_detectar(State(&s.workspaces), State(&*s.repos), p.workspace)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PReposAgregar {
        workspace: String,
        ruta: Option<String>,
    }

    pub fn repos_agregar(ctx: &Contexto, p: PReposAgregar) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, true)?;
        responder(s.bloquear(super::repos_agregar(State(&s.workspaces), State(&*s.repos), p.workspace, p.ruta)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PReposQuitar {
        repo: String,
    }

    pub fn repos_quitar(ctx: &Contexto, p: PReposQuitar) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, true)?;
        responder(super::repos_quitar(State(&*s.repos), p.repo))
    }
}
