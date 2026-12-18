//! Lote H: casos de uso de ramas. Aquí se aplican las ramas protegidas del
//! workspace; la mecánica de Git vive en `adapters/git/ramas.rs`.

use crate::adapters::git::Git;
use crate::adapters::git::ramas::{self, Fusion, Rama, dominio};
use crate::adapters::git::remoto;
use crate::application::config_workspace::ConfigWorkspace;
use crate::error::Resultado;

fn exigir_no_protegida(config: &ConfigWorkspace, rama: &str, accion: &str) -> Resultado<()> {
    if config.es_protegida(rama)? {
        Err(dominio(
            "rama_protegida",
            format!("«{rama}» es una rama protegida: no se puede {accion}"),
        ))
    } else {
        Ok(())
    }
}

pub fn listar(git: &Git, config: &ConfigWorkspace) -> Resultado<Vec<Rama>> {
    let mut lista = ramas::listar(git)?;
    for r in &mut lista {
        r.protegida = config.es_protegida(&r.nombre)?;
    }
    Ok(lista)
}

pub fn crear(git: &Git, nombre: &str, desde: &str, cambiar: bool) -> Resultado<()> {
    ramas::crear(git, nombre, desde, cambiar)
}

pub fn cambiar(git: &Git, nombre: &str) -> Resultado<()> {
    ramas::cambiar(git, nombre)
}

pub fn renombrar(git: &Git, config: &ConfigWorkspace, nombre: &str, nuevo: &str) -> Resultado<()> {
    exigir_no_protegida(config, nombre, "renombrar")?;
    ramas::renombrar(git, nombre, nuevo)
}

/// Fusiona `origen` en la rama actual. No se fusiona directo sobre una rama protegida.
pub fn fusionar(git: &Git, config: &ConfigWorkspace, origen: &str) -> Resultado<Fusion> {
    if let Some(destino) = ramas::actual(git)?
        && config.es_protegida(&destino)?
    {
        return Err(dominio(
            "rama_protegida",
            format!(
                "No se fusiona directo en «{destino}» porque es una rama protegida: crea un pull request"
            ),
        ));
    }
    ramas::fusionar(git, origen)
}

pub fn eliminar_local(git: &Git, config: &ConfigWorkspace, nombre: &str) -> Resultado<()> {
    exigir_no_protegida(config, nombre, "eliminar")?;
    ramas::eliminar_local(git, nombre)
}

pub fn eliminar_remota(git: &Git, config: &ConfigWorkspace, nombre: &str) -> Resultado<()> {
    exigir_no_protegida(config, nombre, "eliminar")?;
    remoto::eliminar_remota(git, nombre)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::git::pruebas::repo_temporal;

    fn config() -> ConfigWorkspace {
        ConfigWorkspace {
            ramas_protegidas: r"^(develop|main|master|release/)".into(),
            ..ConfigWorkspace::por_defecto("otro")
        }
    }

    #[test]
    fn marca_las_protegidas_al_listar() {
        let (_t, git) = repo_temporal();
        crear(&git, "feature/x", "main", false).unwrap();
        let lista = listar(&git, &config()).unwrap();
        assert!(lista.iter().find(|r| r.nombre == "main").unwrap().protegida);
        assert!(
            !lista
                .iter()
                .find(|r| r.nombre == "feature/x")
                .unwrap()
                .protegida
        );
    }

    #[test]
    fn las_protegidas_no_se_eliminan_ni_renombran() {
        let (_t, git) = repo_temporal();
        crear(&git, "release/1.0", "main", false).unwrap();
        for e in [
            eliminar_local(&git, &config(), "release/1.0"),
            eliminar_local(&git, &config(), "main"),
            eliminar_remota(&git, &config(), "release/1.0"),
            renombrar(&git, &config(), "release/1.0", "feature/otra"),
        ] {
            assert_eq!(e.unwrap_err().codigo(), "rama_protegida");
        }
        assert!(ramas::existe_local(&git, "release/1.0").unwrap());
    }

    #[test]
    fn no_se_fusiona_directo_sobre_una_protegida() {
        let (_t, git) = repo_temporal();
        crear(&git, "feature/x", "main", false).unwrap();
        let e = fusionar(&git, &config(), "feature/x").unwrap_err();
        assert_eq!(e.codigo(), "rama_protegida");
    }

    #[test]
    fn una_rama_normal_se_fusiona_y_se_elimina() {
        let (_t, git) = repo_temporal();
        crear(&git, "feature/x", "main", true).unwrap();
        std::fs::write(git.carpeta().join("x.txt"), "x\n").unwrap();
        git.ejecutar(&["add", "x.txt"]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", "feat: x"]).unwrap();
        crear(&git, "feature/destino", "main", true).unwrap();
        fusionar(&git, &config(), "feature/x").unwrap();
        eliminar_local(&git, &config(), "feature/x").unwrap();
        assert!(!ramas::existe_local(&git, "feature/x").unwrap());
    }
}
