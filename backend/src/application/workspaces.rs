//! El módulo solo conoce el workspace activo que le pasa Core en cada petición.

use crate::domain::workspace::Workspace;
use crate::error::{ArgosError, Resultado};

pub struct RegistroWorkspaces {
    activo: Workspace,
}

impl RegistroWorkspaces {
    pub fn de(activo: Workspace) -> Self {
        Self { activo }
    }

    /// Solo el activo: un repo o un workspace de otro es desconocido para este módulo.
    pub fn obtener(&self, id: &str) -> Resultado<Workspace> {
        if id == self.activo.id {
            Ok(self.activo.clone())
        } else {
            Err(ArgosError::WorkspaceDesconocido(id.to_owned()))
        }
    }

    pub fn listar(&self) -> Vec<Workspace> {
        vec![self.activo.clone()]
    }
}
