//! Catálogo de Azure y clonación de repositorios en una carpeta elegida.

use super::config_workspace::{ConfigWorkspace, Proveedor};
use super::credenciales::Tokens;
use super::operaciones::validar_nombre;
use super::proveedor::Cliente;
use super::repos::RegistroRepos;
use crate::adapters::git::{Git, TIEMPO_RED};
use crate::domain::workspace::Workspace;
use crate::error::{ArgosError, Resultado};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[derive(Deserialize, Serialize)]
pub struct Elemento {
    pub id: String,
    pub name: String,
    #[serde(rename = "remoteUrl", default, skip_serializing)]
    remote_url: Option<String>,
}

#[derive(Deserialize)]
struct Lista {
    value: Vec<Elemento>,
}

#[derive(Serialize)]
pub struct Proyectos {
    organizacion: String,
    preferido: String,
    proyectos: Vec<Elemento>,
}

#[derive(Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum Solicitud {
    Azure {
        proyecto: String,
        repos: Vec<String>,
    },
    Url {
        url: String,
    },
}

#[derive(Serialize)]
pub struct EstadoClon {
    nombre: String,
    error: Option<String>,
}

fn error(mensaje: &str) -> ArgosError {
    ArgosError::Dominio {
        codigo: "clon_error",
        mensaje: mensaje.into(),
    }
}

fn cliente_azure(config: &ConfigWorkspace, tokens: &Tokens) -> Resultado<Cliente> {
    if config.proveedor != Proveedor::Azure || config.organizacion.trim().is_empty() {
        return Err(error(
            "Configura Azure DevOps en Repos para consultar sus repositorios.",
        ));
    }
    Cliente::con_token(config, tokens)
}

pub async fn proyectos(config: ConfigWorkspace, tokens: &Tokens) -> Resultado<Proyectos> {
    let cliente = cliente_azure(&config, tokens)?;
    let organizacion = config.organizacion.trim();
    let mut proyectos = Vec::new();
    let mut continuacion = None::<String>;
    let mut vistos = HashSet::new();
    loop {
        let mut consulta = vec![("$top", "100")];
        if let Some(token) = &continuacion {
            consulta.push(("continuationToken", token));
        }
        let peticion =
            cliente.solicitar_con_consulta(&[organizacion, "_apis", "projects"], &consulta)?;
        let (respuesta, cabeceras) = cliente.json_con_cabeceras(peticion).await?;
        proyectos.extend(elementos(respuesta)?);
        continuacion = cabeceras
            .get("x-ms-continuationtoken")
            .and_then(|valor| valor.to_str().ok())
            .filter(|valor| !valor.is_empty())
            .map(str::to_owned);
        let Some(token) = &continuacion else { break };
        if !vistos.insert(token.clone()) {
            return Err(error("Azure DevOps repitió una página de proyectos."));
        }
    }
    Ok(Proyectos {
        organizacion: organizacion.into(),
        preferido: config.proyecto,
        proyectos,
    })
}

fn elementos(valor: serde_json::Value) -> Resultado<Vec<Elemento>> {
    serde_json::from_value::<Lista>(valor)
        .map(|lista| lista.value)
        .map_err(|_| error("Azure DevOps devolvió un catálogo con formato inesperado."))
}

async fn catalogo(cliente: &Cliente, org: &str, proyecto: &str) -> Resultado<Vec<Elemento>> {
    elementos(
        cliente
            .get(&[org, proyecto, "_apis", "git", "repositories"], &[])
            .await?,
    )
}

pub async fn repos(
    config: ConfigWorkspace,
    tokens: &Tokens,
    proyecto: &str,
) -> Resultado<Vec<Elemento>> {
    let cliente = cliente_azure(&config, tokens)?;
    catalogo(&cliente, config.organizacion.trim(), proyecto).await
}

pub struct OrigenClon {
    nombre: String,
    url: Url,
}

