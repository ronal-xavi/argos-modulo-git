//! Lote I: comandos de stash y descartar cambios. Delgados: resuelven el repo
//! por su identificador y delegan en `application/stash.rs`.

use crate::application::repos::RegistroRepos;
use crate::application::stash::{self, DiffStash, ResultadoDescarte, Stash};
use crate::error::Resultado;
use crate::tauri::State;

pub async fn git_stash_listar(
    registro: State<'_, RegistroRepos>,
    repo: String,
) -> Resultado<Vec<Stash>> {
    stash::listar(&registro.git(&repo)?)
}

pub async fn git_stash_diff(
    registro: State<'_, RegistroRepos>,
    repo: String,
    indice: usize,
    ruta: String,
) -> Resultado<DiffStash> {
    stash::diff(&registro.git(&repo)?, indice, &ruta)
}

pub async fn git_stash_guardar(
    registro: State<'_, RegistroRepos>,
    repo: String,
    nombre: String,
    incluir_no_seguidos: bool,
    rutas: Option<Vec<String>>,
) -> Resultado<()> {
    stash::guardar_seleccion(
        &registro.git(&repo)?,
        &nombre,
        incluir_no_seguidos,
        &rutas.unwrap_or_default(),
    )
}

pub async fn git_stash_recuperar(
    registro: State<'_, RegistroRepos>,
    repo: String,
    indice: usize,
    mantener: bool,
    reemplazar: bool,
    rutas: Option<Vec<String>>,
) -> Resultado<()> {
    let git = registro.git(&repo)?;
    match rutas {
        Some(rutas) => stash::recuperar_archivos(&git, indice, &rutas, mantener, reemplazar),
        None => stash::recuperar(&git, indice, mantener, reemplazar),
    }
}

pub async fn git_stash_renombrar(
    registro: State<'_, RegistroRepos>,
    repo: String,
    indice: usize,
    nombre: String,
) -> Resultado<()> {
    stash::renombrar(&registro.git(&repo)?, indice, &nombre)
}

pub async fn git_stash_eliminar(
    registro: State<'_, RegistroRepos>,
    repo: String,
    indice: usize,
) -> Resultado<()> {
    stash::eliminar(&registro.git(&repo)?, indice)
}

pub async fn git_descartar(
    registro: State<'_, RegistroRepos>,
    repo: String,
    rutas: Vec<String>,
) -> Resultado<ResultadoDescarte> {
    stash::descartar(&registro.git(&repo)?, &rutas)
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
    pub struct PGitStashListar {
        repo: String,
    }

    pub fn git_stash_listar(ctx: &Contexto, p: PGitStashListar) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(s.bloquear(super::git_stash_listar(State(&*s.repos), p.repo)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitStashDiff {
        repo: String,
        indice: usize,
        ruta: String,
    }

    pub fn git_stash_diff(ctx: &Contexto, p: PGitStashDiff) -> Result<Value, Error> {
        let s = Servicios::de(ctx, false, false, false)?;
        responder(s.bloquear(super::git_stash_diff(State(&*s.repos), p.repo, p.indice, p.ruta)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitStashGuardar {
        repo: String,
        nombre: String,
        incluir_no_seguidos: bool,
        rutas: Option<Vec<String>>,
    }

    pub fn git_stash_guardar(ctx: &Contexto, p: PGitStashGuardar) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, false, false)?;
        responder(s.bloquear(super::git_stash_guardar(State(&*s.repos), p.repo, p.nombre, p.incluir_no_seguidos, p.rutas)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitStashRecuperar {
        repo: String,
        indice: usize,
        mantener: bool,
        reemplazar: bool,
        rutas: Option<Vec<String>>,
    }

    pub fn git_stash_recuperar(ctx: &Contexto, p: PGitStashRecuperar) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, false, false)?;
        responder(s.bloquear(super::git_stash_recuperar(State(&*s.repos), p.repo, p.indice, p.mantener, p.reemplazar, p.rutas)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitStashRenombrar {
        repo: String,
        indice: usize,
        nombre: String,
    }

    pub fn git_stash_renombrar(ctx: &Contexto, p: PGitStashRenombrar) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, false, false)?;
        responder(s.bloquear(super::git_stash_renombrar(State(&*s.repos), p.repo, p.indice, p.nombre)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitStashEliminar {
        repo: String,
        indice: usize,
    }

    pub fn git_stash_eliminar(ctx: &Contexto, p: PGitStashEliminar) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, false, false)?;
        responder(s.bloquear(super::git_stash_eliminar(State(&*s.repos), p.repo, p.indice)))
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PGitDescartar {
        repo: String,
        rutas: Vec<String>,
    }

    pub fn git_descartar(ctx: &Contexto, p: PGitDescartar) -> Result<Value, Error> {
        let s = Servicios::de(ctx, true, false, false)?;
        responder(s.bloquear(super::git_descartar(State(&*s.repos), p.repo, p.rutas)))
    }
}
