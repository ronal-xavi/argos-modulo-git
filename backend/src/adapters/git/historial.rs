//! Lote H: historial de commits y detalle de un commit, sobre `super::Git`.
//!
//! `log` devuelve los commits en orden topológico (los hijos antes que sus
//! padres) para que la interfaz pueda dibujar el grafo por carriles. `detalle`
//! y `diff_archivo` leen un commit; los archivos protegidos aparecen en la
//! lista pero su diff nunca se lee.

use super::Git;
use crate::domain::protegidos::es_protegido;
use crate::error::{ArgosError, Resultado};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// Solo el índice del último commit, sin mensajes ni contenido de archivos.
// Las abreviaturas siempre se vuelven a resolver en el repositorio.
struct IndiceCommit {
    raiz: std::path::PathBuf,
    hash: String,
    padre: Option<String>,
    archivos: Vec<ArchivoCommit>,
    creado: Instant,
}

static ULTIMO: Mutex<Option<Arc<IndiceCommit>>> = Mutex::new(None);

fn indice_reciente(git: &Git, hash: &str) -> Option<Arc<IndiceCommit>> {
    let guardia = ULTIMO.lock().ok()?;
    guardia
        .as_ref()
        .filter(|i| {
            i.raiz == git.carpeta && i.hash == hash && i.creado.elapsed() < Duration::from_secs(300)
        })
        .cloned()
}