pub async fn preparar(
    solicitud: Solicitud,
    config: &ConfigWorkspace,
    tokens: &Tokens,
) -> Resultado<(Vec<OrigenClon>, Option<String>)> {
    match solicitud {
        Solicitud::Url { url } => {
            let origen = origen_url(&url)?;
            let auth = if config.proveedor == Proveedor::Azure
                && azure_configurado(&origen.url, config.organizacion.trim())
            {
                match cliente_azure(config, tokens) {
                    Ok(cliente) => Some(cliente.autorizacion_git()),
                    Err(error) if error.codigo() == "sin_token" => None,
                    Err(error) => return Err(error),
                }
            } else {
                None
            };
            Ok((vec![origen], auth))
        }
        Solicitud::Azure { proyecto, repos } => {
            if repos.is_empty() {
                return Err(error("Selecciona al menos un repositorio."));
            }
            let cliente = cliente_azure(config, tokens)?;
            let org = config.organizacion.trim();
            let catalogo = catalogo(&cliente, org, &proyecto).await?;
            let mut origenes = Vec::new();
            let mut seleccionados = HashSet::new();
            for id in repos {
                if !seleccionados.insert(id.clone()) {
                    continue;
                }
                let repo = catalogo
                    .iter()
                    .find(|repo| repo.id == id)
                    .ok_or_else(|| error("Un repositorio seleccionado ya no está disponible."))?;
                validar_nombre(&repo.name)?;
                let url = repo
                    .remote_url
                    .as_deref()
                    .ok_or_else(|| error("Azure DevOps no devolvió la URL del repositorio."))?;
                let mut origen = origen_url(url)?;
                if !azure_configurado(&origen.url, org) {
                    return Err(error(
                        "Azure DevOps devolvió una URL fuera de la organización configurada.",
                    ));
                }
                origen.nombre.clone_from(&repo.name);
                origenes.push(origen);
            }
            Ok((origenes, Some(cliente.autorizacion_git())))
        }
    }
}

pub(super) fn azure_configurado(url: &Url, org: &str) -> bool {
    !org.is_empty()
        && url.scheme() == "https"
        && url.host_str() == Some("dev.azure.com")
        && url.port().is_none()
        && url
            .path_segments()
            .and_then(|mut segmentos| segmentos.next())
            .is_some_and(|segmento| segmento.eq_ignore_ascii_case(org))
}

fn origen_url(entrada: &str) -> Resultado<OrigenClon> {
    let entrada = entrada.trim();
    let invalido = || error("Indica una URL Git HTTPS o SSH sin contraseña ni parámetros.");
    if entrada.chars().any(char::is_control) || entrada.starts_with('-') {
        return Err(invalido());
    }
    let url = if !entrada.contains("://") {
        let (host, ruta) = entrada.split_once(':').ok_or_else(invalido)?;
        if !host.contains('@') || host.contains(['/', '\\']) || ruta.starts_with('/') {
            return Err(invalido());
        }
        Url::parse(&format!("ssh://{host}/{ruta}"))
    } else {
        Url::parse(entrada)
    };
    let mut url = url.map_err(|_| invalido())?;
    if !matches!(url.scheme(), "https" | "ssh")
        || url.host_str().is_none()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.password().is_some()
    {
        return Err(invalido());
    }
    if url.scheme() == "https" && !url.username().is_empty() {
        let org = url
            .path_segments()
            .and_then(|mut partes| partes.next())
            .unwrap_or_default();
        if !azure_configurado(&url, org) || !url.username().eq_ignore_ascii_case(org) {
            return Err(invalido());
        }
        url.set_username("").map_err(|_| invalido())?;
    }
    let nombre = url
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    let nombre = decodificar(nombre)?;
    let nombre = nombre.strip_suffix(".git").unwrap_or(&nombre);
    validar_nombre(nombre)?;
    Ok(OrigenClon {
        nombre: nombre.to_owned(),
        url,
    })
}

fn decodificar(valor: &str) -> Resultado<String> {
    let invalido = || error("El nombre del repositorio en la URL no es válido.");
    let mut salida = Vec::new();
    let mut bytes = valor.as_bytes().iter().copied();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let mut hex = || bytes.next().and_then(|x| (x as char).to_digit(16));
            let alto = hex().ok_or_else(invalido)?;
            let bajo = hex().ok_or_else(invalido)?;
            salida.push(((alto << 4) | bajo) as u8);
        } else {
            salida.push(byte);
        }
    }
    String::from_utf8(salida).map_err(|_| invalido())
}

