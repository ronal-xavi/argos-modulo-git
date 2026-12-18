use crate::adapters::git::Git;
use crate::application::config_workspace::{AlmacenConfigWorkspace, ConfigWorkspace};
use crate::application::credenciales::Tokens;
use crate::application::proveedor::{self, Cliente, Remoto};
use crate::application::repos::RegistroRepos;
use crate::application::workspaces::RegistroWorkspaces;
use crate::error::{ArgosError, Resultado};
use reqwest::Url;
use crate::tauri::{AppHandle, State};
use crate::tauri::OpenerExt;

pub async fn proveedor_probar(
    workspace: String,
    workspaces: State<'_, RegistroWorkspaces>,
    configs: State<'_, AlmacenConfigWorkspace>,
    tokens: State<'_, Tokens>,
) -> Resultado<()> {
    let config = configs.obtener(&workspaces.obtener(&workspace)?);
    proveedor::probar(&config, &tokens).await
}

pub(super) fn contexto_git(
    repo: &str,
    repos: &RegistroRepos,
    workspaces: &RegistroWorkspaces,
    configs: &AlmacenConfigWorkspace,
) -> Resultado<(Git, ConfigWorkspace)> {
    let registrado = repos.obtener(repo)?;
    let config = configs.obtener(&workspaces.obtener(&registrado.workspace)?);
    Ok((repos.git(repo)?, config))
}

pub(super) async fn en_hilo<T: Send + 'static>(
    accion: impl FnOnce() -> Resultado<T> + Send + 'static,
) -> Resultado<T> {
    crate::tauri::async_runtime::spawn_blocking(accion)
        .await
        .map_err(|_| ArgosError::Dominio {
            codigo: "proveedor_error",
            mensaje: "No se pudo completar la operación local.".into(),
        })?
}

pub(super) async fn cliente_repo(
    repo: &str,
    repos: &RegistroRepos,
    workspaces: &RegistroWorkspaces,
    configs: &AlmacenConfigWorkspace,
    tokens: &Tokens,
) -> Resultado<(Cliente, Remoto)> {
    let (git, config) = contexto_git(repo, repos, workspaces, configs)?;
    en_hilo({
        let tokens = tokens.clone();
        move || {
            let remoto = Remoto::de_git(&git, config.proveedor)?;
            let cliente = Cliente::para_repo(&config, &tokens, &remoto)?;
            Ok((cliente, remoto))
        }
    })
    .await
}

pub(super) fn abrir(app: &AppHandle, url: Url) -> Resultado<()> {
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| ArgosError::Dominio {
            codigo: "proveedor_error",
            mensaje: "No se pudo abrir el navegador.".into(),
        })
}
