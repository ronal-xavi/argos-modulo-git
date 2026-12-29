//! Configuración y credenciales propias de Git. El PAT nunca vuelve a la vista.
use crate::application::{
    config_workspace::{AlmacenConfigWorkspace, ConfigWorkspace, Proveedor, clave_token},
    credenciales::{Tokens, TokensFijos},
    proveedor::{Cliente, Remoto},
};
use crate::domain::workspace::Workspace;
use crate::sidecar::{Servicios, convertir};
use argos_sidecar::{Contexto, Error, Modulo};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

type Res<T> = Result<T, Error>;
fn fallo(m: &str) -> Error {
    Error::new("config_git", m)
}
fn ws(s: &Servicios, ctx: &Contexto) -> Res<Workspace> {
    s.workspaces
        .obtener(&ctx.exigir_workspace()?.id)
        .map_err(convertir)
}

fn detectar(s: &Servicios, repo: &str) -> Res<(Proveedor, Remoto)> {
    let git = s.repos.git(repo).map_err(convertir)?;
    Remoto::detectar(&git).map_err(convertir)
}

fn resolver(mut c: ConfigWorkspace, tipo: Proveedor, r: &Remoto) -> Res<ConfigWorkspace> {
    if !c.automatico && c.proveedor != tipo {
        return Err(fallo(
            "El proveedor elegido no coincide con origin. Elige Automático en Configuración de Git.",
        ));
    }
    c.proveedor = tipo;
    if tipo == Proveedor::Azure {
        if !c.automatico
            && !c.organizacion.trim().is_empty()
            && !c.organizacion.trim().eq_ignore_ascii_case(&r.organizacion)
        {
            return Err(fallo(
                "La organización de origin no coincide con la configurada.",
            ));
        }
        if c.automatico || c.organizacion.is_empty() {
            c.organizacion = r.organizacion.clone();
        }
        c.proyecto = r.proyecto.clone();
    } else if c.automatico || c.cuenta.trim().is_empty() {
        c.cuenta = r.organizacion.clone();
    }
    Ok(c)
}

fn tokens(ctx: &Contexto, c: &ConfigWorkspace, token: Option<&str>) -> Res<Tokens> {
    ctx.exigir("secrets")?;
    let clave = clave_token(c);
    let valor = match token {
        Some(t) => Some(t.to_owned()),
        None => ctx.secreto(&clave)?,
    };
    Ok(Arc::new(TokensFijos::new(clave, valor)))
}

// Una copia por invocación evita que dos pestañas de proveedores distintos
// intercambien su configuración o su credencial.
pub fn remoto(
    ctx: &Contexto,
    repo: &str,
    autenticar: bool,
) -> Res<(Servicios, AlmacenConfigWorkspace)> {
    let mut s = Servicios::de(ctx, false, false, false)?;
    let w = ws(&s, ctx)?;
    let (tipo, r) = detectar(&s, repo)?;
    let c = resolver(s.configs.obtener(&w), tipo, &r)?;
    if autenticar {
        ctx.exigir("network")?;
        s.tokens = tokens(ctx, &c, None)?;
    }
    let copia = AlmacenConfigWorkspace::nuevo();
    copia.guardar(&w, c).map_err(convertir)?;
    Ok((s, copia))
}

#[derive(Deserialize)]
struct Lectura {
    repo: Option<String>,
}
fn leer(ctx: &Contexto, p: Lectura) -> Res<Value> {
    let s = Servicios::de(ctx, false, false, false)?;
    let w = ws(&s, ctx)?;
    let config = s.configs.obtener(&w);
    let mut datos =
        json!({"config":config,"workspace":w.id,"nombre":w.nombre,"proveedor":config.proveedor});
    if let Some(id) = p.repo {
        match detectar(&s, &id) {
            Ok((tipo, r)) => {
                datos["origen"] = json!({"tipo":tipo,"organizacion":r.organizacion,"proyecto":r.proyecto,"repo":r.repositorio});
                if config.automatico {
                    datos["proveedor"] = json!(tipo)
                }
            }
            Err(e) => datos["aviso"] = json!(e.mensaje),
        }
    }
    Ok(datos)
}

#[derive(Deserialize)]
struct Cambio {
    workspace: String,
    repo: Option<String>,
    config: ConfigWorkspace,
    token: Option<String>,
    destino: Option<String>,
}

