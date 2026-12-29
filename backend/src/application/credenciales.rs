//! Tokens del proveedor (Azure DevOps o GitHub). Los guarda Core: el módulo pide a Core el
//! del workspace activo con `argos/secreto.leer` antes de cada operación que lo necesita.

use crate::error::{ArgosError, Resultado};
#[cfg(test)]
use std::collections::HashMap;
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;

pub trait AlmacenTokens: Send + Sync {
    /// `clave` identifica proveedor y cuenta, por ejemplo `azure:mi-organizacion`.
    fn leer(&self, clave: &str) -> Resultado<Option<String>>;
    fn guardar(&self, clave: &str, token: &str) -> Resultado<()>;
    fn borrar(&self, clave: &str) -> Resultado<()>;

    /// Si hay token para `clave`. Por defecto lo lee; el [`Llavero`] responde
    /// sin leerlo, para que macOS no pida permiso solo por abrir Configuración.
    fn existe(&self, clave: &str) -> Resultado<bool> {
        Ok(self.leer(clave)?.is_some())
    }
}

/// Tipo con el que se registra y se pide en los comandos:
/// `tokens: State<'_, Tokens>`.
pub type Tokens = Arc<dyn AlmacenTokens>;

/// Almacén en memoria: para pruebas (nunca toca el Llavero real).
#[cfg(test)]
#[derive(Default)]
pub struct TokensEnMemoria {
    datos: Mutex<HashMap<String, String>>,
}

#[cfg(test)]
impl AlmacenTokens for TokensEnMemoria {
    fn leer(&self, clave: &str) -> Resultado<Option<String>> {
        Ok(self
            .datos
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(clave)
            .cloned())
    }

    fn guardar(&self, clave: &str, token: &str) -> Resultado<()> {
        self.datos
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(clave.into(), token.into());
        Ok(())
    }

    fn borrar(&self, clave: &str) -> Resultado<()> {
        self.datos
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(clave);
        Ok(())
    }
}

/// El token del workspace activo, leído de Core para esta petición. Guardarlo o borrarlo se
/// hace desde Configuración de Git mediante el SDK.
pub struct TokensFijos {
    clave: String,
    valor: Option<String>,
}

impl TokensFijos {
    pub fn new(clave: String, valor: Option<String>) -> Self {
        Self { clave, valor }
    }
}

impl AlmacenTokens for TokensFijos {
    fn leer(&self, clave: &str) -> Resultado<Option<String>> {
        Ok((clave == self.clave).then(|| self.valor.clone()).flatten())
    }

    fn guardar(&self, _clave: &str, _token: &str) -> Resultado<()> {
        Err(solo_lectura())
    }

    fn borrar(&self, _clave: &str) -> Resultado<()> {
        Err(solo_lectura())
    }
}

fn solo_lectura() -> ArgosError {
    ArgosError::Dominio {
        codigo: "credencial",
        mensaje: "Guarda los tokens en Configuración de Git.".into(),
    }
}