pub fn clonar(
    workspace: &Workspace,
    registro: &RegistroRepos,
    destino: &Path,
    origenes: Vec<OrigenClon>,
    auth: Option<&str>,
) -> Resultado<Vec<EstadoClon>> {
    if destino.canonicalize()? != destino || !destino.is_dir() {
        return Err(error("La carpeta de destino cambió. Elígela nuevamente."));
    }

    Ok(origenes
        .into_iter()
        .map(|origen| {
            let estado = clonar_uno(destino, &origen, auth).and_then(|()| {
                registro
                    .agregar(workspace, &destino.join(&origen.nombre))
                    .map_err(|_| {
                        error("Clonado en disco. Usa Agregar… para registrarlo en Argos.")
                    })?;
                Ok(())
            });
            EstadoClon {
                nombre: origen.nombre,
                error: estado.err().map(|e| e.to_string()),
            }
        })
        .collect())
}

fn clonar_uno(destino: &Path, origen: &OrigenClon, auth: Option<&str>) -> Resultado<()> {
    let carpeta = destino.join(&origen.nombre);
    fs::create_dir(&carpeta).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            error("Ya existe una carpeta con ese nombre en el destino.")
        } else {
            error("No se pudo crear la carpeta del repositorio.")
        }
    })?;

    let mut args = vec![
        "-c",
        "protocol.allow=never",
        "-c",
        "protocol.https.allow=always",
        "-c",
        "protocol.ssh.allow=always",
    ];
    if auth.is_some() {
        args.extend([
            "-c",
            "http.followRedirects=false",
            "--config-env=http.https://dev.azure.com/.extraHeader=ARGOS_CLONE_AUTH",
        ]);
    }
    args.extend(["clone", "--", origen.url.as_str(), &origen.nombre]);
    let resultado = Git::nuevo(destino)
        .con_tiempo(TIEMPO_RED)
        .ejecutar_con_entorno(&args, None, auth.map(|valor| ("ARGOS_CLONE_AUTH", valor)));
    match resultado {
        Ok(salida) if salida.codigo == 0 => Ok(()),
        resultado => {
            // Solo se limpia la carpeta que este intento creó.
            if fs::remove_dir_all(carpeta).is_err() {
                return Err(error(
                    "Falló la clonación y quedó una carpeta parcial en el destino.",
                ));
            }
            match resultado {
                Err(err @ (ArgosError::GitTiempoAgotado(_) | ArgosError::GitNoInstalado)) => {
                    Err(err)
                }
                _ => Err(error(
                    "Git no pudo clonar el repositorio. Verifica la URL, el acceso y la conexión.",
                )),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valida_urls_y_deriva_la_carpeta() {
        let azure =
            origen_url("https://demo@dev.azure.com/demo/proyecto/_git/Servicio%20A").unwrap();
        assert_eq!(azure.nombre, "Servicio A");
        assert!(azure.url.username().is_empty());
        assert!(azure_configurado(&azure.url, "demo"));
        assert!(!azure_configurado(&azure.url, "otra"));
        let ssh = origen_url("git@servidor.example:equipo/proyecto.git").unwrap();
        assert_eq!(
            ssh.url.as_str(),
            "ssh://git@servidor.example/equipo/proyecto.git"
        );
        assert_eq!(ssh.nombre, "proyecto");
        for url in [
            "file:///tmp/repositorio",
            "ext::comando",
            "https://demo:valor@dev.azure.com/demo/proyecto/_git/servicio",
            "https://servidor.example/org/%2Ffuera.git",
            "https://servidor.example/org/repositorio?opcion=valor",
        ] {
            assert!(origen_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn el_destino_ocupado_no_se_modifica() {
        let tmp = tempfile::tempdir().unwrap();
        let carpeta = tmp.path().join("proyecto");
        fs::create_dir(&carpeta).unwrap();
        let archivo = carpeta.join("existente.txt");
        fs::write(&archivo, "conservar").unwrap();
        let origen = origen_url("https://servidor.example/org/proyecto.git").unwrap();
        let error = clonar_uno(tmp.path(), &origen, None).unwrap_err();
        assert!(error.to_string().contains("Ya existe"));
        assert_eq!(fs::read_to_string(archivo).unwrap(), "conservar");
    }
}
