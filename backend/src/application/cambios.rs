//! Casos de uso de cambios y commit.
use crate::adapters::fs::rutas::canonicalizar_raiz;
use crate::adapters::git::cambios::{self, HuellaTrabajo, Seleccion, error};
use crate::adapters::git::{Git, TIEMPO_HOOKS};
use crate::application::{
    config_workspace::{AlmacenConfigWorkspace, ConfigWorkspace},
    repos::RegistroRepos,
    workspaces::RegistroWorkspaces,
};
use crate::error::{ArgosError, Resultado};
use serde::Serialize;

pub fn git(repos: &RegistroRepos, espacios: &RegistroWorkspaces, repo: &str) -> Resultado<Git> {
    let registrado = repos.obtener(repo)?;
    let workspace = espacios.obtener(&registrado.workspace)?;
    let git = repos.git(repo)?;
    let canonica = canonicalizar_raiz(git.carpeta())?;
    // Un repo externo («Otras ubicaciones») tiene como límite su propia raíz.
    if canonica != git.carpeta() || (!registrado.externo && !canonica.starts_with(workspace.raiz)) {
        return Err(ArgosError::FueraDelWorkspace);
    }
    if !Git::es_repo(&canonica) {
        return Err(ArgosError::NoEsRepo(registrado.nombre));
    }
    Ok(git)
}

pub fn configurar(
    repos: &RegistroRepos,
    espacios: &RegistroWorkspaces,
    almacen: &AlmacenConfigWorkspace,
    repo: &str,
) -> Resultado<ConfigWorkspace> {
    let repo = repos.obtener(repo)?;
    Ok(almacen.obtener(&espacios.obtener(&repo.workspace)?))
}

#[derive(Debug, Serialize)]
pub struct ValidacionCommit {
    rama_protegida: bool,
    mensaje_valido: bool,
}

pub fn validar(git: &Git, config: &ConfigWorkspace, mensaje: &str) -> Resultado<ValidacionCommit> {
    let salida = git.ejecutar_sin_fallar(&["symbolic-ref", "--quiet", "HEAD"], None)?;
    match salida.codigo {
        0 => reglas(
            salida.stdout.trim_end().strip_prefix("refs/heads/"),
            config,
            mensaje,
        ),
        1 => reglas(None, config, mensaje),
        codigo => Err(ArgosError::GitFallo {
            codigo,
            mensaje: salida.stderr,
        }),
    }
}

fn reglas(
    rama: Option<&str>,
    config: &ConfigWorkspace,
    mensaje: &str,
) -> Resultado<ValidacionCommit> {
    let rama_protegida = rama
        .map(|r| config.es_protegida(r))
        .transpose()?
        .unwrap_or(false);
    // El mensaje es libre (decisión del usuario del 2026-11-23): sin convención,
    // solo lo que Git necesita, una línea que no esté vacía.
    Ok(ValidacionCommit {
        rama_protegida,
        mensaje_valido: !mensaje.trim().is_empty() && !mensaje.contains(['\r', '\n', '\0']),
    })
}