const SEP_CAMPO: char = '\u{1f}';
const SEP_REGISTRO: char = '\u{1e}';
/// Tope de commits por página.
pub const MAX_PAGINA: usize = 500;
/// Tope de bytes de diff de un archivo que se envía a la interfaz.
const MAX_DIFF: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TipoRef {
    Local,
    Remota,
    Etiqueta,
    /// `HEAD` suelto (sin rama).
    Head,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RefCommit {
    pub nombre: String,
    pub tipo: TipoRef,
    /// `true` si es la rama sobre la que está `HEAD`.
    pub actual: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub hash: String,
    pub abrev: String,
    pub padres: Vec<String>,
    pub autor: String,
    /// Fecha del autor en ISO 8601.
    pub fecha: String,
    pub asunto: String,
    pub refs: Vec<RefCommit>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PaginaLog {
    pub commits: Vec<Commit>,
    pub hay_mas: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArchivoCommit {
    pub ruta: String,
    pub ruta_anterior: Option<String>,
    /// `M`, `A`, `D` o `R`.
    pub estado: String,
    pub protegido: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DetalleCommit {
    pub commit: Commit,
    pub cuerpo: String,
    pub archivos: Vec<ArchivoCommit>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiffArchivo {
    pub ruta: String,
    pub diff: String,
    pub binario: bool,
    pub truncado: bool,
}

/// Una página del historial. `desde` es cuántos commits se saltan (los ya
/// cargados). Un repositorio sin commits devuelve una página vacía.
pub fn log(git: &Git, todas: bool, desde: usize, limite: usize) -> Resultado<PaginaLog> {
    let limite = limite.clamp(1, MAX_PAGINA);
    if !todas && !tiene_commits(git)? {
        return Ok(PaginaLog {
            commits: vec![],
            hay_mas: false,
        });
    }
    let formato = format!(
        "--format=%H{SEP_CAMPO}%P{SEP_CAMPO}%an{SEP_CAMPO}%aI{SEP_CAMPO}%s{SEP_CAMPO}%D{SEP_REGISTRO}"
    );
    let saltar = format!("--skip={desde}");
    let maximo = format!("--max-count={}", limite + 1);
    let mut args = vec![
        "log",
        "--topo-order",
        "--decorate=full",
        "--no-color",
        &formato,
        &saltar,
        &maximo,
    ];
    if todas {
        args.extend(["--exclude=refs/stash", "--all"]);
    } else {
        args.push("HEAD");
    }
    args.push("--");
    let salida = git.ejecutar(&args)?;
    let mut commits: Vec<Commit> = salida
        .stdout
        .split(SEP_REGISTRO)
        .filter_map(analizar_commit)
        .collect();
    let hay_mas = commits.len() > limite;
    commits.truncate(limite);
    Ok(PaginaLog { commits, hay_mas })
}

fn tiene_commits(git: &Git) -> Resultado<bool> {
    let salida = git.ejecutar_sin_fallar(&["rev-parse", "--verify", "--quiet", "HEAD"], None)?;
    match salida.codigo {
        0 => Ok(true),
        1 if salida.stderr.trim().is_empty() => Ok(false),
        _ => Err(crate::error::ArgosError::GitFallo {
            codigo: salida.codigo,
            mensaje: "No se pudo leer HEAD. Comprueba el acceso al repositorio.".to_string(),
        }),
    }
}

fn analizar_commit(registro: &str) -> Option<Commit> {
    let registro = registro.trim_matches(['\n', '\r']);
    if registro.is_empty() {
        return None;
    }
    let mut campos = registro.splitn(6, SEP_CAMPO);
    let hash = campos.next()?.to_string();
    let padres = campos
        .next()?
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let autor = campos.next()?.to_string();
    let fecha = campos.next()?.to_string();
    let asunto = campos.next()?.to_string();
    let refs = analizar_refs(campos.next().unwrap_or(""));
    Some(Commit {
        abrev: hash.chars().take(7).collect(),
        hash,
        padres,
        autor,
        fecha,
        asunto,
        refs,
    })
}

/// Interpreta `%D` con `--decorate=full`: `HEAD -> refs/heads/main, refs/remotes/origin/main, tag: refs/tags/v1`.
fn analizar_refs(texto: &str) -> Vec<RefCommit> {
    let mut refs = Vec::new();
    for parte in texto.split(", ").map(str::trim).filter(|p| !p.is_empty()) {
        if parte == "HEAD" {
            refs.push(RefCommit {
                nombre: "HEAD".into(),
                tipo: TipoRef::Head,
                actual: true,
            });
        } else if let Some(rama) = parte
            .strip_prefix("HEAD -> ")
            .and_then(|r| r.strip_prefix("refs/heads/"))
        {
            refs.push(RefCommit {
                nombre: rama.into(),
                tipo: TipoRef::Local,
                actual: true,
            });
        } else if let Some(rama) = parte.strip_prefix("refs/heads/") {
            refs.push(RefCommit {
                nombre: rama.into(),
                tipo: TipoRef::Local,
                actual: false,
            });
        } else if let Some(rama) = parte.strip_prefix("refs/remotes/") {
            // `origin/HEAD` es un alias que solo estorba en la lista.
            if !rama.ends_with("/HEAD") {
                refs.push(RefCommit {
                    nombre: rama.into(),
                    tipo: TipoRef::Remota,
                    actual: false,
                });
            }
        } else if let Some(etiqueta) = parte
            .strip_prefix("tag: ")
            .map(|t| t.strip_prefix("refs/tags/").unwrap_or(t))
        {
            refs.push(RefCommit {
                nombre: etiqueta.into(),
                tipo: TipoRef::Etiqueta,
                actual: false,
            });
        }
    }
    refs
}

/// Un hash válido: solo hexadecimal, nunca algo que Git tome como opción.
pub fn validar_hash(hash: &str) -> Resultado<()> {
    let ok = (7..=64).contains(&hash.len()) && hash.chars().all(|c| c.is_ascii_hexdigit());
    if ok {
        Ok(())
    } else {
        Err(ArgosError::Dominio {
            codigo: "hash_invalido",
            mensaje: "El identificador del commit no es válido".into(),
        })
    }
}

/// Resuelve el hash a la forma completa comprobando que sea un commit del repo.
fn resolver(git: &Git, hash: &str) -> Resultado<String> {
    validar_hash(hash)?;
    let objetivo = format!("{hash}^{{commit}}");
    let s = git.ejecutar_sin_fallar(&["rev-parse", "--verify", "--quiet", &objetivo], None)?;
    let completo = s.stdout.trim().to_string();
    if s.codigo != 0 || completo.is_empty() {
        return Err(ArgosError::Dominio {
            codigo: "commit_desconocido",
            mensaje: "Ese commit no existe en el repositorio".into(),
        });
    }
    Ok(completo)
}

/// Autor, mensaje completo y archivos de un commit. Si es una fusión, los
/// archivos se comparan con el primer padre.
pub fn detalle(git: &Git, hash: &str) -> Resultado<DetalleCommit> {
    let completo = resolver(git, hash)?;
    let formato = format!(
        "--format=%H{SEP_CAMPO}%P{SEP_CAMPO}%an{SEP_CAMPO}%aI{SEP_CAMPO}%s{SEP_CAMPO}%D{SEP_CAMPO}%b"
    );
    let s = git.ejecutar(&[
        "show",
        "--no-patch",
        "--decorate=full",
        "--no-color",
        &formato,
        &completo,
        "--",
    ])?;
    let texto = s.stdout.trim_end_matches(['\n', '\r']);
    let campos: Vec<&str> = texto.splitn(7, SEP_CAMPO).collect();
    let commit = (campos.len() == 7)
        .then(|| analizar_commit(&campos[..6].join(&SEP_CAMPO.to_string())))
        .flatten()
        .ok_or_else(|| ArgosError::GitFallo {
            codigo: 0,
            mensaje: "No se pudo leer el commit".into(),
        })?;
    let cuerpo = campos[6].trim().to_string();
    let archivos = archivos_del_commit(git, &commit)?;
    if archivos.len() <= 10000 {
        let indice = Arc::new(IndiceCommit {
            raiz: git.carpeta.clone(),
            hash: commit.hash.clone(),
            padre: commit.padres.first().cloned(),
            archivos: archivos.clone(),
            creado: Instant::now(),
        });
        if let Ok(mut ultimo) = ULTIMO.lock() {
            *ultimo = Some(indice);
        }
    }
    Ok(DetalleCommit {
        commit,
        cuerpo,
        archivos,
    })
}

fn archivos_del_commit(git: &Git, commit: &Commit) -> Resultado<Vec<ArchivoCommit>> {
    let mut args = vec![
        "diff-tree",
        "-r",
        "-M",
        "--no-commit-id",
        "--name-status",
        "-z",
        "--no-ext-diff",
    ];
    match commit.padres.first() {
        Some(padre) => args.push(padre),
        None => args.push("--root"),
    }
    args.push(&commit.hash);
    let s = git.ejecutar(&args)?;
    let mut archivos = Vec::new();
    let mut partes = s.stdout.split('\0').filter(|p| !p.is_empty());
    while let Some(codigo) = partes.next() {
        let letra = codigo.chars().next().unwrap_or('M');
        let (ruta, anterior) = match letra {
            'R' | 'C' => {
                let origen = partes.next().unwrap_or("").to_string();
                let destino = partes.next().unwrap_or("").to_string();
                (destino, Some(origen))
            }
            _ => (partes.next().unwrap_or("").to_string(), None),
        };
        if ruta.is_empty() {
            continue;
        }
        let estado = match letra {
            'A' | 'C' => "A",
            'D' => "D",
            'R' => "R",
            _ => "M",
        };
        let protegido =
            nombre_protegido(&ruta) || anterior.as_deref().is_some_and(nombre_protegido);
        archivos.push(ArchivoCommit {
            ruta,
            ruta_anterior: anterior,
            estado: estado.into(),
            protegido,
        });
    }
    Ok(archivos)
}

fn nombre_protegido(ruta: &str) -> bool {
    es_protegido(ruta.rsplit('/').next().unwrap_or(ruta))
}

/// Diff de un archivo de un commit. Falla con `protegido` si el archivo lo
/// está, y con `no_encontrado` si el commit no lo toca.
pub fn diff_archivo(git: &Git, hash: &str, ruta: &str) -> Resultado<DiffArchivo> {
    let reciente = indice_reciente(git, hash);
    let completo;
    let (id, padre, archivos) = if let Some(i) = &reciente {
        (&i.hash, i.padre.as_ref(), &i.archivos)
    } else {
        completo = detalle(git, hash)?;
        (
            &completo.commit.hash,
            completo.commit.padres.first(),
            &completo.archivos,
        )
    };
    let archivo = archivos
        .iter()
        .find(|a| a.ruta == ruta)
        .ok_or_else(|| ArgosError::Dominio {
            codigo: "archivo_desconocido",
            mensaje: "Ese archivo no forma parte del commit".into(),
        })?;
    if archivo.protegido {
        return Err(ArgosError::Protegido(
            ruta.rsplit('/').next().unwrap_or(ruta).to_string(),
        ));
    }
    let mut args = vec![
        "--literal-pathspecs",
        "diff-tree",
        "-p",
        "-M",
        "-U3",
        "--no-commit-id",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
    ];
    match padre {
        Some(padre) => args.push(padre),
        None => args.push("--root"),
    }
    args.push(id);
    args.push("--");
    args.push(&archivo.ruta);
    if let Some(anterior) = &archivo.ruta_anterior {
        args.push(anterior);
    }
    let s = git.ejecutar(&args)?;
    let binario = s.stdout.contains("\nBinary files ") || s.stdout.starts_with("Binary files ");
    let mut diff = s.stdout;
    let truncado = diff.len() > MAX_DIFF;
    if truncado {
        let mut corte = MAX_DIFF;
        while !diff.is_char_boundary(corte) {
            corte -= 1;
        }
        diff.truncate(corte);
    }
    Ok(DiffArchivo {
        ruta: archivo.ruta.clone(),
        diff: if binario { String::new() } else { diff },
        binario,
        truncado,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::git::pruebas::repo_temporal;

    fn commit(git: &Git, archivo: &str, contenido: &str, mensaje: &str) {
        let ruta = git.carpeta().join(archivo);
        if let Some(c) = ruta.parent() {
            std::fs::create_dir_all(c).unwrap();
        }
        std::fs::write(ruta, contenido).unwrap();
        git.ejecutar(&["add", "--", archivo]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", mensaje]).unwrap();
    }

    #[test]
    fn lista_los_commits_del_mas_nuevo_al_mas_viejo() {
        let (_t, git) = repo_temporal();
        commit(&git, "a.txt", "uno\n", "feat: segundo");
        commit(&git, "b.txt", "dos\n", "feat: tercero");
        let pagina = log(&git, false, 0, 50).unwrap();
        let asuntos: Vec<_> = pagina.commits.iter().map(|c| c.asunto.as_str()).collect();
        assert_eq!(
            asuntos,
            ["feat: tercero", "feat: segundo", "feat: commit inicial"]
        );
        assert!(!pagina.hay_mas);
        let primero = &pagina.commits[0];
        assert_eq!(primero.padres, vec![pagina.commits[1].hash.clone()]);
        assert_eq!(primero.abrev.len(), 7);
        assert_eq!(primero.autor, "Prueba");
        assert_eq!(
            primero.refs,
            vec![RefCommit {
                nombre: "main".into(),
                tipo: TipoRef::Local,
                actual: true
            }]
        );
    }

    #[test]
    fn pagina_con_desde_y_limite() {
        let (_t, git) = repo_temporal();
        for i in 0..5 {
            commit(&git, "a.txt", &format!("{i}\n"), &format!("cambio {i}"));
        }
        let primera = log(&git, false, 0, 2).unwrap();
        assert_eq!(primera.commits.len(), 2);
        assert!(primera.hay_mas);
        let segunda = log(&git, false, 2, 2).unwrap();
        assert_eq!(segunda.commits[0].asunto, "cambio 2");
        assert!(segunda.hay_mas);
        let tercera = log(&git, false, 4, 2).unwrap();
        assert_eq!(tercera.commits.len(), 2);
        assert!(!tercera.hay_mas);
    }

    #[test]
    fn todas_incluye_otras_ramas_y_solo_actual_no() {
        let (_t, git) = repo_temporal();
        git.ejecutar(&["switch", "-q", "-c", "feature/x"]).unwrap();
        commit(&git, "x.txt", "x\n", "feat: en la rama");
        git.ejecutar(&["switch", "-q", "main"]).unwrap();
        commit(&git, "m.txt", "m\n", "feat: en main");
        let todas = log(&git, true, 0, 50).unwrap();
        assert_eq!(todas.commits.len(), 3);
        let actual = log(&git, false, 0, 50).unwrap();
        assert_eq!(actual.commits.len(), 2);
        let rama = todas
            .commits
            .iter()
            .find(|c| c.asunto == "feat: en la rama")
            .unwrap();
        assert_eq!(rama.refs[0].nombre, "feature/x");
        assert!(!rama.refs[0].actual);
    }

    #[test]
    fn una_fusion_tiene_dos_padres() {
        let (_t, git) = repo_temporal();
        git.ejecutar(&["switch", "-q", "-c", "feature/x"]).unwrap();
        commit(&git, "x.txt", "x\n", "feat: en la rama");
        git.ejecutar(&["switch", "-q", "main"]).unwrap();
        commit(&git, "m.txt", "m\n", "feat: en main");
        git.ejecutar(&["merge", "-q", "--no-ff", "--no-edit", "feature/x"])
            .unwrap();
        let pagina = log(&git, true, 0, 50).unwrap();
        assert_eq!(pagina.commits[0].padres.len(), 2);
        assert_eq!(pagina.commits.len(), 4);
    }

    #[test]
    fn un_repo_sin_commits_devuelve_una_pagina_vacia() {
        let tmp = tempfile::TempDir::new().unwrap();
        let git = Git::nuevo(tmp.path().canonicalize().unwrap());
        git.ejecutar(&["init", "-q", "-b", "main"]).unwrap();
        assert!(log(&git, false, 0, 10).unwrap().commits.is_empty());
        assert!(log(&git, true, 0, 10).unwrap().commits.is_empty());
    }

    #[test]
    fn no_incluye_el_stash_en_todas_las_ramas() {
        let (_t, git) = repo_temporal();
        std::fs::write(git.carpeta().join("README.md"), "cambio\n").unwrap();
        git.ejecutar(&["stash", "push", "-q"]).unwrap();
        let pagina = log(&git, true, 0, 50).unwrap();
        assert_eq!(pagina.commits.len(), 1);
    }

    #[test]
    fn detalle_lista_archivos_y_marca_los_protegidos() {
        let (_t, git) = repo_temporal();
        std::fs::write(git.carpeta().join("a.txt"), "uno\n").unwrap();
        std::fs::write(git.carpeta().join(".env.sonar"), "TOKEN=secreto\n").unwrap();
        git.ejecutar(&["add", "-f", "--", "a.txt", ".env.sonar"])
            .unwrap();
        git.ejecutar(&["commit", "-q", "-m", "feat: con secreto\n\nCuerpo largo"])
            .unwrap();
        let hash = log(&git, false, 0, 1).unwrap().commits[0].hash.clone();
        let d = detalle(&git, &hash[..10]).unwrap();
        assert_eq!(d.commit.hash, hash);
        assert_eq!(d.cuerpo, "Cuerpo largo");
        assert_eq!(d.archivos.len(), 2);
        let env = d.archivos.iter().find(|a| a.ruta == ".env.sonar").unwrap();
        assert!(env.protegido);
        assert_eq!(env.estado, "A");
        assert!(
            !d.archivos
                .iter()
                .find(|a| a.ruta == "a.txt")
                .unwrap()
                .protegido
        );
    }

    #[test]
    fn el_diff_de_un_archivo_protegido_nunca_se_lee() {
        let (_t, git) = repo_temporal();
        std::fs::write(git.carpeta().join(".env.sonar"), "TOKEN=secreto\n").unwrap();
        git.ejecutar(&["add", "-f", "--", ".env.sonar"]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", "chore: env"]).unwrap();
        let hash = log(&git, false, 0, 1).unwrap().commits[0].hash.clone();
        let e = diff_archivo(&git, &hash, ".env.sonar").unwrap_err();
        assert_eq!(e.codigo(), "protegido");
        assert!(!e.to_string().contains("secreto"));
    }

    #[test]
    fn el_diff_de_un_archivo_normal_trae_las_lineas() {
        let (_t, git) = repo_temporal();
        commit(&git, "src/a.txt", "uno\ndos\n", "feat: a");
        let hash = log(&git, false, 0, 1).unwrap().commits[0].hash.clone();
        let d = diff_archivo(&git, &hash, "src/a.txt").unwrap();
        assert!(d.diff.contains("+uno"));
        assert!(d.diff.contains("+dos"));
        assert!(!d.binario);
    }

    #[test]
    fn el_primer_commit_se_compara_con_el_vacio() {
        let (_t, git) = repo_temporal();
        let hash = log(&git, false, 0, 1).unwrap().commits[0].hash.clone();
        let d = detalle(&git, &hash).unwrap();
        assert_eq!(d.archivos[0].ruta, "README.md");
        assert_eq!(d.archivos[0].estado, "A");
    }

    #[test]
    fn detecta_renombres_y_borrados() {
        let (_t, git) = repo_temporal();
        commit(
            &git,
            "a.txt",
            "contenido largo\nlinea dos\nlinea tres\n",
            "feat: a",
        );
        git.ejecutar(&["mv", "a.txt", "b.txt"]).unwrap();
        git.ejecutar(&["rm", "-q", "README.md"]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", "refactor: mover"])
            .unwrap();
        let hash = log(&git, false, 0, 1).unwrap().commits[0].hash.clone();
        let d = detalle(&git, &hash).unwrap();
        let r = d.archivos.iter().find(|a| a.estado == "R").unwrap();
        assert_eq!(r.ruta, "b.txt");
        assert_eq!(r.ruta_anterior.as_deref(), Some("a.txt"));
        assert!(
            d.archivos
                .iter()
                .any(|a| a.estado == "D" && a.ruta == "README.md")
        );
    }

    #[test]
    fn rechaza_hashes_raros_y_archivos_ajenos() {
        let (_t, git) = repo_temporal();
        for malo in ["--output=/tmp/x", "HEAD", "zzzzzzz", "abc"] {
            assert_eq!(detalle(&git, malo).unwrap_err().codigo(), "hash_invalido");
        }
        let desconocido = "0".repeat(40);
        assert_eq!(
            detalle(&git, &desconocido).unwrap_err().codigo(),
            "commit_desconocido"
        );
        let hash = log(&git, false, 0, 1).unwrap().commits[0].hash.clone();
        assert_eq!(
            diff_archivo(&git, &hash, "../etc/passwd")
                .unwrap_err()
                .codigo(),
            "archivo_desconocido"
        );
    }

    #[test]
    fn interpreta_las_referencias() {
        let refs = analizar_refs(
            "HEAD -> refs/heads/main, refs/remotes/origin/main, refs/remotes/origin/HEAD, tag: refs/tags/v1, refs/heads/feature/x",
        );
        let nombres: Vec<_> = refs.iter().map(|r| (r.nombre.as_str(), r.tipo)).collect();
        assert_eq!(
            nombres,
            [
                ("main", TipoRef::Local),
                ("origin/main", TipoRef::Remota),
                ("v1", TipoRef::Etiqueta),
                ("feature/x", TipoRef::Local),
            ]
        );
        assert!(refs[0].actual);
    }
}
