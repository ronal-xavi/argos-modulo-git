//! Comandos del panel Cambios.
use crate::adapters::git::cambios::{self as git, Diff, Estado, Seleccion};
use crate::application::{
    cambios::{self, Commit, ValidacionCommit},
    config_workspace::AlmacenConfigWorkspace,
    repos::RegistroRepos,
    workspaces::RegistroWorkspaces,
};
use crate::error::{ArgosError, Resultado};
use serde::Serialize;
use crate::tauri::{State, WebviewWindow};

/// `cifras_de`: tras marcar archivos, las rutas cuyas cifras cambiaron; las
/// demás las reutiliza la interfaz. Sin ella (o con demasiadas), todas.
pub async fn git_estado(
    repo: String,
    cifras_de: Option<Vec<String>>,
    repos: State<'_, RegistroRepos>,
    espacios: State<'_, RegistroWorkspaces>,
) -> Resultado<Estado> {
    let solo = cifras_de.filter(|rutas| rutas.len() <= 500);
    git::estado_detallado(&cambios::git(&repos, &espacios, &repo)?, solo.as_deref())
}

/// Diff del archivo frente a `HEAD` (selección en memoria: no cambia al marcar).
pub async fn git_diff(
    repo: String,
    ruta: String,
    repos: State<'_, RegistroRepos>,
    espacios: State<'_, RegistroWorkspaces>,
) -> Resultado<Diff> {
    git::diff_trabajo(&cambios::git(&repos, &espacios, &repo)?, &ruta)
}

pub async fn git_validar_commit(
    repo: String,
    mensaje: String,
    repos: State<'_, RegistroRepos>,
    espacios: State<'_, RegistroWorkspaces>,
    almacen: State<'_, AlmacenConfigWorkspace>,
) -> Resultado<ValidacionCommit> {
    cambios::validar(
        &cambios::git(&repos, &espacios, &repo)?,
        &cambios::configurar(&repos, &espacios, &almacen, &repo)?,
        &mensaje,
    )
}

#[derive(Clone, Serialize)]
struct HookRechazado<'a> {
    repo: &'a str,
    archivos_modificados: bool,
}

/// Un trozo de la salida de los hooks, tal como llega (puede ser media línea).
#[derive(Clone, Serialize)]
struct SalidaCommit<'a> {
    repo: &'a str,
    texto: &'a str,
}

// Tauri entrega cada argumento y cada estado por separado.
#[allow(clippy::too_many_arguments)]
pub async fn git_commit(
    repo: String,
    mensaje: String,
    descripcion: String,
    seleccion: Seleccion,
    repos: State<'_, RegistroRepos>,
    espacios: State<'_, RegistroWorkspaces>,
    almacen: State<'_, AlmacenConfigWorkspace>,
    ventana: WebviewWindow,
) -> Resultado<Commit> {
    let git = cambios::git(&repos, &espacios, &repo)?;
    let config = cambios::configurar(&repos, &espacios, &almacen, &repo)?;
    // Los hooks pueden tardar minutos: fuera de los hilos de los demás comandos.
    crate::tauri::async_runtime::spawn_blocking(move || {
        cambios::commit_con_seleccion(
            &git,
            &config,
            &mensaje,
            &descripcion,
            &seleccion,
            |archivos_modificados| {
                let _ = ventana.emit_to(
                    ventana.label(),
                    "git-hook-rechazado",
                    HookRechazado {
                        repo: &repo,
                        archivos_modificados,
                    },
                );
            },
            |texto| {
                let _ = ventana.emit_to(
                    ventana.label(),
                    "git-commit-salida",
                    SalidaCommit { repo: &repo, texto },
                );
            },
        )
    })
    .await
    .map_err(|_| ArgosError::Io("el commit se interrumpió".into()))?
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
    pub struct PGitEstado {
        repo: String,
        cifras_de: Option<Vec<String>>,
    }

    pub fn git_estado(ctx: &Contexto, p: PGitEstado) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(s.bloquear(super::git_estado(p.repo, p.cifras_de, State(&*s.repos), State(&s.workspaces))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitDiff {
        repo: String,
        ruta: String,
    }

    pub fn git_diff(ctx: &Contexto, p: PGitDiff) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(s.bloquear(super::git_diff(p.repo, p.ruta, State(&*s.repos), State(&s.workspaces))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitValidarCommit {
        repo: String,
        mensaje: String,
    }

    pub fn git_validar_commit(ctx: &Contexto, p: PGitValidarCommit) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(s.bloquear(super::git_validar_commit(p.repo, p.mensaje, State(&*s.repos), State(&s.workspaces), State(s.configs))))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitCommit {
        repo: String,
        mensaje: String,
        descripcion: String,
        seleccion: Seleccion,
    }

    pub fn git_commit(ctx: &Contexto, p: PGitCommit) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, false, false)?;
        responder(s.bloquear(super::git_commit(p.repo, p.mensaje, p.descripcion, p.seleccion, State(&*s.repos), State(&s.workspaces), State(s.configs), crate::tauri::WebviewWindow { emisor: ctx.emisor() })))
    }
}