fn cambiar(ctx: &Contexto, p: Cambio, accion: &str) -> Res<()> {
    let s = Servicios::de(ctx, false, false, false)?;
    let w = s.workspaces.obtener(&p.workspace).map_err(convertir)?;
    let mut c = p.config;
    c.organizacion = c.organizacion.trim().into();
    c.cuenta = c.cuenta.trim().into();
    c.proyecto = c.proyecto.trim().into();
    c.validar().map_err(convertir)?;
    let token = p.token.as_deref().map(str::trim).filter(|v| !v.is_empty());
    if token.is_some_and(|t| t.len() > 16384 || t.chars().any(char::is_control)) {
        return Err(fallo("Revisa el formato del token."));
    }
    let guardar = accion == "guardar";
    if guardar && !s.configs.persistente() {
        return Err(fallo(
            "No se puede guardar la configuración de Git en disco.",
        ));
    }
    // El catálogo de clonación no tiene origin. Conserva la organización de
    // Azure al guardar, incluso si se detectó automáticamente en el repositorio.
    if guardar && token.is_none() && (c.automatico || c.organizacion.is_empty()) {
        if let Some(id) = p.repo.as_deref() {
            if let Ok((Proveedor::Azure, r)) = detectar(&s, id) {
                if c.automatico || c.proveedor == Proveedor::Azure {
                    c = resolver(c, Proveedor::Azure, &r)?;
                }
            }
        }
    }
    if p.repo.is_none() && !c.automatico && c.proveedor == Proveedor::Azure && accion != "probar" {
        if !crate::application::proveedor::segmento_valido(&c.organizacion) {
            return Err(fallo("Indica la organización de Azure DevOps."));
        }
        let clave = clave_token(&c);
        if p.destino.as_deref() != Some(clave.as_str()) {
            return Err(fallo("Revisa la organización de Azure DevOps."));
        }
        if !guardar {
            return ctx.borrar_secreto(&clave);
        }
        if let Some(t) = token {
            ctx.guardar_secreto(&clave, t)?;
        }
    } else if !guardar || token.is_some() {
        let (tipo, r) = detectar(
            &s,
            p.repo
                .as_deref()
                .ok_or_else(|| fallo("Abre un repositorio para configurar su acceso."))?,
        )?;
        let efectiva = resolver(c.clone(), tipo, &r)?;
        let clave = clave_token(&efectiva);
        if p.destino.as_deref() != Some(clave.as_str()) {
            return Err(fallo(
                "El destino cambió. Vuelve a abrir Configuración de Git.",
            ));
        }
        match accion {
            "probar" => {
                ctx.exigir("network")?;
                let t = tokens(ctx, &efectiva, token)?;
                let cliente = Cliente::para_repo(&efectiva, &t, &r).map_err(convertir)?;
                let ruta = match tipo {
                    Proveedor::Azure => vec![
                        r.organizacion.as_str(),
                        r.proyecto.as_str(),
                        "_apis",
                        "git",
                        "repositories",
                        r.repositorio.as_str(),
                    ],
                    Proveedor::Github => {
                        vec!["repos", r.organizacion.as_str(), r.repositorio.as_str()]
                    }
                };
                s.bloquear(cliente.get(&ruta, &[])).map_err(convertir)?;
                return Ok(());
            }
            "borrar" => return ctx.borrar_secreto(&clave),
            _ => {
                if tipo == Proveedor::Azure || !c.automatico {
                    c = efectiva;
                } else {
                    c.cuenta = efectiva.cuenta;
                }
                if let Some(t) = token {
                    ctx.guardar_secreto(&clave, t)?;
                }
            }
        }
    }
    s.configs.guardar(&w, c).map_err(convertir)
}
pub fn registrar(m: Modulo) -> Modulo {
    m.metodo("git_config_leer", leer)
        .metodo("git_config_guardar", |ctx, p| cambiar(ctx, p, "guardar"))
        .metodo("git_config_probar", |ctx, p| cambiar(ctx, p, "probar"))
        .metodo("git_config_borrar_token", |ctx, p| {
            cambiar(ctx, p, "borrar")
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dos_proveedores_en_el_mismo_workspace() {
        let c = ConfigWorkspace::por_defecto("equipo");
        for (url, clave) in [
            ("https://dev.azure.com/org/proyecto/_git/repo", "azure:org"),
            ("git@github.com:equipo/repo.git", "github:equipo"),
            ("git@ssh.dev.azure.com:v3/otra/p/r", "azure:otra"),
        ] {
            let (_tmp, g) = crate::adapters::git::pruebas::repo_temporal();
            g.ejecutar(&["remote", "add", "origin", url]).unwrap();
            let (t, r) = Remoto::detectar(&g).unwrap();
            assert_eq!(clave_token(&resolver(c.clone(), t, &r).unwrap()), clave);
            let mut manual = c.clone();
            manual.automatico = false;
            if t == Proveedor::Azure {
                assert!(resolver(manual, t, &r).is_err());
            }
        }
    }
}