/// Commit de lo elegido en la interfaz (selección en memoria, como GitHub
/// Desktop): primero arma el índice con la selección y después hace el commit
/// como [`commit`], con sus hooks. Las reglas (rama protegida, mensaje) se
/// comprueban antes de tocar el índice. Si algo falla antes de crear el commit,
/// el índice vuelve a como estaba; si un hook lo rechaza, queda armado para
/// «Reintentar commit». `al_leer` recibe la salida de los hooks mientras corren.
pub fn commit_con_seleccion(
    git: &Git,
    config: &ConfigWorkspace,
    mensaje: &str,
    descripcion: &str,
    seleccion: &Seleccion,
    al_rechazar_hook: impl FnOnce(bool),
    al_leer: impl FnMut(&str),
) -> Resultado<Commit> {
    let estado = cambios::estado(git)?;
    let reglas = reglas(estado.rama.as_deref(), config, mensaje)?;
    if reglas.rama_protegida {
        return Err(error(
            "rama_protegida",
            format!(
                "La rama «{}» está protegida. Crea una rama para hacer el commit.",
                estado.rama.as_deref().unwrap_or_default()
            ),
        ));
    }
    if !reglas.mensaje_valido || descripcion.contains('\0') {
        return Err(error(
            "mensaje_invalido",
            "Escribe un mensaje de una sola línea",
        ));
    }
    if seleccion.vacia() {
        return Err(error(
            "sin_cambios_marcados",
            "Incluye al menos un cambio en el commit",
        ));
    }
    let anterior = cambios::armar_indice(git, &estado, seleccion)?;
    commit(git, config, mensaje, descripcion, al_rechazar_hook, al_leer).inspect_err(|e| {
        if e.codigo() != "hook_rechazo" {
            cambios::restaurar_indice(git, &anterior);
        }
    })
}

#[derive(Debug, Serialize)]
pub struct Commit {
    pub salida: String,
    pub archivos_modificados: bool,
}

