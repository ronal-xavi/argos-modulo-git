//! Lote H: fetch, pull, push y publicación contra `origin`, sobre `super::Git`.
//!
//! Todo usa [`TIEMPO_RED`] y nunca pide credenciales por terminal. Los errores
//! de Git se traducen a `rechazado`, `sin_credenciales`, `conflicto`,
//! `cambios_locales` o `no_publicada`. No existe un camino con `--force`.

use super::ramas::{self, ORIGEN, dominio};
use super::{Git, TIEMPO_RED};
use crate::error::{ArgosError, Resultado};
use regex::Regex;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EstadoSync {
    /// `None` si `HEAD` está suelto.
    pub rama: Option<String>,
    pub hay_origin: bool,
    /// `true` si `origin/<rama>` existe.
    pub publicada: bool,
    /// A dónde subiría un push, por ejemplo `origin/feature/x`.
    pub destino: Option<String>,
    pub por_subir: u32,
    pub por_bajar: u32,
}

fn red(git: &Git) -> Git {
    git.clone().con_tiempo(TIEMPO_RED)
}

pub fn hay_origin(git: &Git) -> Resultado<bool> {
    let s = git.ejecutar(&["remote"])?;
    Ok(s.stdout.lines().any(|l| l.trim() == ORIGEN))
}

fn exigir_origin(git: &Git) -> Resultado<()> {
    if hay_origin(git)? {
        Ok(())
    } else {
        Err(dominio(
            "sin_remoto",
            "Este repositorio no tiene un remoto «origin» configurado",
        ))
    }
}

fn rama_actual(git: &Git) -> Resultado<String> {
    ramas::actual(git)?.ok_or_else(|| {
        dominio(
            "rama_invalida",
            "HEAD no está sobre una rama: cambia a una rama antes de sincronizar",
        )
    })
}

pub fn estado(git: &Git) -> Resultado<EstadoSync> {
    let hay = hay_origin(git)?;
    let rama = ramas::actual(git)?;
    let Some(nombre) = rama.clone() else {
        return Ok(EstadoSync {
            rama,
            hay_origin: hay,
            publicada: false,
            destino: None,
            por_subir: 0,
            por_bajar: 0,
        });
    };
    let publicada = hay && ramas::existe_remota(git, &nombre)?;
    let (por_subir, por_bajar) = if publicada {
        ramas::contar(git, &nombre)?
    } else if hay {
        // Sin publicar: cuenta lo que ningún remoto tiene todavía.
        let referencia = format!("refs/heads/{nombre}");
        let remotos = format!("--remotes={ORIGEN}");
        let s = git.ejecutar(&["rev-list", "--count", &referencia, "--not", &remotos])?;
        (s.stdout.trim().parse().unwrap_or(0), 0)
    } else {
        (0, 0)
    };
    Ok(EstadoSync {
        destino: hay.then(|| format!("{ORIGEN}/{nombre}")),
        rama,
        hay_origin: hay,
        publicada,
        por_subir,
        por_bajar,
    })
}

/// Trae lo nuevo de origin y limpia las ramas remotas que ya no existen.
pub fn fetch(git: &Git) -> Resultado<()> {
    exigir_origin(git)?;
    red(git)
        .ejecutar(&["fetch", "--prune", ORIGEN])
        .map_err(traducir)?;
    Ok(())
}

/// Actualiza la rama actual desde `origin/<rama>` solo si es un avance simple.
/// Devuelve cuántos commits se trajeron.
pub fn pull(git: &Git) -> Resultado<u32> {
    exigir_origin(git)?;
    let rama = rama_actual(git)?;
    let antes = cabeza(git)?;
    let s =
        red(git).ejecutar_sin_fallar(&["pull", "--ff-only", "--no-rebase", ORIGEN, &rama], None)?;
    if s.codigo != 0 {
        return Err(traducir(ArgosError::GitFallo {
            codigo: s.codigo,
            mensaje: format!("{}\n{}", s.stderr, s.stdout),
        }));
    }
    let despues = cabeza(git)?;
    if antes == despues {
        return Ok(0);
    }
    let rango = format!("{antes}..{despues}");
    let n = git.ejecutar(&["rev-list", "--count", &rango])?;
    Ok(n.stdout.trim().parse().unwrap_or(0))
}

