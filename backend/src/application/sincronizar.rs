//! Lote H: casos de uso de sincronización con origin. Ver `adapters/git/remoto.rs`.

use super::clonar::azure_configurado;
use super::config_workspace::{ConfigWorkspace, Proveedor};
use super::credenciales::Tokens;
use super::proveedor::Cliente;
use crate::adapters::git::Git;
use crate::adapters::git::ramas::ORIGEN;
use crate::adapters::git::remoto::{self, EstadoSync};
use crate::error::Resultado;
use reqwest::Url;

const HOST_AZURE: &str = "dev.azure.com";

/// Agrega el PAT de Azure DevOps guardado en Argos cuando `origin` es un repo de la
/// organización configurada en el workspace. Sin token guardado, `git` sigue igual y
/// Git usa sus propias credenciales.
pub fn con_credencial(git: Git, config: &ConfigWorkspace, tokens: &Tokens) -> Resultado<Git> {
    if config.proveedor != Proveedor::Azure {
        return Ok(git);
    }
    let Some(url) = url_origin(&git) else {
        return Ok(git);
    };
    if !azure_configurado(&url, config.organizacion.trim()) {
        return Ok(git);
    }
    match Cliente::con_token(config, tokens) {
        Ok(cliente) => Ok(git.con_autorizacion(HOST_AZURE, cliente.autorizacion_git())),
        Err(error) if error.codigo() == "sin_token" => Ok(git),
        Err(error) => Err(error),
    }
}

fn url_origin(git: &Git) -> Option<Url> {
    let salida = git
        .ejecutar_sin_fallar(&["remote", "get-url", ORIGEN], None)
        .ok()?;
    if salida.codigo != 0 {
        return None;
    }
    Url::parse(salida.stdout.trim()).ok()
}

pub fn estado(git: &Git) -> Resultado<EstadoSync> {
    remoto::estado(git)
}

pub fn fetch(git: &Git) -> Resultado<EstadoSync> {
    remoto::fetch(git)?;
    remoto::estado(git)
}

/// Devuelve cuántos commits se trajeron y el estado nuevo.
pub fn pull(git: &Git) -> Resultado<(u32, EstadoSync)> {
    let traidos = remoto::pull(git)?;
    Ok((traidos, remoto::estado(git)?))
}

pub fn push(git: &Git) -> Resultado<EstadoSync> {
    remoto::push(git)?;
    remoto::estado(git)
}

pub fn publicar(git: &Git) -> Resultado<EstadoSync> {
    remoto::publicar(git)?;
    remoto::estado(git)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::git::pruebas::repo_temporal;
    use crate::application::credenciales::TokensEnMemoria;
    use std::sync::Arc;

    fn config_azure() -> ConfigWorkspace {
        let mut config = ConfigWorkspace::por_defecto("banrural");
        config.organizacion = "Mi-Org".into();
        config
    }

    fn tokens_con(clave: &str) -> Tokens {
        let tokens: Tokens = Arc::new(TokensEnMemoria::default());
        tokens.guardar(clave, "pat-de-prueba").unwrap();
        tokens
    }

    fn con_origin(url: &str) -> (tempfile::TempDir, Git) {
        let (t, git) = repo_temporal();
        git.ejecutar(&["remote", "add", "origin", url]).unwrap();
        (t, git)
    }

    #[test]
    fn agrega_el_token_si_origin_es_de_la_organizacion() {
        let (_t, git) = con_origin("https://Mi-Org@dev.azure.com/Mi-Org/proyecto/_git/repo");
        let git = con_credencial(git, &config_azure(), &tokens_con("azure:Mi-Org")).unwrap();
        assert!(git.tiene_autorizacion());
        let cabecera = git
            .ejecutar(&["config", "--get", "http.https://dev.azure.com/.extraheader"])
            .unwrap();
        assert!(cabecera.stdout.starts_with("Authorization: Basic "));
        assert!(!cabecera.stdout.contains("pat-de-prueba"));
    }

    #[test]
    fn no_agrega_nada_si_origin_es_de_otra_organizacion_u_otro_host() {
        for url in [
            "https://dev.azure.com/Otra-Org/proyecto/_git/repo",
            "https://github.com/Mi-Org/repo.git",
            "git@ssh.dev.azure.com:v3/Mi-Org/proyecto/repo",
        ] {
            let (_t, git) = con_origin(url);
            let git = con_credencial(git, &config_azure(), &tokens_con("azure:Mi-Org")).unwrap();
            assert!(!git.tiene_autorizacion(), "{url}");
        }
    }

    #[test]
    fn sin_token_o_sin_origin_deja_el_git_igual() {
        let (_t, git) = con_origin("https://dev.azure.com/Mi-Org/proyecto/_git/repo");
        let tokens: Tokens = Arc::new(TokensEnMemoria::default());
        assert!(
            !con_credencial(git, &config_azure(), &tokens)
                .unwrap()
                .tiene_autorizacion()
        );

        let (_t, git) = repo_temporal();
        assert!(
            !con_credencial(git, &config_azure(), &tokens_con("azure:Mi-Org"))
                .unwrap()
                .tiene_autorizacion()
        );
    }

    #[test]
    fn con_github_no_usa_el_token_de_azure() {
        let (_t, git) = con_origin("https://dev.azure.com/Mi-Org/proyecto/_git/repo");
        let mut config = config_azure();
        config.proveedor = Proveedor::Github;
        let git = con_credencial(git, &config, &tokens_con("azure:Mi-Org")).unwrap();
        assert!(!git.tiene_autorizacion());
    }
}