pub fn commit(
    git: &Git,
    config: &ConfigWorkspace,
    mensaje: &str,
    descripcion: &str,
    al_rechazar_hook: impl FnOnce(bool),
    al_leer: impl FnMut(&str),
) -> Resultado<Commit> {
    let estado = cambios::estado(git)?;
    let reglas = reglas(estado.rama.as_deref(), config, mensaje)?;
    if reglas.rama_protegida {
        return Err(error(
            "rama_protegida",
            format!(
                "La rama «{}» está protegida. Crea una rama para hacer el commit.",
                estado.rama.as_deref().unwrap_or_default()
            ),
        ));
    }
    if !reglas.mensaje_valido || descripcion.contains('\0') {
        return Err(error(
            "mensaje_invalido",
            "Escribe un mensaje de una sola línea",
        ));
    }
    if estado.archivos.iter().any(|a| a.estado == 'U') {
        return Err(error(
            "conflicto",
            "Resuelve los conflictos antes de hacer el commit",
        ));
    }
    if !estado.archivos.iter().any(|a| a.staged) {
        return Err(error(
            "sin_cambios_marcados",
            "Incluye al menos un cambio en el commit",
        ));
    }
    if let Some(archivo) = estado.archivos.iter().find(|a| a.staged && a.protegido) {
        return Err(ArgosError::Protegido(archivo.ruta.clone()));
    }

    let tiene_hook = cambios::tiene_hook_de_commit(git)?;
    let antes = tiene_hook
        .then(|| HuellaTrabajo::capturar(git, &estado))
        .transpose()?;
    let mut texto = mensaje.trim().to_owned();
    if !descripcion.trim().is_empty() {
        texto.push_str("\n\n");
        texto.push_str(descripcion.trim());
    }
    texto.push('\n');
    // Los hooks pueden compilar o correr pruebas: más tiempo y su salida en vivo.
    let salida = git.clone().con_tiempo(TIEMPO_HOOKS).ejecutar_en_vivo(
        &[
            "-c",
            "color.ui=never",
            "commit",
            "--quiet",
            "--cleanup=verbatim",
            "-F",
            "-",
        ],
        Some(texto.as_bytes()),
        al_leer,
    )?;
    let archivos_modificados = antes
        .as_ref()
        .and_then(|h| h.cambio(git).ok())
        .unwrap_or(false);
    let diagnostico = salida.stderr + &salida.stdout;
    match salida.codigo {
        0 => Ok(Commit {
            salida: diagnostico,
            archivos_modificados,
        }),
        1 if tiene_hook => {
            al_rechazar_hook(archivos_modificados);
            Err(error("hook_rechazo", diagnostico))
        }
        codigo => Err(ArgosError::GitFallo {
            codigo,
            mensaje: diagnostico,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::git::cambios::Seleccion;
    use crate::adapters::git::pruebas::repo_temporal;
    use std::{cell::Cell, fs, os::unix::fs::PermissionsExt};

    #[test]
    fn un_repo_externo_pasa_la_validacion_de_su_raiz() {
        let ws_tmp = tempfile::tempdir().unwrap();
        let ws = crate::domain::workspace::Workspace {
            id: "ws".into(),
            nombre: "ws".into(),
            raiz: ws_tmp.path().canonicalize().unwrap(),
        };
        let espacios = RegistroWorkspaces::de(ws.clone());
        let (_tmp, origen) = repo_temporal();
        let repos = RegistroRepos::cargar(None, &[]);
        let repo = repos.agregar(&ws, origen.carpeta()).unwrap();
        assert!(repo.externo);
        let git = git(&repos, &espacios, &repo.id).unwrap();
        assert_eq!(git.carpeta(), origen.carpeta());
        assert!(cambios::estado(&git).unwrap().archivos.is_empty());
    }

    #[test]
    fn valida_rama_mensaje_y_cambios_en_rust() {
        let (_tmp, git) = repo_temporal();
        let config = ConfigWorkspace::por_defecto("Banrural");
        git.ejecutar(&["switch", "-c", "develop"]).unwrap();
        assert_eq!(
            commit(&git, &config, "feat: [RT-32] cambio", "", |_| {}, |_| {})
                .unwrap_err()
                .codigo(),
            "rama_protegida"
        );
        git.ejecutar(&["switch", "-c", "feature/prueba"]).unwrap();
        assert_eq!(
            commit(&git, &config, "   ", "", |_| {}, |_| {})
                .unwrap_err()
                .codigo(),
            "mensaje_invalido"
        );
        // Sin convención: cualquier mensaje sirve, aunque el workspace tenga una.
        for mensaje in ["feat: [RT-32] cambio", "hice cosas"] {
            assert_eq!(
                commit(&git, &config, mensaje, "", |_| {}, |_| {})
                    .unwrap_err()
                    .codigo(),
                "sin_cambios_marcados"
            );
        }
    }

    #[test]
    fn conserva_salida_del_hook_y_detecta_cambios_con_el_mismo_estado() {
        let (_tmp, git) = repo_temporal();
        let config = ConfigWorkspace::por_defecto("Personal");
        let ruta = git.carpeta().join("README.md");
        fs::write(&ruta, "preparado\n").unwrap();
        git.ejecutar(&["add", "--", "README.md"]).unwrap();
        fs::write(&ruta, "pendiente\n").unwrap();
        let hooks = git.carpeta().join("hooks-locales");
        fs::create_dir(&hooks).unwrap();
        git.ejecutar(&["config", "core.hooksPath", "hooks-locales"])
            .unwrap();
        let hook = hooks.join("pre-commit");
        fs::write(
            &hook,
            "#!/bin/sh\nprintf '  salida del hook\\n'\nprintf 'corregido\\n' > README.md\nexit 1\n",
        )
        .unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        let modificado = Cell::new(false);
        let mut en_vivo = String::new();
        let error = commit(
            &git,
            &config,
            "fix: documentar",
            "Descripción",
            |valor| modificado.set(valor),
            |texto| en_vivo.push_str(texto),
        )
        .unwrap_err();
        assert_eq!(error.codigo(), "hook_rechazo");
        assert_eq!(error.to_string(), "  salida del hook\n");
        assert_eq!(
            en_vivo, "  salida del hook\n",
            "la salida llega mientras corre"
        );
        assert!(modificado.get());
        assert_eq!(fs::read_to_string(&ruta).unwrap(), "corregido\n");
        assert_eq!(
            git.ejecutar(&["show", "HEAD:README.md"]).unwrap().stdout,
            "# prueba\n"
        );

        fs::write(&hook, "#!/bin/sh\nprintf 'hook aprobado\\n'\n").unwrap();
        let resultado = commit(
            &git,
            &config,
            "fix: documentar",
            "Descripción",
            |_| {},
            |_| {},
        )
        .unwrap();
        assert!(!resultado.archivos_modificados);
        assert_eq!(resultado.salida, "hook aprobado\n");
        assert_eq!(
            git.ejecutar(&["log", "-1", "--format=%B"])
                .unwrap()
                .stdout
                .trim_end(),
            "fix: documentar\n\nDescripción"
        );
    }

    fn completos(rutas: &[&str]) -> Seleccion {
        Seleccion {
            completos: rutas.iter().map(|r| (*r).to_string()).collect(),
            ..Seleccion::default()
        }
    }

    fn preparados(git: &Git) -> String {
        git.ejecutar(&["diff", "--cached", "--name-only"])
            .unwrap()
            .stdout
    }

    #[test]
    fn con_seleccion_valida_antes_de_tocar_el_indice() {
        let (_tmp, git) = repo_temporal();
        let config = ConfigWorkspace::por_defecto("Banrural");
        fs::write(git.carpeta().join("README.md"), "preparado\n").unwrap();
        fs::write(git.carpeta().join("otro.txt"), "otro\n").unwrap();
        git.ejecutar(&["add", "--", "README.md"]).unwrap();
        git.ejecutar(&["switch", "-q", "-c", "feature/x"]).unwrap();
        for (mensaje, seleccion, codigo) in [
            ("", completos(&["otro.txt"]), "mensaje_invalido"),
            (
                "feat: [RT-1] vacío",
                Seleccion::default(),
                "sin_cambios_marcados",
            ),
        ] {
            let e = commit_con_seleccion(&git, &config, mensaje, "", &seleccion, |_| {}, |_| {})
                .unwrap_err();
            assert_eq!(e.codigo(), codigo);
            assert_eq!(
                preparados(&git),
                "README.md\n",
                "{codigo}: el índice no cambió"
            );
        }
        git.ejecutar(&["switch", "-q", "-c", "develop"]).unwrap();
        let e = commit_con_seleccion(
            &git,
            &config,
            "feat: [RT-1] cambio",
            "",
            &completos(&["otro.txt"]),
            |_| {},
            |_| {},
        )
        .unwrap_err();
        assert_eq!(e.codigo(), "rama_protegida");
        assert_eq!(preparados(&git), "README.md\n");
    }

    #[test]
    fn con_seleccion_confirma_solo_lo_elegido() {
        let (_tmp, git) = repo_temporal();
        let config = ConfigWorkspace::por_defecto("Personal");
        fs::write(git.carpeta().join("README.md"), "preparado desde fuera\n").unwrap();
        fs::write(git.carpeta().join("otro.txt"), "otro\n").unwrap();
        git.ejecutar(&["add", "--", "README.md"]).unwrap();
        commit_con_seleccion(
            &git,
            &config,
            "feat: otro",
            "",
            &completos(&["otro.txt"]),
            |_| {},
            |_| {},
        )
        .unwrap();
        let arbol = git
            .ejecutar(&["show", "--name-only", "--format=", "HEAD"])
            .unwrap()
            .stdout;
        assert_eq!(arbol, "otro.txt\n");
        assert_eq!(
            git.ejecutar(&["show", "HEAD:README.md"]).unwrap().stdout,
            "# prueba\n"
        );
    }

    #[test]
    fn si_el_commit_falla_el_indice_vuelve_a_como_estaba() {
        let (_tmp, git) = repo_temporal();
        let config = ConfigWorkspace::por_defecto("Personal");
        fs::write(git.carpeta().join("README.md"), "preparado\n").unwrap();
        fs::write(git.carpeta().join("otro.txt"), "otro\n").unwrap();
        git.ejecutar(&["add", "--", "README.md"]).unwrap();
        // Sin nombre de autor, `git commit` falla después de armar el índice.
        git.ejecutar(&["config", "user.name", ""]).unwrap();
        let e = commit_con_seleccion(
            &git,
            &config,
            "feat: otro",
            "",
            &completos(&["otro.txt"]),
            |_| {},
            |_| {},
        )
        .unwrap_err();
        assert_eq!(e.codigo(), "git_fallo");
        assert_eq!(preparados(&git), "README.md\n");
        assert!(
            cambios::estado(&git)
                .unwrap()
                .archivos
                .iter()
                .any(|a| a.ruta == "otro.txt" && !a.staged)
        );
    }

    #[test]
    fn si_el_hook_rechaza_el_indice_queda_armado_y_reintentar_funciona() {
        let (_tmp, git) = repo_temporal();
        let config = ConfigWorkspace::por_defecto("Personal");
        fs::write(git.carpeta().join("README.md"), "cambio\n").unwrap();
        fs::write(git.carpeta().join("otro.txt"), "otro\n").unwrap();
        let hooks = git.carpeta().join("hooks-locales");
        fs::create_dir(&hooks).unwrap();
        git.ejecutar(&["config", "core.hooksPath", "hooks-locales"])
            .unwrap();
        let hook = hooks.join("pre-commit");
        fs::write(&hook, "#!/bin/sh\nprintf 'rechazado\\n'\nexit 1\n").unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        let seleccion = completos(&["otro.txt"]);
        let e = commit_con_seleccion(&git, &config, "fix: x", "", &seleccion, |_| {}, |_| {})
            .unwrap_err();
        assert_eq!(e.codigo(), "hook_rechazo");
        assert_eq!(preparados(&git), "otro.txt\n", "el índice queda armado");
        fs::write(&hook, "#!/bin/sh\nexit 0\n").unwrap();
        commit_con_seleccion(&git, &config, "fix: x", "", &seleccion, |_| {}, |_| {}).unwrap();
        assert_eq!(
            git.ejecutar(&["show", "HEAD:otro.txt"]).unwrap().stdout,
            "otro\n"
        );
    }

    /// SM-06: `cargo test --release mide_el_commit -- --ignored --nocapture`.
    #[test]
    #[ignore = "medición, no prueba"]
    fn mide_el_commit_con_seleccion() {
        let config = ConfigWorkspace::por_defecto("Personal");
        for marcados in [1, 20, 200] {
            let (_tmp, git) = repo_temporal();
            let carpeta = git.carpeta();
            let texto: String = (0..80).map(|i| format!("línea {i} de prueba\n")).collect();
            let antes = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
            for d in 0..20 {
                fs::create_dir(carpeta.join(format!("d{d}"))).unwrap();
                for f in 0..50 {
                    let ruta = carpeta.join(format!("d{d}/seguido{f}.txt"));
                    fs::write(&ruta, &texto).unwrap();
                    fs::File::options()
                        .write(true)
                        .open(&ruta)
                        .unwrap()
                        .set_modified(antes)
                        .unwrap();
                }
            }
            git.ejecutar(&["add", "."]).unwrap();
            git.ejecutar(&["commit", "-q", "-m", "test: base"]).unwrap();
            let mut modificados = Vec::new();
            for d in 0..20 {
                for f in 0..10 {
                    let ruta = format!("d{d}/seguido{f}.txt");
                    fs::write(carpeta.join(&ruta), format!("{texto}más\n")).unwrap();
                    modificados.push(ruta);
                }
                for f in 0..100 {
                    fs::write(carpeta.join(format!("d{d}/nuevo{f}.txt")), &texto).unwrap();
                }
            }
            let seleccion = Seleccion {
                completos: modificados.into_iter().take(marcados).collect(),
                ..Seleccion::default()
            };
            let inicio = std::time::Instant::now();
            commit_con_seleccion(&git, &config, "feat: medir", "", &seleccion, |_| {}, |_| {})
                .unwrap();
            println!(
                "commit con {marcados} archivos marcados: {:?}",
                inicio.elapsed()
            );
        }
    }
}