fn cabeza(git: &Git) -> Resultado<String> {
    Ok(git
        .ejecutar(&["rev-parse", "HEAD"])?
        .stdout
        .trim()
        .to_string())
}

/// Sube la rama actual a `origin/<rama>`, que debe existir. Nunca fuerza.
pub fn push(git: &Git) -> Resultado<()> {
    exigir_origin(git)?;
    let rama = rama_actual(git)?;
    if !ramas::existe_remota(git, &rama)? {
        return Err(dominio(
            "no_publicada",
            format!("La rama «{rama}» aún no existe en origin: publícala primero"),
        ));
    }
    subir(git, &rama, false)
}

/// Publica una rama que no existe en origin y la deja enlazada (`push -u`).
pub fn publicar(git: &Git) -> Resultado<()> {
    exigir_origin(git)?;
    let rama = rama_actual(git)?;
    subir(git, &rama, true)
}

fn subir(git: &Git, rama: &str, enlazar: bool) -> Resultado<()> {
    let refspec = format!("refs/heads/{rama}:refs/heads/{rama}");
    let mut args = vec!["push"];
    if enlazar {
        args.push("--set-upstream");
    }
    args.extend([ORIGEN, &refspec]);
    red(git).ejecutar(&args).map_err(traducir)?;
    Ok(())
}

/// Elimina `origin/<rama>` del servidor. El permiso lo valida la capa de aplicación.
pub fn eliminar_remota(git: &Git, rama: &str) -> Resultado<()> {
    exigir_origin(git)?;
    ramas::validar_nombre_existente(git, rama)?;
    if !ramas::existe_remota(git, rama)? {
        return Err(dominio(
            "rama_inexistente",
            format!("La rama «{ORIGEN}/{rama}» no existe"),
        ));
    }
    let refspec = format!(":refs/heads/{rama}");
    red(git)
        .ejecutar(&["push", ORIGEN, &refspec])
        .map_err(traducir)?;
    // Quita la copia local de la rama remota para que la lista se actualice.
    git.ejecutar_sin_fallar(&["fetch", "--prune", ORIGEN], None)?;
    Ok(())
}

/// Quita usuario y contraseña de las URL (`https://usuario:token@host` -> `https://host`).
pub fn sanear(texto: &str) -> String {
    match Regex::new(r"(?i)([a-z][a-z0-9+.-]*://)[^/@\s]+@") {
        Ok(re) => re.replace_all(texto, "$1").into_owned(),
        Err(_) => "(salida de Git omitida)".into(),
    }
}

