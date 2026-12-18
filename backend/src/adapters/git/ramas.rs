//! Lote H: ramas locales y remotas (`origin`), sobre `super::Git`.
//!
//! Nada de `--force` ni `-D`: eliminar usa `-d` y, si la rama no está
//! fusionada, se explica en vez de forzar. Los nombres que llegan de la
//! interfaz se validan y nunca empiezan con `-`, así Git no los toma como opción.

use super::Git;
use crate::error::{ArgosError, Resultado};
use serde::Serialize;

/// Nombre del remoto con el que trabaja el módulo.
pub const ORIGEN: &str = "origin";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Rama {
    pub nombre: String,
    pub actual: bool,
    pub existe_local: bool,
    pub existe_remota: bool,
    pub por_subir: u32,
    pub por_bajar: u32,
    /// La completa la capa de aplicación con `ConfigWorkspace::es_protegida`.
    pub protegida: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Fusion {
    /// `true` si no había nada que fusionar.
    pub ya_actualizada: bool,
}

pub fn dominio(codigo: &'static str, mensaje: impl Into<String>) -> ArgosError {
    ArgosError::Dominio {
        codigo,
        mensaje: mensaje.into(),
    }
}

const PREFIJOS: &[&str] = &["feature", "bugfix", "hotfix", "release", "chore"];

/// `tipo/descripcion`: el tipo es uno de [`PREFIJOS`] y la descripción solo
/// lleva letras, números, `_`, `.` y `-`.
fn cumple_regla(nombre: &str) -> bool {
    match nombre.split_once('/') {
        Some((tipo, resto)) => {
            PREFIJOS.contains(&tipo)
                && !resto.is_empty()
                && resto
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
        }
        None => false,
    }
}

/// Regla de nombres de ramas nuevas: `feature/`, `bugfix/`, `hotfix/`,
/// `release/` o `chore/`, sin espacios ni `-` inicial.
pub fn validar_nombre_nuevo(git: &Git, nombre: &str) -> Resultado<()> {
    let invalida = || {
        dominio(
            "rama_invalida",
            "El nombre debe empezar con feature/, bugfix/, hotfix/, release/ o chore/, \
             sin espacios y sin guion al inicio",
        )
    };
    if nombre.starts_with('-') || !cumple_regla(nombre) {
        return Err(invalida());
    }
    let refname = format!("refs/heads/{nombre}");
    let s = git.ejecutar_sin_fallar(&["check-ref-format", &refname], None)?;
    if s.codigo != 0 {
        return Err(invalida());
    }
    Ok(())
}

/// Un nombre de una rama que ya existe: solo se comprueba que Git lo acepte como rama.
pub fn validar_nombre_existente(git: &Git, nombre: &str) -> Resultado<()> {
    let refname = format!("refs/heads/{nombre}");
    let ok = !nombre.is_empty()
        && !nombre.starts_with('-')
        && git
            .ejecutar_sin_fallar(&["check-ref-format", &refname], None)?
            .codigo
            == 0;
    if ok {
        Ok(())
    } else {
        Err(dominio(
            "rama_invalida",
            "El nombre de la rama no es válido",
        ))
    }
}

pub fn existe_local(git: &Git, nombre: &str) -> Resultado<bool> {
    existe_ref(git, &format!("refs/heads/{nombre}"))
}

pub fn existe_remota(git: &Git, nombre: &str) -> Resultado<bool> {
    existe_ref(git, &format!("refs/remotes/{ORIGEN}/{nombre}"))
}

fn existe_ref(git: &Git, referencia: &str) -> Resultado<bool> {
    Ok(git
        .ejecutar_sin_fallar(&["show-ref", "--verify", "--quiet", referencia], None)?
        .codigo
        == 0)
}

/// La rama sobre la que está `HEAD`, o `None` si está suelto.
pub fn actual(git: &Git) -> Resultado<Option<String>> {
    let s = git.ejecutar_sin_fallar(&["symbolic-ref", "--short", "-q", "HEAD"], None)?;
    let nombre = s.stdout.trim().to_string();
    Ok((s.codigo == 0 && !nombre.is_empty()).then_some(nombre))
}

/// `true` si hay cambios en archivos que Git ya sigue (los nuevos sin seguir no estorban).
pub fn hay_cambios(git: &Git) -> Resultado<bool> {
    let s = git.ejecutar(&["status", "--porcelain", "--untracked-files=no"])?;
    Ok(!s.stdout.trim().is_empty())
}

/// Ramas locales y de `origin`, unidas por nombre. La actual va primero.
pub fn listar(git: &Git) -> Resultado<Vec<Rama>> {
    let prefijo_remoto = format!("refs/remotes/{ORIGEN}/");
    let formato = "--format=%(refname)%1f%(upstream:track,nobracket)%1f%(upstream)%1f%(HEAD)";
    let remotos = format!("refs/remotes/{ORIGEN}");
    let s = git.ejecutar(&["for-each-ref", formato, "refs/heads", &remotos])?;
    let mut ramas: Vec<Rama> = Vec::new();
    let mut sin_upstream: Vec<String> = Vec::new();
    for linea in s.stdout.lines() {
        let mut campos = linea.split('\u{1f}');
        let referencia = campos.next().unwrap_or("");
        let seguimiento = campos.next().unwrap_or("");
        let upstream = campos.next().unwrap_or("");
        let es_head = campos.next().unwrap_or("").trim() == "*";
        if let Some(nombre) = referencia.strip_prefix("refs/heads/") {
            let i = posicion(&mut ramas, nombre);
            ramas[i].existe_local = true;
            ramas[i].actual = es_head;
            let (subir, bajar) = analizar_seguimiento(seguimiento);
            ramas[i].por_subir = subir;
            ramas[i].por_bajar = bajar;
            if upstream.is_empty() {
                sin_upstream.push(nombre.to_string());
            }
        } else if let Some(nombre) = referencia.strip_prefix(&prefijo_remoto)
            && nombre != "HEAD"
        {
            let i = posicion(&mut ramas, nombre);
            ramas[i].existe_remota = true;
        }
    }
    // Una rama local sin upstream configurado se compara con origin/<mismo nombre>.
    for nombre in sin_upstream {
        if let Some(rama) = ramas
            .iter_mut()
            .find(|r| r.nombre == nombre && r.existe_remota)
        {
            let (subir, bajar) = contar(git, &nombre)?;
            rama.por_subir = subir;
            rama.por_bajar = bajar;
        }
    }
    ramas.sort_by(|a, b| {
        b.actual
            .cmp(&a.actual)
            .then_with(|| a.nombre.cmp(&b.nombre))
    });
    Ok(ramas)
}

fn posicion(ramas: &mut Vec<Rama>, nombre: &str) -> usize {
    if let Some(i) = ramas.iter().position(|r| r.nombre == nombre) {
        return i;
    }
    ramas.push(Rama {
        nombre: nombre.to_string(),
        actual: false,
        existe_local: false,
        existe_remota: false,
        por_subir: 0,
        por_bajar: 0,
        protegida: false,
    });
    ramas.len() - 1
}

/// `ahead 1, behind 2` -> (1, 2).
fn analizar_seguimiento(texto: &str) -> (u32, u32) {
    let mut subir = 0;
    let mut bajar = 0;
    for parte in texto.split(',').map(str::trim) {
        if let Some(n) = parte.strip_prefix("ahead ") {
            subir = n.parse().unwrap_or(0);
        } else if let Some(n) = parte.strip_prefix("behind ") {
            bajar = n.parse().unwrap_or(0);
        }
    }
    (subir, bajar)
}

/// (por subir, por bajar) de una rama local frente a `origin/<rama>`.
pub fn contar(git: &Git, rama: &str) -> Resultado<(u32, u32)> {
    let rango = format!("refs/heads/{rama}...refs/remotes/{ORIGEN}/{rama}");
    let s = git.ejecutar(&["rev-list", "--left-right", "--count", &rango])?;
    let mut n = s.stdout.split_whitespace().map(|v| v.parse().unwrap_or(0));
    Ok((n.next().unwrap_or(0), n.next().unwrap_or(0)))
}

/// Resuelve el origen de una rama nueva a una referencia completa.
fn referencia_de(git: &Git, nombre: &str) -> Resultado<String> {
    validar_nombre_existente(git, nombre)?;
    if existe_local(git, nombre)? {
        Ok(format!("refs/heads/{nombre}"))
    } else if existe_remota(git, nombre)? {
        Ok(format!("refs/remotes/{ORIGEN}/{nombre}"))
    } else {
        Err(dominio(
            "rama_inexistente",
            format!("La rama «{nombre}» no existe"),
        ))
    }
}

fn exigir_libre(git: &Git, nombre: &str) -> Resultado<()> {
    if existe_local(git, nombre)? || existe_remota(git, nombre)? {
        Err(dominio(
            "rama_existe",
            format!("Ya existe una rama llamada «{nombre}»"),
        ))
    } else {
        Ok(())
    }
}

fn exigir_sin_cambios(git: &Git, accion: &str) -> Resultado<()> {
    if hay_cambios(git)? {
        Err(dominio(
            "cambios_locales",
            format!(
                "Tienes cambios sin guardar: guárdalos en un stash o haz commit antes de {accion}"
            ),
        ))
    } else {
        Ok(())
    }
}

/// Crea una rama desde `desde` (local o de origin) y, si `cambiar`, se pasa a ella.
/// La rama nueva no sigue a `origin`: se enlaza al publicarla.
pub fn crear(git: &Git, nombre: &str, desde: &str, cambiar: bool) -> Resultado<()> {
    validar_nombre_nuevo(git, nombre)?;
    exigir_libre(git, nombre)?;
    let origen = referencia_de(git, desde)?;
    if cambiar {
        if actual(git)?.as_deref() != Some(desde) {
            exigir_sin_cambios(git, "crear la rama desde otra")?;
        }
        git.ejecutar(&["switch", "--no-track", "-c", nombre, &origen])?;
    } else {
        git.ejecutar(&["branch", "--no-track", nombre, &origen])?;
    }
    Ok(())
}

/// Cambia de rama. Si solo existe en origin crea la local con seguimiento.
pub fn cambiar(git: &Git, nombre: &str) -> Resultado<()> {
    validar_nombre_existente(git, nombre)?;
    if actual(git)?.as_deref() == Some(nombre) {
        return Ok(());
    }
    let local = existe_local(git, nombre)?;
    if !local && !existe_remota(git, nombre)? {
        return Err(dominio(
            "rama_inexistente",
            format!("La rama «{nombre}» no existe"),
        ));
    }
    exigir_sin_cambios(git, "cambiar de rama")?;
    if local {
        git.ejecutar(&["switch", nombre])?;
    } else {
        let remota = format!("refs/remotes/{ORIGEN}/{nombre}");
        git.ejecutar(&["switch", "--track", "-c", nombre, &remota])?;
    }
    Ok(())
}

pub fn renombrar(git: &Git, nombre: &str, nuevo: &str) -> Resultado<()> {
    validar_nombre_existente(git, nombre)?;
    validar_nombre_nuevo(git, nuevo)?;
    if !existe_local(git, nombre)? {
        return Err(dominio(
            "rama_inexistente",
            format!("La rama local «{nombre}» no existe"),
        ));
    }
    exigir_libre(git, nuevo)?;
    git.ejecutar(&["branch", "-m", nombre, nuevo])?;
    Ok(())
}

/// Fusiona `origen` en la rama actual con un commit de fusión. Si hay
/// conflictos se cancela la fusión y el repositorio queda como estaba.
pub fn fusionar(git: &Git, origen: &str) -> Resultado<Fusion> {
    validar_nombre_existente(git, origen)?;
    let Some(destino) = actual(git)? else {
        return Err(dominio(
            "rama_invalida",
            "HEAD no está sobre una rama: cambia a la rama destino antes de fusionar",
        ));
    };
    if destino == origen {
        return Err(dominio(
            "rama_invalida",
            "No se puede fusionar una rama consigo misma",
        ));
    }
    if !existe_local(git, origen)? {
        return Err(dominio(
            "rama_inexistente",
            format!("La rama local «{origen}» no existe: cámbiate a ella primero para crearla"),
        ));
    }
    exigir_sin_cambios(git, "fusionar")?;
    let rama = format!("refs/heads/{origen}");
    let s = git.ejecutar_sin_fallar(&["merge", "--no-ff", "--no-edit", &rama], None)?;
    if s.codigo == 0 {
        return Ok(Fusion {
            ya_actualizada: s.stdout.contains("Already up to date"),
        });
    }
    if s.stdout.contains("CONFLICT") || s.stdout.contains("Automatic merge failed") {
        git.ejecutar_sin_fallar(&["merge", "--abort"], None)?;
        return Err(dominio(
            "conflicto",
            format!(
                "Fusionar «{origen}» en «{destino}» produce conflictos. No se hizo ningún cambio: \
                 resuélvelos con tu editor o integra primero los cambios de «{destino}» en «{origen}»"
            ),
        ));
    }
    Err(ArgosError::GitFallo {
        codigo: s.codigo,
        mensaje: super::limpiar(&format!("{}\n{}", s.stderr, s.stdout)),
    })
}

/// Elimina una rama local con `-d`. Nunca fuerza.
pub fn eliminar_local(git: &Git, nombre: &str) -> Resultado<()> {
    validar_nombre_existente(git, nombre)?;
    if !existe_local(git, nombre)? {
        return Err(dominio(
            "rama_inexistente",
            format!("La rama local «{nombre}» no existe"),
        ));
    }
    if actual(git)?.as_deref() == Some(nombre) {
        return Err(dominio(
            "rama_actual",
            "No se puede eliminar la rama actual: cambia a otra antes",
        ));
    }
    let s = git.ejecutar_sin_fallar(&["branch", "-d", nombre], None)?;
    if s.codigo == 0 {
        return Ok(());
    }
    if s.stderr.contains("not fully merged") {
        return Err(dominio(
            "rama_no_fusionada",
            format!(
                "La rama «{nombre}» tiene commits que no están fusionados, y al eliminarla se perderían. \
                 Fusiónala primero. Argos no fuerza el borrado"
            ),
        ));
    }
    Err(ArgosError::GitFallo {
        codigo: s.codigo,
        mensaje: super::limpiar(&s.stderr),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::git::pruebas::repo_temporal;

    fn commit(git: &Git, archivo: &str, mensaje: &str) {
        std::fs::write(git.carpeta().join(archivo), mensaje).unwrap();
        git.ejecutar(&["add", "--", archivo]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", mensaje]).unwrap();
    }

    /// Repo con un remoto `origin` bare temporal y `main` publicada.
    fn con_origen() -> (tempfile::TempDir, tempfile::TempDir, Git) {
        let (t, git) = repo_temporal();
        let remoto = tempfile::TempDir::new().unwrap();
        let ruta = remoto.path().canonicalize().unwrap();
        Git::nuevo(&ruta)
            .ejecutar(&["init", "-q", "--bare", "-b", "main"])
            .unwrap();
        git.ejecutar(&["remote", "add", "origin", ruta.to_str().unwrap()])
            .unwrap();
        git.ejecutar(&["push", "-q", "-u", "origin", "main"])
            .unwrap();
        (t, remoto, git)
    }

    #[test]
    fn valida_los_nombres_nuevos() {
        let (_t, git) = repo_temporal();
        for bien in [
            "feature/RT-045-algo",
            "bugfix/x",
            "hotfix/a.b",
            "release/1.2",
            "chore/limpieza",
        ] {
            assert!(validar_nombre_nuevo(&git, bien).is_ok(), "{bien}");
        }
        for mal in [
            "",
            "-feature/x",
            "--delete",
            "feature/con espacio",
            "feature/",
            "main",
            "otro/x",
            "feature/a..b",
            "feature/x.lock/",
        ] {
            assert_eq!(
                validar_nombre_nuevo(&git, mal).unwrap_err().codigo(),
                "rama_invalida",
                "{mal}"
            );
        }
    }

    #[test]
    fn crea_cambia_y_renombra() {
        let (_t, git) = repo_temporal();
        crear(&git, "feature/uno", "main", false).unwrap();
        assert_eq!(actual(&git).unwrap().as_deref(), Some("main"));
        crear(&git, "feature/dos", "main", true).unwrap();
        assert_eq!(actual(&git).unwrap().as_deref(), Some("feature/dos"));
        cambiar(&git, "feature/uno").unwrap();
        assert_eq!(actual(&git).unwrap().as_deref(), Some("feature/uno"));
        renombrar(&git, "feature/dos", "feature/tres").unwrap();
        let nombres: Vec<_> = listar(&git)
            .unwrap()
            .into_iter()
            .map(|r| r.nombre)
            .collect();
        assert_eq!(nombres, ["feature/uno", "feature/tres", "main"]);
    }

    #[test]
    fn no_crea_duplicadas_ni_desde_un_origen_inexistente() {
        let (_t, git) = repo_temporal();
        crear(&git, "feature/uno", "main", false).unwrap();
        assert_eq!(
            crear(&git, "feature/uno", "main", false)
                .unwrap_err()
                .codigo(),
            "rama_existe"
        );
        assert_eq!(
            renombrar(&git, "feature/uno", "feature/uno")
                .unwrap_err()
                .codigo(),
            "rama_existe"
        );
        assert_eq!(
            crear(&git, "feature/x", "no-existe", false)
                .unwrap_err()
                .codigo(),
            "rama_inexistente"
        );
        assert_eq!(
            crear(&git, "feature/x", "--help", false)
                .unwrap_err()
                .codigo(),
            "rama_invalida"
        );
    }

    #[test]
    fn con_cambios_sin_guardar_no_cambia_de_rama() {
        let (_t, git) = repo_temporal();
        crear(&git, "feature/uno", "main", false).unwrap();
        std::fs::write(git.carpeta().join("README.md"), "modificado\n").unwrap();
        assert_eq!(
            cambiar(&git, "feature/uno").unwrap_err().codigo(),
            "cambios_locales"
        );
        assert_eq!(actual(&git).unwrap().as_deref(), Some("main"));
    }

    #[test]
    fn un_archivo_nuevo_sin_seguir_no_estorba() {
        let (_t, git) = repo_temporal();
        crear(&git, "feature/uno", "main", false).unwrap();
        std::fs::write(git.carpeta().join("nuevo.txt"), "x\n").unwrap();
        cambiar(&git, "feature/uno").unwrap();
    }

    #[test]
    fn cambiar_a_una_remota_crea_la_local_con_seguimiento() {
        let (_t, _r, git) = con_origen();
        crear(&git, "feature/x", "main", true).unwrap();
        commit(&git, "x.txt", "feat: x");
        git.ejecutar(&["push", "-q", "origin", "feature/x"])
            .unwrap();
        git.ejecutar(&["switch", "-q", "main"]).unwrap();
        git.ejecutar(&["branch", "-q", "-D", "feature/x"]).unwrap();
        git.ejecutar(&["fetch", "-q", "origin"]).unwrap();
        let ramas = listar(&git).unwrap();
        let x = ramas.iter().find(|r| r.nombre == "feature/x").unwrap();
        assert!(x.existe_remota && !x.existe_local);
        cambiar(&git, "feature/x").unwrap();
        assert_eq!(actual(&git).unwrap().as_deref(), Some("feature/x"));
        let upstream = git
            .ejecutar(&["rev-parse", "--abbrev-ref", "feature/x@{upstream}"])
            .unwrap();
        assert_eq!(upstream.stdout.trim(), "origin/feature/x");
    }

    #[test]
    fn lista_contadores_y_si_existe_en_origin() {
        let (_t, _r, git) = con_origen();
        commit(&git, "a.txt", "feat: a");
        crear(&git, "feature/local", "main", false).unwrap();
        let ramas = listar(&git).unwrap();
        let main = &ramas[0];
        assert_eq!(main.nombre, "main");
        assert!(main.actual && main.existe_local && main.existe_remota);
        assert_eq!((main.por_subir, main.por_bajar), (1, 0));
        let local = ramas.iter().find(|r| r.nombre == "feature/local").unwrap();
        assert!(local.existe_local && !local.existe_remota);
    }

    #[test]
    fn fusiona_con_un_commit_de_fusion() {
        let (_t, git) = repo_temporal();
        crear(&git, "feature/x", "main", true).unwrap();
        commit(&git, "x.txt", "feat: x");
        cambiar(&git, "main").unwrap();
        commit(&git, "m.txt", "feat: m");
        let f = fusionar(&git, "feature/x").unwrap();
        assert!(!f.ya_actualizada);
        let padres = git
            .ejecutar(&["rev-list", "--parents", "-n1", "HEAD"])
            .unwrap();
        assert_eq!(padres.stdout.split_whitespace().count(), 3);
        assert!(fusionar(&git, "feature/x").unwrap().ya_actualizada);
    }

    #[test]
    fn un_conflicto_cancela_la_fusion() {
        let (_t, git) = repo_temporal();
        crear(&git, "feature/x", "main", true).unwrap();
        commit(&git, "README.md", "version de la rama\n");
        cambiar(&git, "main").unwrap();
        commit(&git, "README.md", "version de main\n");
        let e = fusionar(&git, "feature/x").unwrap_err();
        assert_eq!(e.codigo(), "conflicto");
        assert!(!hay_cambios(&git).unwrap(), "el repo queda limpio");
        assert!(!git.carpeta().join(".git/MERGE_HEAD").exists());
    }

    #[test]
    fn eliminar_usa_d_y_explica_si_no_esta_fusionada() {
        let (_t, git) = repo_temporal();
        crear(&git, "feature/x", "main", true).unwrap();
        commit(&git, "x.txt", "feat: x");
        assert_eq!(
            eliminar_local(&git, "feature/x").unwrap_err().codigo(),
            "rama_actual"
        );
        cambiar(&git, "main").unwrap();
        let e = eliminar_local(&git, "feature/x").unwrap_err();
        assert_eq!(e.codigo(), "rama_no_fusionada");
        assert!(existe_local(&git, "feature/x").unwrap(), "no se borró");
        fusionar(&git, "feature/x").unwrap();
        eliminar_local(&git, "feature/x").unwrap();
        assert!(!existe_local(&git, "feature/x").unwrap());
    }

    #[test]
    fn interpreta_el_seguimiento() {
        assert_eq!(analizar_seguimiento(""), (0, 0));
        assert_eq!(analizar_seguimiento("ahead 3"), (3, 0));
        assert_eq!(analizar_seguimiento("behind 2"), (0, 2));
        assert_eq!(analizar_seguimiento("ahead 1, behind 4"), (1, 4));
        assert_eq!(analizar_seguimiento("gone"), (0, 0));
    }
}
