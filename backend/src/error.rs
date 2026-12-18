use serde::{Serialize, Serializer};
use std::path::PathBuf;

/// Error de aplicación que viaja hasta la interfaz como `{ codigo, mensaje }`.
/// El `mensaje` está pensado para mostrarse al usuario; nunca incluye contenido
/// de archivos ni datos sensibles.
#[derive(Debug, thiserror::Error)]
pub enum ArgosError {
    #[error("La ruta no es válida: {0}")]
    RutaInvalida(String),

    #[error("La ruta queda fuera del workspace")]
    FueraDelWorkspace,

    #[error("No existe: {}", .0.display())]
    NoEncontrado(PathBuf),

    #[error("«{0}» está protegido: Argos no lee su contenido")]
    Protegido(String),

    #[error("No hay un workspace registrado con el identificador «{0}»")]
    WorkspaceDesconocido(String),

    #[error("El archivo pesa {tamano} bytes y el límite para abrirlo es {limite}")]
    DemasiadoGrande { tamano: u64, limite: u64 },

    #[error("No es un archivo de texto")]
    NoEsTexto,

    #[error("Se esperaba una carpeta")]
    NoEsCarpeta,

    #[error("Se esperaba un archivo")]
    NoEsArchivo,

    #[error("Git no está instalado o no se encuentra en el PATH")]
    GitNoInstalado,

    #[error("«{0}» no es un repositorio de Git")]
    NoEsRepo(String),

    #[error("No hay un repositorio registrado con el identificador «{0}»")]
    RepoDesconocido(String),

    #[error("Git tardó más de {0} segundos y se canceló")]
    GitTiempoAgotado(u64),

    /// Git terminó con error. `mensaje` es su salida de error, sin credenciales.
    #[error("Git falló: {mensaje}")]
    GitFallo { codigo: i32, mensaje: String },

    /// Error propio de un lote (por ejemplo `conflicto` o `rama_protegida`).
    /// Permite usar un código nuevo sin editar este archivo: `codigo` debe ser
    /// una constante en minúsculas con guiones bajos y `mensaje` apto para el usuario.
    #[error("{mensaje}")]
    Dominio {
        codigo: &'static str,
        mensaje: String,
    },

    /// Error que devuelve el backend de un módulo, con su propio código.
    #[error("{mensaje}")]
    Modulo { codigo: String, mensaje: String },

    #[error("Error de disco: {0}")]
    Io(String),
}

impl ArgosError {
    pub fn codigo(&self) -> &'static str {
        match self {
            Self::RutaInvalida(_) => "ruta_invalida",
            Self::FueraDelWorkspace => "fuera_del_workspace",
            Self::NoEncontrado(_) => "no_encontrado",
            Self::Protegido(_) => "protegido",
            Self::WorkspaceDesconocido(_) => "workspace_desconocido",
            Self::DemasiadoGrande { .. } => "demasiado_grande",
            Self::NoEsTexto => "no_es_texto",
            Self::NoEsCarpeta => "no_es_carpeta",
            Self::NoEsArchivo => "no_es_archivo",
            Self::GitNoInstalado => "git_no_instalado",
            Self::NoEsRepo(_) => "no_es_repo",
            Self::RepoDesconocido(_) => "repo_desconocido",
            Self::GitTiempoAgotado(_) => "git_tiempo_agotado",
            Self::GitFallo { .. } => "git_fallo",
            Self::Dominio { codigo, .. } => codigo,
            Self::Modulo { .. } => "modulo",
            Self::Io(_) => "io",
        }
    }
}

impl From<std::io::Error> for ArgosError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.kind().to_string())
    }
}

impl Serialize for ArgosError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut s = serializer.serialize_struct("ArgosError", 2)?;
        let codigo = match self {
            Self::Modulo { codigo, .. } => codigo.as_str(),
            otro => otro.codigo(),
        };
        s.serialize_field("codigo", codigo)?;
        s.serialize_field("mensaje", &self.to_string())?;
        s.end()
    }
}

pub type Resultado<T> = Result<T, ArgosError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_serializa_con_codigo_y_mensaje() {
        let json = serde_json::to_value(ArgosError::Protegido(".env.sonar".into())).unwrap();
        assert_eq!(json["codigo"], "protegido");
        assert_eq!(
            json["mensaje"],
            "«.env.sonar» está protegido: Argos no lee su contenido"
        );
    }

    #[test]
    fn el_error_de_disco_no_expone_la_ruta() {
        let io = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "/Users/x/secreto");
        let error: ArgosError = io.into();
        assert_eq!(error.codigo(), "io");
        assert!(!error.to_string().contains("secreto"));
    }
}