/// Traduce un error de Git a uno con código y explicación para el usuario.
fn traducir(error: ArgosError) -> ArgosError {
    let ArgosError::GitFallo { codigo, mensaje } = error else {
        return error;
    };
    let m = mensaje.to_lowercase();
    let contiene = |claves: &[&str]| claves.iter().any(|c| m.contains(c));
    if contiene(&[
        "authentication failed",
        "could not read username",
        "could not read password",
        "terminal prompts disabled",
        "permission denied (publickey",
        "invalid username or password",
        "http basic: access denied",
        "host key verification failed",
    ]) {
        return dominio(
            "sin_credenciales",
            "Git no pudo autenticarse con origin y no puede pedir credenciales por terminal. \
             Configura el token o la llave SSH del repositorio e inténtalo de nuevo",
        );
    }
    if contiene(&[
        "not possible to fast-forward",
        "diverging branches",
        "need to specify how to reconcile",
        "unrelated histories",
    ]) {
        return dominio(
            "conflicto",
            "Tu rama y origin tienen commits distintos, así que no se puede avanzar sin fusionar. \
             Pull solo hace avances simples: integra los cambios de origin a mano (merge o rebase) y vuelve a intentar",
        );
    }
    if contiene(&[
        "would be overwritten",
        "local changes",
        "commit your changes or stash",
    ]) {
        return dominio(
            "cambios_locales",
            "Tienes cambios sin guardar que se sobrescribirían: haz commit o guárdalos en un stash y vuelve a intentar",
        );
    }
    if contiene(&["couldn't find remote ref", "no such remote ref"]) {
        return dominio(
            "no_publicada",
            "La rama aún no existe en origin: publícala primero",
        );
    }
    if contiene(&["non-fast-forward", "fetch first", "updates were rejected"]) {
        return dominio(
            "rechazado",
            "origin rechazó el push porque su rama tiene commits que tú no tienes. \
             Haz pull y vuelve a subir. Argos no fuerza el push",
        );
    }
    if contiene(&[
        "[rejected]",
        "[remote rejected]",
        "remote rejected",
        "pre-receive hook",
    ]) {
        let detalle = sanear(mensaje.trim());
        return dominio(
            "rechazado",
            format!(
                "origin rechazó los cambios (por ejemplo una política de rama). Detalle de Git: {detalle}"
            ),
        );
    }
    ArgosError::GitFallo {
        codigo,
        mensaje: sanear(&mensaje),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::git::pruebas::repo_temporal;
    use tempfile::TempDir;

    fn commit(git: &Git, archivo: &str, contenido: &str, mensaje: &str) {
        std::fs::write(git.carpeta().join(archivo), contenido).unwrap();
        git.ejecutar(&["add", "--", archivo]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", mensaje]).unwrap();
    }

    fn remoto_bare() -> (TempDir, String) {
        let t = TempDir::new().unwrap();
        let ruta = t.path().canonicalize().unwrap();
        Git::nuevo(&ruta)
            .ejecutar(&["init", "-q", "--bare", "-b", "main"])
            .unwrap();
        let url = ruta.to_str().unwrap().to_string();
        (t, url)
    }

    fn clon(url: &str) -> (TempDir, Git) {
        let t = TempDir::new().unwrap();
        let ruta = t.path().canonicalize().unwrap();
        let g = Git::nuevo(&ruta);
        g.ejecutar(&["clone", "-q", url, "."]).unwrap();
        for (k, v) in [("user.name", "Otro"), ("user.email", "otro@example.com")] {
            g.ejecutar(&["config", k, v]).unwrap();
        }
        (t, g)
    }

    /// `git` con `origin` bare y `main` publicada.
    fn publicado() -> (TempDir, TempDir, Git, String) {
        let (t, git) = repo_temporal();
        let (r, url) = remoto_bare();
        git.ejecutar(&["remote", "add", "origin", &url]).unwrap();
        git.ejecutar(&["push", "-q", "-u", "origin", "main"])
            .unwrap();
        (t, r, git, url)
    }

    #[test]
    fn sin_origin_explica_que_falta() {
        let (_t, git) = repo_temporal();
        for e in [
            fetch(&git),
            pull(&git).map(|_| ()),
            push(&git),
            publicar(&git),
        ] {
            assert_eq!(e.unwrap_err().codigo(), "sin_remoto");
        }
        let s = estado(&git).unwrap();
        assert!(!s.hay_origin && s.destino.is_none());
    }

    #[test]
    fn publica_una_rama_y_cuenta_lo_que_falta_por_subir() {
        let (_t, _r, git, _url) = publicado();
        ramas::crear(&git, "feature/x", "main", true).unwrap();
        commit(&git, "x.txt", "x\n", "feat: x");
        let antes = estado(&git).unwrap();
        assert!(!antes.publicada);
        assert_eq!(antes.por_subir, 1);
        assert_eq!(antes.destino.as_deref(), Some("origin/feature/x"));
        assert_eq!(push(&git).unwrap_err().codigo(), "no_publicada");
        publicar(&git).unwrap();
        let despues = estado(&git).unwrap();
        assert!(despues.publicada);
        assert_eq!((despues.por_subir, despues.por_bajar), (0, 0));
        let upstream = git
            .ejecutar(&["rev-parse", "--abbrev-ref", "feature/x@{upstream}"])
            .unwrap();
        assert_eq!(upstream.stdout.trim(), "origin/feature/x");
    }

    #[test]
    fn push_sube_los_commits_nuevos() {
        let (_t, _r, git, _url) = publicado();
        commit(&git, "a.txt", "a\n", "feat: a");
        assert_eq!(estado(&git).unwrap().por_subir, 1);
        push(&git).unwrap();
        assert_eq!(estado(&git).unwrap().por_subir, 0);
    }

    #[test]
    fn fetch_y_pull_traen_lo_nuevo_con_avance_simple() {
        let (_t, _r, git, url) = publicado();
        let (_t2, otro) = clon(&url);
        commit(&otro, "b.txt", "b\n", "feat: desde otro");
        otro.ejecutar(&["push", "-q", "origin", "main"]).unwrap();
        fetch(&git).unwrap();
        assert_eq!(estado(&git).unwrap().por_bajar, 1);
        assert_eq!(pull(&git).unwrap(), 1);
        assert!(git.carpeta().join("b.txt").exists());
        assert_eq!(estado(&git).unwrap().por_bajar, 0);
        assert_eq!(pull(&git).unwrap(), 0);
    }

    #[test]
    fn pull_con_historias_distintas_es_conflicto_y_no_toca_nada() {
        let (_t, _r, git, url) = publicado();
        let (_t2, otro) = clon(&url);
        commit(&otro, "b.txt", "b\n", "feat: desde otro");
        otro.ejecutar(&["push", "-q", "origin", "main"]).unwrap();
        commit(&git, "a.txt", "a\n", "feat: local");
        let cabeza_antes = cabeza(&git).unwrap();
        let e = pull(&git).unwrap_err();
        assert_eq!(e.codigo(), "conflicto");
        assert!(!e.to_string().is_empty());
        assert_eq!(cabeza(&git).unwrap(), cabeza_antes);
    }

    #[test]
    fn push_rechazado_si_origin_tiene_mas_commits() {
        let (_t, _r, git, url) = publicado();
        let (_t2, otro) = clon(&url);
        commit(&otro, "b.txt", "b\n", "feat: desde otro");
        otro.ejecutar(&["push", "-q", "origin", "main"]).unwrap();
        commit(&git, "a.txt", "a\n", "feat: local");
        let e = push(&git).unwrap_err();
        assert_eq!(e.codigo(), "rechazado");
        // No se forzó nada: el remoto conserva su commit.
        let r = git.ejecutar(&["ls-remote", "origin", "main"]).unwrap();
        assert!(!r.stdout.is_empty());
    }

    #[test]
    fn un_remoto_inaccesible_no_se_confunde_con_credenciales_ajenas() {
        let (_t, git) = repo_temporal();
        git.ejecutar(&["remote", "add", "origin", "/ruta/que/no/existe.git"])
            .unwrap();
        let e = fetch(&git).unwrap_err();
        assert_eq!(e.codigo(), "git_fallo");
    }

    #[test]
    fn elimina_la_rama_remota() {
        let (_t, _r, git, _url) = publicado();
        ramas::crear(&git, "feature/x", "main", true).unwrap();
        commit(&git, "x.txt", "x\n", "feat: x");
        publicar(&git).unwrap();
        ramas::cambiar(&git, "main").unwrap();
        eliminar_remota(&git, "feature/x").unwrap();
        assert!(!ramas::existe_remota(&git, "feature/x").unwrap());
        assert_eq!(
            eliminar_remota(&git, "feature/x").unwrap_err().codigo(),
            "rama_inexistente"
        );
    }

    #[test]
    fn traduce_los_errores_de_credenciales_y_limpia_las_url() {
        let e = traducir(ArgosError::GitFallo {
            codigo: 128,
            mensaje: "fatal: could not read Username for 'https://dev.azure.com': terminal prompts disabled".into(),
        });
        assert_eq!(e.codigo(), "sin_credenciales");
        let e = traducir(ArgosError::GitFallo {
            codigo: 128,
            mensaje:
                "fatal: unable to access 'https://usuario:ghp_secreto@github.com/x/y.git/': 500"
                    .into(),
        });
        assert_eq!(e.codigo(), "git_fallo");
        assert!(!e.to_string().contains("ghp_secreto"));
        assert!(e.to_string().contains("https://github.com/x/y.git"));
    }
}
