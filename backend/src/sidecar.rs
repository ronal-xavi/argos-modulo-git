//! Lo que comparte cada método del sidecar: el workspace activo, los servicios de Repos
//! resueltos para esa petición y la conversión de errores al protocolo.

use crate::application::config_workspace::{self, AlmacenConfigWorkspace};
use crate::application::credenciales::{Tokens, TokensFijos};
use crate::application::repos::RegistroRepos;
use crate::application::workspaces::RegistroWorkspaces;
use crate::commands::clonar::DestinosClon;
use crate::domain::workspace::Workspace;
use crate::error::ArgosError;
use argos_sidecar::{Contexto, Error};
use serde::Serialize;
use serde_json::Value;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

const LEER: &str = "workspace.read";
const ESCRIBIR: &str = "workspace.write";
const SECRETOS: &str = "secrets";

/// Un solo runtime para las llamadas asíncronas (HTTP de Azure y GitHub, hilos de Git).
fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap_or_else(|e| panic!("no se pudo crear el runtime: {e}"))
    })
}

fn configs(ctx: &Contexto) -> &'static AlmacenConfigWorkspace {
    static ALMACEN: OnceLock<AlmacenConfigWorkspace> = OnceLock::new();
    ALMACEN.get_or_init(|| config_workspace::crear_almacen(Some(ctx.datos())))
}

pub fn destinos() -> &'static DestinosClon {
    static DESTINOS: OnceLock<DestinosClon> = OnceLock::new();
    DESTINOS.get_or_init(DestinosClon::default)
}

/// Las peticiones que cambian la lista de repos no se pisan entre sí.
fn turno() -> MutexGuard<'static, ()> {
    static TURNO: Mutex<()> = Mutex::new(());
    TURNO.lock().unwrap_or_else(|p| p.into_inner())
}

pub struct Servicios {
    pub repos: Arc<RegistroRepos>,
    pub workspaces: RegistroWorkspaces,
    pub configs: &'static AlmacenConfigWorkspace,
    pub tokens: Tokens,
    _turno: Option<MutexGuard<'static, ()>>,
}

impl Servicios {
    /// Exige el workspace activo y los permisos; con `tokens`, pide a Core el del proveedor.
    /// Con `lista`, la petición cambia la lista de repos y espera su turno.
    pub fn de(ctx: &Contexto, escribir: bool, tokens: bool, lista: bool) -> Result<Self, Error> {
        let ws = ctx.exigir_workspace()?;
        ctx.exigir(LEER)?;
        if escribir {
            ctx.exigir(ESCRIBIR).map_err(|_| {
                Error::new(
                    "permiso_denegado",
                    "Git necesita permiso de escritura en este workspace. Concédelo en los ajustes del módulo.",
                )
            })?;
        }
        let ws = Workspace {
            id: ws.id.clone(),
            nombre: ws.nombre.clone(),
            raiz: ws.ruta.clone(),
        };
        let configs = configs(ctx);
        let tokens: Tokens = if tokens {
            ctx.exigir(SECRETOS)?;
            let clave = config_workspace::clave_token(&configs.obtener(&ws));
            let valor = ctx.secreto(&clave)?;
            Arc::new(TokensFijos::new(clave, valor))
        } else {
            Arc::new(TokensFijos::new(String::new(), None))
        };
        let turno = lista.then(turno);
        let repos = RegistroRepos::cargar(
            Some(ctx.datos().join("repos.json")),
            std::slice::from_ref(&ws),
        );
        Ok(Self {
            repos: Arc::new(repos),
            workspaces: RegistroWorkspaces::de(ws),
            configs,
            tokens,
            _turno: turno,
        })
    }

    pub fn bloquear<F: Future>(&self, f: F) -> F::Output {
        runtime().block_on(f)
    }
}

pub fn convertir(error: ArgosError) -> Error {
    let codigo = match &error {
        ArgosError::Modulo { codigo, .. } => codigo.clone(),
        otro => otro.codigo().to_owned(),
    };
    Error::new(codigo, error.to_string())
}

pub fn responder<T: Serialize>(r: Result<T, ArgosError>) -> Result<Value, Error> {
    let valor = r.map_err(convertir)?;
    serde_json::to_value(valor).map_err(|e| Error::new("respuesta", e.to_string()))
}
