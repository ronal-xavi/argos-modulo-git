//! Puente de clonación. Solo acepta destinos elegidos con el selector nativo.

use crate::application::clonar::{self, Elemento, EstadoClon, Proyectos, Solicitud};
use crate::application::config_workspace::AlmacenConfigWorkspace;
use crate::application::credenciales::Tokens;
use crate::application::repos::RegistroRepos;
use crate::application::workspaces::RegistroWorkspaces;
use crate::error::{ArgosError, Resultado};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use crate::tauri::State;

#[derive(Default)]
pub struct DestinosClon(Mutex<HashMap<String, PathBuf>>);

pub async fn clon_proyectos(
    workspace: String,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
) -> Resultado<Proyectos> {
    let config = configs.obtener(&workspaces.obtener(&workspace)?);
    clonar::proyectos(config, &tokens).await
}

pub async fn clon_repos(
    workspace: String,
    proyecto: String,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
) -> Resultado<Vec<Elemento>> {
    let config = configs.obtener(&workspaces.obtener(&workspace)?);
    clonar::repos(config, &tokens, &proyecto).await
}

pub async fn clon_destino(
    workspace: String,
    workspaces: State<'_, RegistroWorkspaces>,
    destinos: State<'_, DestinosClon>,
) -> Resultado<Option<PathBuf>> {
    let ws = workspaces.obtener(&workspace)?;
    let raiz = ws.raiz.clone();
    let Some(carpeta) = super::proveedor::en_hilo(move || {
        crate::dialogo::elegir_carpeta("Elegir carpeta de destino", &raiz)
    })
    .await?
    else {
        return Ok(None);
    };
    let ruta = carpeta.canonicalize()?;
    if !ruta.is_dir() {
        return Err(ArgosError::NoEsCarpeta);
    }
    destinos
        .inner()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(workspace, ruta.clone());
    Ok(Some(ruta))
}

pub async fn clon_ejecutar(
    workspace: String,
    secreto: Solicitud,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
    destinos: State<'_, DestinosClon>,
    repos: std::sync::Arc<RegistroRepos>,
) -> Resultado<Vec<EstadoClon>> {
    let ws = workspaces.obtener(&workspace)?;
    let destino = destinos
        .inner()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&workspace)
        .cloned()
        .ok_or_else(|| ArgosError::RutaInvalida("Elige la carpeta de destino.".into()))?;
    let (origenes, auth) = clonar::preparar(secreto, &configs.obtener(&ws), &tokens).await?;
    super::proveedor::en_hilo(move || {
        clonar::clonar(&ws, &repos, &destino, origenes, auth.as_deref())
    })
    .await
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
    pub struct PClonProyectos {
        workspace: String,
    }

    pub fn clon_proyectos(ctx: &Contexto, p: PClonProyectos) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, true, false)?;
        responder(s.bloquear(super::clon_proyectos(p.workspace, State(&s.workspaces), State(s.configs), State(&s.tokens))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PClonRepos {
        workspace: String,
        proyecto: String,
    }

    pub fn clon_repos(ctx: &Contexto, p: PClonRepos) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, true, false)?;
        responder(s.bloquear(super::clon_repos(p.workspace, p.proyecto, State(&s.workspaces), State(s.configs), State(&s.tokens))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PClonDestino {
        workspace: String,
    }

    pub fn clon_destino(ctx: &Contexto, p: PClonDestino) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(s.bloquear(super::clon_destino(p.workspace, State(&s.workspaces), State(crate::sidecar::destinos()))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PClonEjecutar {
        workspace: String,
        secreto: Solicitud,
    }

    pub fn clon_ejecutar(ctx: &Contexto, p: PClonEjecutar) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, true, true)?;
        responder(s.bloquear(super::clon_ejecutar(p.workspace, p.secreto, State(&s.workspaces), State(s.configs), State(&s.tokens), State(crate::sidecar::destinos()), s.repos.clone())))
    }
}
