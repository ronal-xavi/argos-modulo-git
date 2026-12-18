//! Estado del índice y del árbol de trabajo.
use super::Git;
use crate::adapters::fs::rutas;
use crate::domain::protegidos::es_protegido;
use crate::error::{ArgosError, Resultado};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

#[derive(Debug, Serialize)]
pub struct Estado {
    pub rama: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub archivos: Vec<Archivo>,
    /// `user.name` de Git para este repo. Solo lo llena [`estado_detallado`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usuario: Option<String>,
    /// El repo aún no tiene commits (`# branch.oid (initial)`).
    #[serde(skip)]
    sin_commits: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Archivo {
    pub ruta: String,
    pub estado: char,
    pub staged: bool,
    pub protegido: bool,
    /// Líneas agregadas y quitadas. Sin cifras: binarios, protegidos, conflictos
    /// o fuera de [`estado_detallado`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agregadas: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quitadas: Option<u32>,
    #[serde(skip)]
    origen: Option<String>,
}

pub fn estado(git: &Git) -> Resultado<Estado> {
    interpretar_estado(&salida_estado(git)?)
}

fn interpretar_estado(salida: &str) -> Resultado<Estado> {
    if !salida.ends_with('\0') {
        return Err(estado_invalido());
    }
    let mut estado = Estado {
        rama: None,
        ahead: 0,
        behind: 0,
        archivos: Vec::new(),
        usuario: None,
        sin_commits: false,
    };
    let mut registros = salida.split_terminator('\0');
    while let Some(registro) = registros.next() {
        if registro == "# branch.oid (initial)" {
            estado.sin_commits = true;
        } else if let Some(rama) = registro.strip_prefix("# branch.head ") {
            estado.rama = (rama != "(detached)").then(|| rama.to_string());
        } else if let Some(divergencia) = registro.strip_prefix("# branch.ab ") {
            let (ahead, behind) = divergencia.split_once(' ').ok_or_else(estado_invalido)?;
            estado.ahead = ahead
                .trim_start_matches('+')
                .parse()
                .map_err(|_| estado_invalido())?;
            estado.behind = behind
                .trim_start_matches('-')
                .parse()
                .map_err(|_| estado_invalido())?;
        } else if let Some(ruta) = registro.strip_prefix("? ") {
            agregar(&mut estado, ruta, None, '?', false);
        } else {
            let campos = match registro.as_bytes().first() {
                Some(b'1') => 9,
                Some(b'2') => 10,
                Some(b'u') => 11,
                Some(b'#') => continue,
                _ => return Err(estado_invalido()),
            };
            let partes: Vec<_> = registro.splitn(campos, ' ').collect();
            let ruta = partes.get(campos - 1).ok_or_else(estado_invalido)?;
            let origen = if campos == 10 {
                Some(registros.next().ok_or_else(estado_invalido)?)
            } else {
                None
            };
            if campos == 11 {
                agregar(&mut estado, ruta, origen, 'U', false);
            } else {
                for (i, marca) in partes[1].chars().enumerate() {
                    if marca != '.' {
                        let marca = match marca {
                            'C' => 'R',
                            'T' => 'M',
                            otra => otra,
                        };
                        agregar(&mut estado, ruta, origen, marca, i == 0);
                    }
                }
            }
        }
    }
    Ok(estado)
}

fn agregar(estado: &mut Estado, ruta: &str, origen: Option<&str>, marca: char, staged: bool) {
    estado.archivos.push(Archivo {
        ruta: ruta.into(),
        estado: marca,
        staged,
        protegido: protegido(ruta) || origen.is_some_and(protegido),
        agregadas: None,
        quitadas: None,
        origen: origen.filter(|_| marca == 'R').map(str::to_string),
    });
}

/// Tope de archivos nuevos cuyas líneas se cuentan leyendo el disco.
const MAX_NUEVOS_CONTADOS: usize = 500;

/// Como [`estado`], con las cifras `+a −d` de cada archivo y el usuario de Git.
/// Lo pide la interfaz; el commit y las marcas del árbol no necesitan esas cifras.
/// Si Git no puede dar las cifras, el estado se entrega sin ellas.
///
/// Con `solo`, las cifras se calculan únicamente para esas rutas y no se lee el
/// usuario: tras marcar archivos, la interfaz reutiliza las cifras del resto
/// (en un repo con cientos de cambios, `numstat` completo pasa de 200 ms).
pub fn estado_detallado(git: &Git, solo: Option<&[String]>) -> Resultado<Estado> {
    let indice = huella_indice(git.carpeta());
    let pide = |ruta: &str| solo.is_none_or(|rutas| rutas.iter().any(|r| r == ruta));
    // Los comandos de Git son independientes: se lanzan a la vez. Las líneas de
    // los archivos nuevos se cuentan mientras corre el `numstat` del árbol.
    let (estado, nuevas, pendientes, incluidas, usuario) = std::thread::scope(|hilos| {
        let pendientes = hilos.spawn(|| cifras(git, false, solo));
        let incluidas = hilos.spawn(|| cifras(git, true, solo));
        let usuario = hilos.spawn(|| match solo {
            Some(_) => Ok(None),
            None => usuario(git),
        });
        let estado = estado(git);
        let mut nuevas = HashMap::new();
        if let Ok(estado) = &estado {
            let mut carpetas = HashMap::new();
            for archivo in estado
                .archivos
                .iter()
                .filter(|a| a.estado == '?' && !a.protegido && pide(&a.ruta))
                .take(MAX_NUEVOS_CONTADOS)
            {
                let cifra = lineas_nuevas(git, &archivo.ruta, &mut carpetas);
                nuevas.insert(archivo.ruta.clone(), cifra);
            }
        }
        (
            estado,
            nuevas,
            pendientes.join().unwrap_or_else(|_| Ok(HashMap::new())),
            incluidas.join().unwrap_or_else(|_| Ok(HashMap::new())),
            usuario.join().unwrap_or(Ok(None)),
        )
    });
    let (mut estado, pendientes, incluidas) = (estado?, pendientes?, incluidas?);
    for archivo in &mut estado.archivos {
        if archivo.protegido || archivo.estado == 'U' || !pide(&archivo.ruta) {
            continue;
        }
        let cifra = match (archivo.estado, archivo.staged) {
            ('?', _) => nuevas.get(&archivo.ruta).copied().flatten(),
            (_, true) => incluidas.get(&archivo.ruta).copied().flatten(),
            (_, false) => pendientes.get(&archivo.ruta).copied().flatten(),
        };
        if let Some((agregadas, quitadas)) = cifra {
            archivo.agregadas = Some(agregadas);
            archivo.quitadas = Some(quitadas);
        }
    }
    estado.usuario = usuario?;
    recordar(git, indice, &estado);
    Ok(estado)
}

/// Último estado de cada repo (por carpeta), para que el diff de un archivo no
/// repita `git status`: la marca, el origen de un renombre y si está preparado
/// en parte salen de aquí. Vale mientras el índice no cambie (`huella_indice`).
struct Instantanea {
    /// Orden de llegada, para olvidar la más vieja al llegar al tope.
    orden: u64,
    indice: [i64; 5],
    sin_commits: bool,
    archivos: Vec<Archivo>,
}

/// Unos pocos repos a la vez: al llegar a este tope se olvida el más viejo.
const MAX_INSTANTANEAS: usize = 32;

static ULTIMOS: LazyLock<Mutex<HashMap<PathBuf, Instantanea>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Inodo, tamaño y fechas del archivo del índice. Git lo reescribe entero (con
/// un archivo de bloqueo y un renombre) al preparar, hacer commit, stash o
/// cambiar de rama. `None` si no se puede leer (no se guarda nada).
fn huella_indice(carpeta: &Path) -> Option<[i64; 5]> {
    use std::os::unix::fs::MetadataExt;
    let punto_git = carpeta.join(".git");
    let indice = if punto_git.symlink_metadata().ok()?.is_dir() {
        punto_git.join("index")
    } else {
        // Worktree o submódulo: `.git` es un archivo con `gitdir: <carpeta>`.
        let texto = std::fs::read_to_string(&punto_git).ok()?;
        carpeta
            .join(texto.strip_prefix("gitdir:")?.trim())
            .join("index")
    };
    let meta = indice.metadata().ok()?;
    Some([
        meta.ino() as i64,
        meta.len() as i64,
        meta.mtime(),
        meta.mtime_nsec(),
        meta.ctime_nsec(),
    ])
}

fn recordar(git: &Git, indice: Option<[i64; 5]>, estado: &Estado) {
    let Ok(mut ultimos) = ULTIMOS.lock() else {
        return;
    };
    let carpeta = git.carpeta().to_path_buf();
    let Some(indice) = indice.filter(|i| huella_indice(git.carpeta()).as_ref() == Some(i)) else {
        ultimos.remove(&carpeta);
        return;
    };
    if ultimos.len() >= MAX_INSTANTANEAS
        && !ultimos.contains_key(&carpeta)
        && let Some(vieja) = ultimos
            .iter()
            .min_by_key(|(_, i)| i.orden)
            .map(|(c, _)| c.clone())
    {
        ultimos.remove(&vieja);
    }
    let orden = ultimos.values().map(|i| i.orden + 1).max().unwrap_or(0);
    ultimos.insert(
        carpeta,
        Instantanea {
            orden,
            indice,
            sin_commits: estado.sin_commits,
            archivos: estado.archivos.clone(),
        },
    );
}

/// El último estado del repo, si el índice sigue igual que entonces.
fn ultimo_estado(git: &Git) -> Option<Estado> {
    let mut ultimos = ULTIMOS.lock().ok()?;
    let previo = ultimos.get(git.carpeta())?;
    if huella_indice(git.carpeta()) != Some(previo.indice) {
        ultimos.remove(git.carpeta());
        return None;
    }
    Some(Estado {
        rama: None,
        ahead: 0,
        behind: 0,
        archivos: previo.archivos.clone(),
        usuario: None,
        sin_commits: previo.sin_commits,
    })
}

/// `git diff --numstat` del árbol de trabajo o del índice. Un binario queda en `None`.
fn cifras(
    git: &Git,
    staged: bool,
    solo: Option<&[String]>,
) -> Resultado<HashMap<String, Option<(u32, u32)>>> {
    let mut args = vec![
        "--literal-pathspecs",
        "diff",
        "--numstat",
        "-z",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-relative",
        "--find-renames=100%",
    ];
    if staged {
        args.push("--cached");
    }
    if let Some(rutas) = solo {
        if rutas.is_empty() {
            return Ok(HashMap::new());
        }
        args.push("--");
        args.extend(rutas.iter().map(String::as_str));
    }
    let salida = git.ejecutar_sin_fallar(&args, None)?;
    Ok(if salida.codigo == 0 {
        interpretar_numstat(&salida.stdout)
    } else {
        HashMap::new()
    })
}

/// Cada registro es `a\td\truta\0`; un renombre deja la ruta vacía y sigue con
/// `origen\0destino\0`. Un binario trae `-` en lugar de cifras.
pub(super) fn interpretar_numstat(salida: &str) -> HashMap<String, Option<(u32, u32)>> {
    let mut mapa = HashMap::new();
    let mut partes = salida.split('\0');
    while let Some(registro) = partes.next() {
        let mut campos = registro.splitn(3, '\t');
        let (Some(agregadas), Some(quitadas), Some(ruta)) =
            (campos.next(), campos.next(), campos.next())
        else {
            continue;
        };
        let ruta = if ruta.is_empty() {
            let (Some(_origen), Some(destino)) = (partes.next(), partes.next()) else {
                break;
            };
            destino
        } else {
            ruta
        };
        let cifra = agregadas.parse().ok().zip(quitadas.parse().ok());
        mapa.insert(ruta.to_string(), cifra);
    }
    mapa
}

/// Líneas de un archivo sin seguimiento. Sin cifras: enlaces, carpetas,
/// archivos grandes o binarios. Cada carpeta se valida una sola vez (`carpetas`):
/// el archivo no es un enlace, así que solo su carpeta podría salir del repo.
fn lineas_nuevas(
    git: &Git,
    ruta: &str,
    carpetas: &mut HashMap<std::path::PathBuf, bool>,
) -> Option<(u32, u32)> {
    use std::path::Component;
    let relativa = Path::new(ruta);
    if relativa
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return None;
    }
    let padre = relativa.parent().unwrap_or(Path::new(""));
    let dentro = *carpetas.entry(padre.to_path_buf()).or_insert_with(|| {
        git.carpeta()
            .join(padre)
            .canonicalize()
            .is_ok_and(|c| c.starts_with(git.carpeta()))
    });
    let camino = git.carpeta().join(relativa);
    let meta = camino.symlink_metadata().ok()?;
    if !dentro || !meta.is_file() || meta.len() > LIMITE_DIFF {
        return None;
    }
    let datos = std::fs::read(camino).ok()?;
    if datos.contains(&0) {
        return None;
    }
    let saltos = datos.iter().filter(|b| **b == b'\n').count();
    let lineas = saltos + usize::from(datos.last().is_some_and(|b| *b != b'\n'));
    Some((u32::try_from(lineas).ok()?, 0))
}

/// `user.name` de Git visto desde el repo (local o global). Vacío o sin configurar: `None`.
fn usuario(git: &Git) -> Resultado<Option<String>> {
    let salida = git.ejecutar_sin_fallar(&["config", "--get", "user.name"], None)?;
    let nombre: String = salida
        .stdout
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(100)
        .collect();
    Ok((salida.codigo == 0 && !nombre.is_empty()).then_some(nombre))
}

pub fn protegido(ruta: &str) -> bool {
    Path::new(ruta)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|nombre| {
            nombre.to_ascii_lowercase().starts_with(".env") || es_protegido(nombre)
        })
}

fn estado_invalido() -> ArgosError {
    ArgosError::Dominio {
        codigo: "estado_invalido",
        mensaje: "Git devolvió un estado incompleto".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::git::pruebas::repo_temporal;
    use std::fs;

    #[test]
    fn lee_nuevos_modificados_eliminados_renombrados_y_head_suelto() {
        let (_tmp, git) = repo_temporal();
        assert!(estado(&git).unwrap().archivos.is_empty());
        for ruta in ["borrar", "nombre anterior"] {
            fs::write(git.carpeta().join(ruta), ruta).unwrap();
        }
        git.ejecutar(&["add", "--", "borrar", "nombre anterior"])
            .unwrap();
        git.ejecutar(&["commit", "-m", "test: preparar"]).unwrap();
        git.ejecutar(&["switch", "--detach"]).unwrap();
        git.ejecutar(&["mv", "--", "nombre anterior", "nombre\tnuevo"])
            .unwrap();
        fs::remove_file(git.carpeta().join("borrar")).unwrap();
        fs::write(git.carpeta().join("README.md"), "versión 1\n").unwrap();
        git.ejecutar(&["add", "--", "README.md"]).unwrap();
        fs::write(git.carpeta().join("README.md"), "versión 2\n").unwrap();
        fs::write(git.carpeta().join("nuevo"), "nuevo").unwrap();
        git.ejecutar(&["add", "--", "nuevo"]).unwrap();
        fs::write(git.carpeta().join(".env.local"), "dato de prueba").unwrap();
        let resultado = estado(&git).unwrap();
        assert!(resultado.rama.is_none());
        for (ruta, marca, staged, protegido) in [
            ("nombre\tnuevo", 'R', true, false),
            ("borrar", 'D', false, false),
            ("README.md", 'M', true, false),
            ("README.md", 'M', false, false),
            ("nuevo", 'A', true, false),
            (".env.local", '?', false, true),
        ] {
            assert!(
                resultado.archivos.iter().any(|a| a.ruta == ruta
                    && a.estado == marca
                    && a.staged == staged
                    && a.protegido == protegido),
                "{ruta}"
            );
        }
    }

    #[test]
    fn conserva_divergencia_y_origen_protegido() {
        let estado = interpretar_estado("# branch.head main\0# branch.ab +42 -5\x002 R. N... 100644 100644 100644 a b R100 destino\0.env.antiguo\0").unwrap();
        assert_eq!(estado.rama.as_deref(), Some("main"));
        assert_eq!((estado.ahead, estado.behind), (42, 5));
        assert!(estado.archivos[0].protegido);
        assert_eq!(estado.archivos[0].origen.as_deref(), Some(".env.antiguo"));
    }

    fn cifra(estado: &Estado, ruta: &str, staged: bool) -> Option<(u32, u32)> {
        let a = estado
            .archivos
            .iter()
            .find(|a| a.ruta == ruta && a.staged == staged)
            .unwrap();
        a.agregadas.zip(a.quitadas)
    }

    #[test]
    fn el_estado_detallado_trae_cifras_por_archivo_y_el_usuario() {
        let (_tmp, git) = repo_temporal();
        let carpeta = git.carpeta();
        fs::write(carpeta.join("README.md"), "uno\ndos\n").unwrap();
        git.ejecutar(&["add", "--", "README.md"]).unwrap();
        fs::write(carpeta.join("README.md"), "uno\n").unwrap();
        fs::write(carpeta.join("nuevo.txt"), "a\nb\nc").unwrap();
        fs::write(carpeta.join("binario"), b"a\0b").unwrap();
        fs::write(carpeta.join(".env.local"), "CLAVE=valor\n").unwrap();
        fs::write(carpeta.join("server.pem"), "uno\n").unwrap();
        git.ejecutar(&["add", "--", "server.pem"]).unwrap();

        let detallado = estado_detallado(&git, None).unwrap();
        assert_eq!(detallado.usuario.as_deref(), Some("Prueba"));
        assert_eq!(cifra(&detallado, "README.md", true), Some((2, 1)));
        assert_eq!(cifra(&detallado, "README.md", false), Some((0, 1)));
        assert_eq!(cifra(&detallado, "nuevo.txt", false), Some((3, 0)));
        assert_eq!(cifra(&detallado, "binario", false), None);
        assert_eq!(cifra(&detallado, ".env.local", false), None);
        assert_eq!(cifra(&detallado, "server.pem", true), None);

        // El estado simple no gasta en cifras ni en el usuario, y sin cifras no se serializan.
        let simple = estado(&git).unwrap();
        assert!(simple.usuario.is_none());
        assert!(simple.archivos.iter().all(|a| a.agregadas.is_none()));
        let json = serde_json::to_value(&simple).unwrap();
        assert!(json.get("usuario").is_none());
        assert!(json["archivos"][0].get("agregadas").is_none());
    }

    #[test]
    fn sin_usuario_de_git_no_hay_avatar_y_un_renombre_lleva_sus_cifras() {
        let (_tmp, git) = repo_temporal();
        git.ejecutar(&["config", "--unset", "user.name"]).unwrap();
        // El usuario global de quien corre las pruebas no debe colarse.
        git.ejecutar(&["config", "user.name", ""]).unwrap();
        git.ejecutar(&["mv", "--", "README.md", "LEEME.md"])
            .unwrap();
        let estado = estado_detallado(&git, None).unwrap();
        assert!(estado.usuario.is_none());
        assert_eq!(cifra(&estado, "LEEME.md", true), Some((0, 0)));
    }

    #[test]
    fn con_solo_algunas_rutas_calcula_solo_sus_cifras_y_no_lee_el_usuario() {
        let (_tmp, git) = repo_temporal();
        let carpeta = git.carpeta();
        fs::write(carpeta.join("README.md"), "uno\ndos\n").unwrap();
        fs::write(carpeta.join("nuevo.txt"), "a\nb\n").unwrap();
        fs::write(carpeta.join("otro.txt"), "c\n").unwrap();
        let solo = ["README.md".to_string(), "nuevo.txt".to_string()];
        let parcial = estado_detallado(&git, Some(&solo)).unwrap();
        assert_eq!(cifra(&parcial, "README.md", false), Some((2, 1)));
        assert_eq!(cifra(&parcial, "nuevo.txt", false), Some((2, 0)));
        assert_eq!(cifra(&parcial, "otro.txt", false), None);
        assert!(parcial.usuario.is_none());
        assert_eq!(parcial.archivos.len(), 3, "el estado sigue completo");
    }

    /// RS-09: `cargo test --release mide_el_coste -- --ignored --nocapture`.
    #[test]
    #[ignore = "medición, no prueba"]
    fn mide_el_coste_del_estado_detallado() {
        let (_tmp, git) = repo_temporal();
        let carpeta = git.carpeta();
        let texto: String = (0..80).map(|i| format!("línea {i} de prueba\n")).collect();
        for d in 0..20 {
            fs::create_dir(carpeta.join(format!("d{d}"))).unwrap();
            for f in 0..50 {
                fs::write(carpeta.join(format!("d{d}/seguido{f}.txt")), &texto).unwrap();
            }
        }
        // Archivos de hace una hora, como en un repo real: sin entradas «racy» en el índice.
        let antes = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        for d in 0..20 {
            for f in 0..50 {
                fs::File::options()
                    .write(true)
                    .open(carpeta.join(format!("d{d}/seguido{f}.txt")))
                    .unwrap()
                    .set_modified(antes)
                    .unwrap();
            }
        }
        git.ejecutar(&["add", "."]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", "test: base"]).unwrap();
        for d in 0..20 {
            for f in 0..10 {
                fs::write(
                    carpeta.join(format!("d{d}/seguido{f}.txt")),
                    format!("{texto}más\n"),
                )
                .unwrap();
            }
            for f in 0..100 {
                fs::write(carpeta.join(format!("d{d}/nuevo{f}.txt")), &texto).unwrap();
            }
        }
        let medir = |nombre: &str, f: &dyn Fn()| {
            f();
            let inicio = std::time::Instant::now();
            for _ in 0..5 {
                f();
            }
            println!("{nombre}: {:?} por llamada", inicio.elapsed() / 5);
        };
        println!("1000 seguidos (200 modificados), 2000 sin seguimiento");
        medir("estado", &|| drop(estado(&git).unwrap()));
        medir("estado_detallado", &|| {
            drop(estado_detallado(&git, None).unwrap())
        });
        let marcado = ["d0/seguido0.txt".to_string()];
        medir("estado_detallado tras marcar 1", &|| {
            drop(estado_detallado(&git, Some(&marcado)).unwrap())
        });
        medir("numstat árbol", &|| {
            drop(cifras(&git, false, None).unwrap())
        });
        medir("numstat índice", &|| {
            drop(cifras(&git, true, None).unwrap())
        });
        medir("usuario", &|| drop(usuario(&git).unwrap()));
        let nuevos: Vec<String> = estado(&git)
            .unwrap()
            .archivos
            .into_iter()
            .filter(|a| a.estado == '?')
            .map(|a| a.ruta)
            .take(MAX_NUEVOS_CONTADOS)
            .collect();
        medir("líneas de 500 nuevos", &|| {
            let mut carpetas = HashMap::new();
            for r in &nuevos {
                let _ = lineas_nuevas(&git, r, &mut carpetas);
            }
        });
    }

    #[test]
    fn interpreta_numstat_con_binarios_y_renombres() {
        let mapa = interpretar_numstat("3\t1\ta.txt\0-\t-\tbin\x000\t0\t\0viejo\0nuevo\0");
        assert_eq!(mapa["a.txt"], Some((3, 1)));
        assert_eq!(mapa["bin"], None);
        assert_eq!(mapa["nuevo"], Some((0, 0)));
        assert!(!mapa.contains_key("viejo"));
    }
}

const LIMITE_DIFF: u64 = 512 * 1024;
/// Aviso de un diff sin bloques: modo, archivo vacío o un cambio que ya no está.
const SIN_BLOQUES: &str = "Este cambio se incluye por archivo.";
const LIMITE_LINEAS: usize = 5_000;

#[derive(Debug, Default, Serialize)]
pub struct Diff {
    aviso: Option<&'static str>,
    version: String,
    bloques: Vec<Bloque>,
    /// Ids de las líneas de este diff que ya están en el índice, si el archivo
    /// está preparado en parte (por ejemplo desde la terminal).
    #[serde(skip_serializing_if = "Option::is_none")]
    preparadas: Option<Vec<usize>>,
    #[serde(skip)]
    cabecera: String,
}

#[derive(Debug, Serialize)]
struct Bloque {
    titulo: String,
    lineas: Vec<Linea>,
    #[serde(skip)]
    inicio: [usize; 2],
}

#[derive(Debug, Serialize)]
struct Linea {
    id: usize,
    tipo: char,
    texto: String,
    anterior: Option<usize>,
    nueva: Option<usize>,
    sin_salto: bool,
}

/// Diff de un archivo cambiado frente a `HEAD` (o al árbol vacío en un repo sin
/// commits): todo lo que podría entrar en el commit, preparado o no. Como las
/// líneas elegidas viven en la interfaz, este diff no cambia al marcarlas.
///
/// No repite `git status`: usa el último estado del repo si el índice no cambió
/// desde entonces. Si con ese estado la ruta ya no figura, Git falla o el diff
/// sale vacío (un archivo nuevo que ya no está, uno que volvió a como estaba),
/// se recalcula el estado. La ruta se valida igual en los dos casos.
pub fn diff_trabajo(git: &Git, ruta: &str) -> Resultado<Diff> {
    exigir_no_protegido(ruta)?;
    if let Some(previo) = ultimo_estado(git)
        && let Ok(diff) = diff_de(git, &previo, ruta)
        && (!diff.bloques.is_empty() || diff.aviso != Some(SIN_BLOQUES))
    {
        return Ok(diff);
    }
    let indice = huella_indice(git.carpeta());
    let estado = estado(git)?;
    recordar(git, indice, &estado);
    diff_de(git, &estado, ruta)
}

/// Compatibilidad para pruebas de otros módulos (`application/repos.rs`).
#[cfg(test)]
pub fn diff(git: &Git, ruta: &str, _staged: bool) -> Resultado<Diff> {
    diff_trabajo(git, ruta)
}

fn diff_de(git: &Git, estado: &Estado, ruta: &str) -> Resultado<Diff> {
    exigir_no_protegido(ruta)?;
    let partes = partes_de(estado, ruta)?;
    let archivo = combinar(&partes);
    let base = base_head(git, estado.sin_commits)?;
    // Lo preparado a medias se lee a la vez que el diff.
    let (diff, preparadas) = std::thread::scope(|hilos| {
        let preparadas = (partes.len() > 1).then(|| {
            let (archivo, base) = (&archivo, base.as_str());
            hilos.spawn(move || lados_preparados(git, archivo, base))
        });
        let diff = leer_diff(git, &archivo, &base);
        let preparadas =
            preparadas.map(|hilo| hilo.join().unwrap_or_else(|_| Err(parche_invalido())));
        (diff, preparadas)
    });
    let mut diff = diff?;
    if let Some(lados) = preparadas
        && diff.aviso.is_none()
    {
        diff.preparadas = Some(lineas_preparadas(&diff, &lados?));
    }
    Ok(diff)
}

/// Las entradas del estado de una ruta: una, o dos si está preparada en parte.
fn partes_de<'a>(estado: &'a Estado, ruta: &str) -> Resultado<Vec<&'a Archivo>> {
    if ruta.is_empty()
        || ruta.contains('\u{fffd}')
        || ruta.split('/').any(|componente| {
            componente.is_empty()
                || componente == "."
                || componente == ".."
                || componente.eq_ignore_ascii_case(".git")
                || componente.contains('\0')
        })
    {
        return Err(ArgosError::RutaInvalida(ruta.into()));
    }
    let partes: Vec<_> = estado.archivos.iter().filter(|a| a.ruta == ruta).collect();
    if partes.is_empty() {
        return Err(error(
            "cambio_desactualizado",
            "El archivo ya no figura en esta lista de cambios",
        ));
    }
    Ok(partes)
}

/// El archivo frente a `HEAD`: la marca y el origen de lo preparado mandan
/// (un alta o un renombre preparados siguen siéndolo frente a `HEAD`).
fn combinar(partes: &[&Archivo]) -> Archivo {
    let principal = partes.iter().find(|a| a.staged).unwrap_or(&partes[0]);
    Archivo {
        ruta: principal.ruta.clone(),
        estado: principal.estado,
        staged: false,
        protegido: partes.iter().any(|a| a.protegido),
        agregadas: None,
        quitadas: None,
        origen: principal.origen.clone(),
    }
}

/// `HEAD`, o el árbol vacío si el repo aún no tiene commits.
fn base_head(git: &Git, sin_commits: bool) -> Resultado<String> {
    if !sin_commits {
        return Ok("HEAD".into());
    }
    Ok(git
        .ejecutar_con_entrada(&["hash-object", "-t", "tree", "--stdin"], b"")?
        .stdout
        .trim()
        .to_string())
}

/// Números de línea quitados de `HEAD` en el índice y agregados sobre el índice
/// en el árbol de trabajo (los dos `diff -U0` corren a la vez).
struct LadosPreparados {
    quitadas: HashSet<usize>,
    agregadas: HashSet<usize>,
}

fn lados_preparados(git: &Git, archivo: &Archivo, base: &str) -> Resultado<LadosPreparados> {
    let pathspec = pathspec_archivo(archivo);
    let comunes = [
        "-c",
        "core.quotePath=true",
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-relative",
        "--no-indent-heuristic",
        "--diff-algorithm=myers",
        "-U0",
        "--find-renames=100%",
    ];
    let mut indice = comunes.to_vec();
    indice.extend(["--cached", base, "--"]);
    indice.extend(pathspec.iter().map(String::as_str));
    let mut trabajo = comunes.to_vec();
    trabajo.push("--");
    trabajo.extend(pathspec.iter().map(String::as_str));
    let lineas = |parche: &str, tipo: char| -> Resultado<HashSet<usize>> {
        Ok(interpretar_diff(parche)?
            .bloques
            .iter()
            .flat_map(|b| &b.lineas)
            .filter(|l| l.tipo == tipo)
            .filter_map(|l| if tipo == '-' { l.anterior } else { l.nueva })
            .collect())
    };
    let (quitadas, agregadas) = std::thread::scope(|hilos| {
        let quitadas = hilos.spawn(|| {
            git.ejecutar(&indice)
                .and_then(|salida| lineas(&salida.stdout, '-'))
        });
        let agregadas = git
            .ejecutar(&trabajo)
            .and_then(|salida| lineas(&salida.stdout, '+'));
        (
            quitadas.join().unwrap_or_else(|_| Err(parche_invalido())),
            agregadas,
        )
    });
    Ok(LadosPreparados {
        quitadas: quitadas?,
        agregadas: agregadas?,
    })
}

/// Ids de las líneas de `diff` que ya están en el índice: una quitada está si el
/// índice ya no tiene esa línea de `HEAD`; una agregada, si el árbol de trabajo
/// no la agrega sobre el índice.
fn lineas_preparadas(diff: &Diff, lados: &LadosPreparados) -> Vec<usize> {
    let LadosPreparados {
        quitadas,
        agregadas,
    } = lados;
    diff.bloques
        .iter()
        .flat_map(|b| &b.lineas)
        .filter(|l| match l.tipo {
            '-' => l.anterior.is_some_and(|n| quitadas.contains(&n)),
            '+' => l.nueva.is_some_and(|n| !agregadas.contains(&n)),
            _ => false,
        })
        .map(|l| l.id)
        .collect()
}

fn exigir_no_protegido(ruta: &str) -> Resultado<()> {
    if protegido(ruta) {
        return Err(ArgosError::Protegido(ruta.into()));
    }
    Ok(())
}

fn validar_ruta(raiz: &Path, ruta: &str, leer: bool) -> Resultado<()> {
    let mut antecesor = Some(Path::new(ruta));
    while let Some(relativa) = antecesor {
        let nombre = relativa.to_str().ok_or_else(estado_invalido)?;
        match rutas::resolver_existente(raiz, nombre) {
            Ok(canonica) => {
                if leer && let Some(alias) = canonica.strip_prefix(raiz).ok().and_then(Path::to_str)
                {
                    exigir_no_protegido(alias)?;
                }
                return Ok(());
            }
            // Un archivo versionado puede estar eliminado, incluso junto con sus directorios.
            Err(ArgosError::NoEncontrado(_)) if raiz.join(relativa).symlink_metadata().is_err() => {
                antecesor = relativa.parent();
            }
            Err(e) => return Err(e),
        }
    }
    Err(ArgosError::FueraDelWorkspace)
}

fn validar_archivo(git: &Git, archivo: &Archivo, leer: bool) -> Resultado<()> {
    if leer && archivo.protegido {
        return Err(ArgosError::Protegido(archivo.ruta.clone()));
    }
    for ruta in std::iter::once(&archivo.ruta).chain(archivo.origen.as_ref()) {
        validar_ruta(git.carpeta(), ruta, leer)?;
    }
    Ok(())
}

fn leer_diff(git: &Git, archivo: &Archivo, base: &str) -> Resultado<Diff> {
    validar_archivo(git, archivo, true)?;
    if archivo.estado == 'U' {
        return Ok(Diff {
            aviso: Some("Resuelve el conflicto antes de incluir los cambios."),
            ..Diff::default()
        });
    }

    let ruta = archivo.ruta.as_str();
    let mut args = vec![
        "-c",
        "core.quotePath=true",
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--no-relative",
        "--submodule=short",
        "--no-indent-heuristic",
        "--diff-algorithm=myers",
        "-U3",
        "--find-renames=100%",
    ];
    if archivo.estado == '?' {
        args.push("--no-index");
    } else {
        args.push(base);
    }
    args.push("--");
    let pathspec = pathspec_archivo(archivo);
    if archivo.estado == '?' {
        args.extend(["/dev/null", ruta]);
    } else {
        args.extend(pathspec.iter().map(String::as_str));
    }

    let grande = || {
        Ok(Diff {
            aviso: Some("Archivo demasiado grande para mostrar el diff."),
            ..Diff::default()
        })
    };
    if grande_en_disco(git, archivo) {
        return grande();
    }
    // El tamaño en `HEAD` (`cat-file -s`) se consulta a la vez que el diff: Git
    // por clic queda en lo que tarda un `git diff`. Un diff enorme no pasa de
    // `MAX_SALIDA` ni del límite de `interpretar_diff`.
    let (en_head, salida) = std::thread::scope(|hilos| {
        let en_head =
            (archivo.estado != '?').then(|| hilos.spawn(|| grande_en_head(git, archivo, base)));
        let salida = if archivo.estado == '?' {
            git.ejecutar_sin_fallar(&args, None).and_then(|salida| {
                if matches!(salida.codigo, 0 | 1) {
                    Ok(salida)
                } else {
                    Err(ArgosError::GitFallo {
                        codigo: salida.codigo,
                        mensaje: salida.stderr,
                    })
                }
            })
        } else {
            git.ejecutar(&args)
        };
        let en_head = en_head.map_or(Ok(false), |hilo| hilo.join().unwrap_or(Ok(false)));
        (en_head, salida)
    });
    if en_head? {
        return grande();
    }
    interpretar_diff(&salida?.stdout)
}

fn grande_en_disco(git: &Git, archivo: &Archivo) -> bool {
    // Una carpeta con el nombre del archivo es que el archivo se borró: el diff es la baja.
    git.carpeta()
        .join(&archivo.ruta)
        .symlink_metadata()
        .is_ok_and(|meta| {
            !meta.is_dir() && (meta.len() > LIMITE_DIFF || (!meta.is_file() && !meta.is_symlink()))
        })
}

fn grande_en_head(git: &Git, archivo: &Archivo, base: &str) -> Resultado<bool> {
    let ruta = &archivo.ruta;
    let objeto = format!("{base}:./{}", archivo.origen.as_ref().unwrap_or(ruta));
    let salida = git.ejecutar_sin_fallar(&["cat-file", "-s", &objeto], None)?;
    Ok(salida.codigo == 0
        && salida
            .stdout
            .trim()
            .parse::<u64>()
            .is_ok_and(|n| n > LIMITE_DIFF))
}

fn interpretar_diff(parche: &str) -> Resultado<Diff> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    if parche.len() as u64 > LIMITE_DIFF || parche.lines().count() > LIMITE_LINEAS {
        return Ok(Diff {
            aviso: Some("El diff es demasiado grande para mostrarlo."),
            ..Diff::default()
        });
    }
    if parche.contains('\u{fffd}')
        || parche
            .split('\n')
            .any(|l| l.starts_with("Binary files ") || l == "GIT binary patch")
    {
        return Ok(Diff {
            aviso: Some("Archivo binario o con codificación no compatible."),
            ..Diff::default()
        });
    }

    let mut hash = DefaultHasher::new();
    parche.hash(&mut hash);
    let mut diff = Diff {
        version: format!("{:016x}", hash.finish()),
        ..Diff::default()
    };
    let mut siguiente = [0, 0];
    for (id, linea) in parche.split_terminator('\n').enumerate() {
        if linea.starts_with("@@ ") {
            let mut rangos = linea.split(' ').skip(1);
            siguiente = [
                inicio_rango(rangos.next(), '-')?,
                inicio_rango(rangos.next(), '+')?,
            ];
            diff.bloques.push(Bloque {
                titulo: linea.into(),
                lineas: Vec::new(),
                inicio: siguiente,
            });
        } else if let Some(bloque) = diff.bloques.last_mut() {
            if linea == r"\ No newline at end of file" {
                bloque
                    .lineas
                    .last_mut()
                    .ok_or_else(parche_invalido)?
                    .sin_salto = true;
                continue;
            }
            let tipo = match linea.as_bytes().first() {
                Some(b' ' | b'+' | b'-') => char::from(linea.as_bytes()[0]),
                _ => return Err(parche_invalido()),
            };
            let anterior = (tipo != '+').then_some(siguiente[0]);
            let nueva = (tipo != '-').then_some(siguiente[1]);
            siguiente[0] += usize::from(anterior.is_some());
            siguiente[1] += usize::from(nueva.is_some());
            bloque.lineas.push(Linea {
                id,
                tipo,
                texto: linea[1..].into(),
                anterior,
                nueva,
                sin_salto: false,
            });
        } else {
            diff.cabecera.push_str(linea);
            diff.cabecera.push('\n');
        }
    }
    if diff.bloques.is_empty() {
        diff.aviso = Some(SIN_BLOQUES);
    }
    Ok(diff)
}

fn inicio_rango(rango: Option<&str>, signo: char) -> Resultado<usize> {
    let rango = rango
        .and_then(|r| r.strip_prefix(signo))
        .ok_or_else(parche_invalido)?;
    let (inicio, cantidad) = rango.split_once(',').unwrap_or((rango, "1"));
    let inicio: usize = inicio.parse().map_err(|_| parche_invalido())?;
    Ok(inicio + usize::from(cantidad == "0"))
}

fn parche_invalido() -> ArgosError {
    error("parche_invalido", "No se pudo interpretar el diff de Git")
}

/// Compatibilidad para pruebas de otros módulos que preparan el índice a mano.
#[cfg(test)]
pub fn marcar_archivo(git: &Git, ruta: &str, incluir: bool) -> Resultado<()> {
    let accion: &[&str] = if incluir {
        &["add", "--"]
    } else {
        &["reset", "-q", "--"]
    };
    let mut args = vec!["--literal-pathspecs"];
    args.extend_from_slice(accion);
    args.push(ruta);
    git.ejecutar(&args)?;
    Ok(())
}

// Git expande un pathspec literal cuando también hay un directorio con ese
// nombre. Excluye sus descendientes para operar exclusivamente sobre el archivo.
fn pathspec_archivo(archivo: &Archivo) -> Vec<String> {
    let mut seleccion = Vec::new();
    for ruta in std::iter::once(&archivo.ruta).chain(archivo.origen.as_ref()) {
        seleccion.push(format!(":(top,literal){ruta}"));
        let mut exclusiones = String::from(":(top,exclude,glob)");
        for caracter in ruta.chars() {
            if matches!(caracter, '\\' | '*' | '?' | '[' | ']') {
                exclusiones.push('\\');
            }
            exclusiones.push(caracter);
        }
        exclusiones.push_str("/**");
        seleccion.push(exclusiones);
    }
    seleccion
}

fn tiene_head(git: &Git) -> Resultado<bool> {
    let salida = git.ejecutar_sin_fallar(&["rev-parse", "--verify", "--quiet", "HEAD"], None)?;
    Ok(salida.codigo == 0)
}

/// Lo que entra en el commit, elegido en la interfaz.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Seleccion {
    /// Archivos completos, tal como están en el disco.
    pub completos: Vec<String>,
    /// Archivos que entran como ya están en el índice (preparados fuera de Argos).
    pub indice: Vec<String>,
    /// Archivos con algunas líneas, elegidas sobre una versión del diff.
    pub parciales: Vec<LineasElegidas>,
}

#[derive(Debug, Deserialize)]
pub struct LineasElegidas {
    pub ruta: String,
    pub version: String,
    pub lineas: Vec<usize>,
}

impl Seleccion {
    pub fn vacia(&self) -> bool {
        self.completos.is_empty() && self.indice.is_empty() && self.parciales.is_empty()
    }

    fn rutas(&self) -> impl Iterator<Item = &String> {
        self.completos
            .iter()
            .chain(&self.indice)
            .chain(self.parciales.iter().map(|p| &p.ruta))
    }
}

/// Deja en el índice exactamente la selección, como GitHub Desktop al hacer
/// commit: vacía el índice (`reset -q -- .`, nunca `--hard`), agrega los archivos
/// completos (`update-index`), conserva los que entran como ya estaban y aplica
/// las líneas elegidas (`apply --cached`). Devuelve el árbol del índice anterior.
///
/// Los parches se arman antes de tocar el índice: si un archivo cambió en el
/// disco, falla con `cambio_en_disco` sin tocar nada. Si algo falla a mitad, el
/// índice vuelve a estar como antes (`read-tree`).
pub fn armar_indice(git: &Git, estado: &Estado, seleccion: &Seleccion) -> Resultado<String> {
    let mut vistas = HashSet::new();
    let mut completos = Vec::new();
    let mut del_indice = Vec::new();
    for ruta in seleccion.rutas() {
        if !vistas.insert(ruta.as_str()) {
            return Err(error(
                "seleccion_invalida",
                format!("«{ruta}» está dos veces en la selección"),
            ));
        }
        let partes = partes_de(estado, ruta)?;
        if partes.iter().any(|a| a.protegido) {
            return Err(ArgosError::Protegido(ruta.clone()));
        }
        if partes.iter().any(|a| a.estado == 'U') {
            return Err(error(
                "conflicto",
                "Resuelve los conflictos antes de hacer el commit",
            ));
        }
        let archivo = combinar(&partes);
        validar_archivo(git, &archivo, false)?;
        let destino = if seleccion.indice.contains(ruta) {
            &mut del_indice
        } else {
            &mut completos
        };
        destino.push(archivo.ruta.clone());
        destino.extend(archivo.origen.clone());
    }
    let mut parches = Vec::new();
    for elegido in &seleccion.parciales {
        let diff = diff_de(git, estado, &elegido.ruta)?;
        if diff.version != elegido.version || diff.aviso.is_some() {
            return Err(error(
                "cambio_en_disco",
                format!(
                    "«{}» cambió en el disco. Revisa su diff y vuelve a elegir las líneas.",
                    elegido.ruta
                ),
            ));
        }
        parches.push(diff.parcial(true, &elegido.lineas)?);
    }
    // Los parciales salen de `completos`: van por su parche.
    completos.retain(|r| !seleccion.parciales.iter().any(|p| &p.ruta == r));
    let guardadas = entradas_del_indice(git, &del_indice)?;
    let ausentes: Vec<&String> = del_indice
        .iter()
        .filter(|r| !guardadas.iter().any(|(_, ruta)| ruta == *r))
        .collect();

    let anterior = git.ejecutar(&["write-tree"])?.stdout.trim().to_string();
    let armado = (|| -> Resultado<()> {
        if tiene_head(git)? {
            git.ejecutar(&["reset", "-q", "--", "."])?;
        } else {
            git.ejecutar(&["read-tree", "--empty"])?;
        }
        if !completos.is_empty() {
            git.ejecutar_con_entrada(
                &[
                    "update-index",
                    "--add",
                    "--remove",
                    "--replace",
                    "-z",
                    "--stdin",
                ],
                &nulos(completos.iter()),
            )?;
        }
        if !guardadas.is_empty() {
            let entrada: String = guardadas
                .iter()
                .map(|(meta, ruta)| format!("{meta}\t{ruta}\0"))
                .collect();
            git.ejecutar_con_entrada(&["update-index", "-z", "--index-info"], entrada.as_bytes())?;
        }
        if !ausentes.is_empty() {
            git.ejecutar_con_entrada(
                &["update-index", "--force-remove", "-z", "--stdin"],
                &nulos(ausentes.into_iter()),
            )?;
        }
        for parche in &parches {
            git.ejecutar_con_entrada(
                &[
                    "-c",
                    "apply.ignoreWhitespace=no",
                    "apply",
                    "--cached",
                    "--whitespace=nowarn",
                ],
                parche.as_bytes(),
            )?;
        }
        Ok(())
    })();
    if let Err(e) = armado {
        restaurar_indice(git, &anterior);
        return Err(e);
    }
    Ok(anterior)
}

/// Vuelve el índice al árbol que guardó [`armar_indice`].
pub fn restaurar_indice(git: &Git, arbol: &str) {
    let _ = git.ejecutar(&["read-tree", arbol]);
}

fn nulos<'a>(rutas: impl Iterator<Item = &'a String>) -> Vec<u8> {
    rutas.flat_map(|r| r.bytes().chain([0])).collect()
}

/// Entradas del índice (`modo hash etapa`, ruta) de exactamente esas rutas.
fn entradas_del_indice(git: &Git, rutas: &[String]) -> Resultado<Vec<(String, String)>> {
    if rutas.is_empty() {
        return Ok(Vec::new());
    }
    let mut args = vec!["--literal-pathspecs", "ls-files", "-s", "-z", "--"];
    args.extend(rutas.iter().map(String::as_str));
    let salida = git.ejecutar(&args)?.stdout;
    Ok(salida
        .split_terminator('\0')
        .filter_map(|registro| registro.split_once('\t'))
        .filter(|(_, ruta)| rutas.iter().any(|r| r == ruta))
        .map(|(meta, ruta)| (meta.to_string(), ruta.to_string()))
        .collect())
}

impl Diff {
    fn parcial(&self, incluir: bool, ids: &[usize]) -> Resultado<String> {
        use std::collections::HashSet;
        use std::fmt::Write;
        let seleccion: HashSet<_> = ids.iter().copied().collect();
        let mut pendientes = seleccion.clone();
        let mut cuerpo = String::new();
        let mut delta = 0isize;
        for bloque in &self.bloques {
            let mut texto = String::new();
            let mut cuenta = [0, 0];
            for linea in bloque.orden_parcial() {
                let tipo = if linea.tipo == ' ' || pendientes.remove(&linea.id) {
                    linea.tipo
                } else if linea.tipo == if incluir { '-' } else { '+' } {
                    ' '
                } else {
                    continue;
                };
                cuenta[0] += usize::from(tipo != '+');
                cuenta[1] += usize::from(tipo != '-');
                texto.push(tipo);
                texto.push_str(&linea.texto);
                texto.push('\n');
                if linea.sin_salto {
                    texto.push_str("\\ No newline at end of file\n");
                }
            }
            if texto.lines().all(|l| !l.starts_with(['+', '-'])) {
                continue;
            }
            let base = usize::from(!incluir);
            let mut inicio = bloque.inicio;
            inicio[1 - base] = inicio[base]
                .checked_add_signed(delta)
                .ok_or_else(parche_invalido)?;
            delta += cuenta[1 - base] as isize - cuenta[base] as isize;
            for (inicio, cuenta) in inicio.iter_mut().zip(cuenta) {
                *inicio = inicio.saturating_sub(usize::from(cuenta == 0));
            }
            let _ = writeln!(
                cuerpo,
                "@@ -{},{} +{},{} @@",
                inicio[0], cuenta[0], inicio[1], cuenta[1]
            );
            cuerpo.push_str(&texto);
        }
        if cuerpo.is_empty() || !pendientes.is_empty() || seleccion.is_empty() {
            return Err(parche_invalido());
        }

        let todos = self
            .bloques
            .iter()
            .flat_map(|b| &b.lineas)
            .all(|l| l.tipo == ' ' || seleccion.contains(&l.id));
        let (anterior, nueva) = self
            .cabecera
            .lines()
            .find_map(|l| l.strip_prefix("--- "))
            .zip(self.cabecera.lines().find_map(|l| l.strip_prefix("+++ ")))
            .ok_or_else(parche_invalido)?;
        // Conserva el modo de una alta/baja completa. Al incluir solo algunas
        // líneas de un alta o quitar parte de una baja también se crea el archivo.
        let crear = (incluir && anterior == "/dev/null") || (!incluir && nueva == "/dev/null");
        if crear || (todos && (anterior == "/dev/null" || nueva == "/dev/null")) {
            let cabecera: String = self
                .cabecera
                .split_inclusive('\n')
                .filter(|l| !l.starts_with("index "))
                .collect();
            return Ok(cabecera + &cuerpo);
        }

        let anterior = if anterior == "/dev/null" {
            cambiar_prefijo(nueva, "a/")?
        } else {
            anterior.to_string()
        };
        let nueva = if nueva == "/dev/null" {
            cambiar_prefijo(&anterior, "b/")?
        } else {
            nueva.to_string()
        };
        Ok(format!("--- {anterior}\n+++ {nueva}\n{cuerpo}"))
    }
}

impl Bloque {
    fn orden_parcial(&self) -> Vec<&Linea> {
        let mut orden = Vec::with_capacity(self.lineas.len());
        // En un reemplazo contiguo, asocia por posición cada baja y alta.
        // Así, el texto incluido cae junto a la línea que reemplaza, incluso
        // si otras bajas del mismo bloque se conservan como contexto.
        for tramo in self.lineas.chunk_by(|a, b| a.tipo != ' ' && b.tipo != ' ') {
            if tramo[0].tipo == ' ' {
                orden.push(&tramo[0]);
                continue;
            }
            let mut bajas = tramo.iter().filter(|l| l.tipo == '-');
            let mut altas = tramo.iter().filter(|l| l.tipo == '+');
            loop {
                let (baja, alta) = (bajas.next(), altas.next());
                if baja.is_none() && alta.is_none() {
                    break;
                }
                orden.extend(baja);
                orden.extend(alta);
            }
        }
        orden
    }
}

fn cambiar_prefijo(ruta: &str, prefijo: &str) -> Resultado<String> {
    let comilla = if ruta.starts_with('"') { "\"" } else { "" };
    let resto = ruta.get(comilla.len() + 2..).ok_or_else(parche_invalido)?;
    Ok(format!("{comilla}{prefijo}{resto}"))
}

pub fn error(codigo: &'static str, mensaje: impl Into<String>) -> ArgosError {
    ArgosError::Dominio {
        codigo,
        mensaje: mensaje.into(),
    }
}

fn salida_estado(git: &Git) -> Resultado<String> {
    Ok(git
        .ejecutar(&[
            "status",
            "--porcelain=v2",
            "--branch",
            "--ahead-behind",
            "-z",
            "--untracked-files=all",
            "--find-renames=100%",
        ])?
        .stdout)
}

pub fn tiene_hook_de_commit(git: &Git) -> Resultado<bool> {
    use std::os::unix::fs::PermissionsExt;

    for hook in ["pre-commit", "prepare-commit-msg", "commit-msg"] {
        let hook = format!("hooks/{hook}");
        let salida = git.ejecutar(&["rev-parse", "--git-path", &hook])?;
        let ruta = git.carpeta().join(salida.stdout.trim_end_matches('\n'));
        if ruta
            .metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub struct HuellaTrabajo {
    indice: String,
    rutas: std::collections::BTreeMap<String, Option<[i64; 6]>>,
}

impl HuellaTrabajo {
    pub fn capturar(git: &Git, estado: &Estado) -> Resultado<Self> {
        let indice = git.ejecutar(&["ls-files", "--stage", "-z"])?.stdout;
        let mut rutas = std::collections::BTreeMap::new();
        for archivo in &estado.archivos {
            for ruta in std::iter::once(&archivo.ruta).chain(archivo.origen.as_ref()) {
                rutas.insert(ruta.clone(), huella_archivo(git, ruta));
            }
        }
        Ok(Self { indice, rutas })
    }

    pub fn cambio(&self, git: &Git) -> Resultado<bool> {
        let despues = Self::capturar(git, &estado(git)?)?;
        Ok(self.indice != despues.indice
            || despues
                .rutas
                .keys()
                .any(|ruta| !self.rutas.contains_key(ruta))
            || self
                .rutas
                .iter()
                .any(|(ruta, anterior)| &huella_archivo(git, ruta) != anterior))
    }
}

fn huella_archivo(git: &Git, ruta: &str) -> Option<[i64; 6]> {
    use std::os::unix::fs::MetadataExt;
    rutas::resolver_existente(git.carpeta(), ruta).ok()?;
    let meta = git.carpeta().join(ruta).symlink_metadata().ok()?;
    Some([
        meta.ino() as i64,
        meta.len() as i64,
        meta.mtime(),
        meta.mtime_nsec(),
        meta.ctime(),
        meta.ctime_nsec(),
    ])
}

#[cfg(test)]
mod pruebas_diff {
    use super::*;
    use crate::adapters::git::pruebas::repo_temporal;
    use std::fs;

    fn ids(diff: &Diff, predicado: impl Fn(&Linea) -> bool) -> Vec<usize> {
        diff.bloques
            .iter()
            .flat_map(|b| &b.lineas)
            .filter(|l| l.tipo != ' ' && predicado(l))
            .map(|l| l.id)
            .collect()
    }

    /// Arma el índice con algunas líneas de un archivo.
    fn armar_lineas(git: &Git, ruta: &str, lineas: Vec<usize>, version: &str) -> Resultado<String> {
        let seleccion = Seleccion {
            parciales: vec![LineasElegidas {
                ruta: ruta.into(),
                version: version.into(),
                lineas,
            }],
            ..Seleccion::default()
        };
        armar_indice(git, &estado(git)?, &seleccion)
    }

    fn armar_completos(git: &Git, rutas: &[&str]) -> Resultado<String> {
        let seleccion = Seleccion {
            completos: rutas.iter().map(|r| (*r).to_string()).collect(),
            ..Seleccion::default()
        };
        armar_indice(git, &estado(git)?, &seleccion)
    }

    fn en_indice(git: &Git, ruta: &str) -> String {
        let objeto = format!(":./{ruta}");
        git.ejecutar(&["show", &objeto]).unwrap().stdout
    }

    #[test]
    fn el_diff_es_frente_a_head_y_no_cambia_al_preparar() {
        let (_tmp, git) = repo_temporal();
        fs::write(git.carpeta().join("README.md"), "# cambiado\n").unwrap();
        let antes = diff_trabajo(&git, "README.md").unwrap();
        git.ejecutar(&["add", "--", "README.md"]).unwrap();
        let despues = diff_trabajo(&git, "README.md").unwrap();
        assert_eq!(antes.version, despues.version);
        assert_eq!(ids(&despues, |_| true).len(), 2);
        assert!(
            despues.preparadas.is_none(),
            "preparado por completo no es parcial"
        );
    }

    #[test]
    fn un_repo_sin_commits_compara_con_el_arbol_vacio() {
        let tmp = tempfile::TempDir::new().unwrap();
        let carpeta = tmp.path().canonicalize().unwrap();
        let git = Git::nuevo(&carpeta);
        git.ejecutar(&["init", "-q", "-b", "main"]).unwrap();
        fs::write(carpeta.join("a.txt"), "uno\n").unwrap();
        git.ejecutar(&["add", "--", "a.txt"]).unwrap();
        let diff = diff_trabajo(&git, "a.txt").unwrap();
        assert_eq!(ids(&diff, |l| l.tipo == '+').len(), 1);
        // La segunda vez sale del último estado, que recuerda que no hay commits.
        assert!(ultimo_estado(&git).is_some_and(|e| e.sin_commits));
        assert_eq!(diff_trabajo(&git, "a.txt").unwrap().version, diff.version);
        armar_completos(&git, &["a.txt"]).unwrap();
        assert_eq!(en_indice(&git, "a.txt"), "uno\n");
    }

    #[test]
    fn el_diff_usa_el_ultimo_estado_mientras_el_indice_no_cambia() {
        let (_tmp, git) = repo_temporal();
        let carpeta = git.carpeta();
        fs::write(carpeta.join("README.md"), "# cambiado\n").unwrap();
        fs::write(carpeta.join("nuevo.txt"), "uno\n").unwrap();
        drop(estado_detallado(&git, None).unwrap());
        let previo = ultimo_estado(&git).unwrap();
        assert_eq!(previo.archivos.len(), 2);
        assert!(!previo.sin_commits);
        assert_eq!(
            ids(&diff_trabajo(&git, "README.md").unwrap(), |_| true).len(),
            2
        );

        // Un archivo que apareció después: se recalcula el estado.
        fs::write(carpeta.join("otro.txt"), "dos\n").unwrap();
        assert_eq!(
            ids(&diff_trabajo(&git, "otro.txt").unwrap(), |_| true).len(),
            1
        );
        assert_eq!(ultimo_estado(&git).unwrap().archivos.len(), 3);

        // Preparar desde fuera cambia el índice: el último estado ya no vale.
        git.ejecutar(&["add", "--", "README.md"]).unwrap();
        assert!(ultimo_estado(&git).is_none());
        fs::write(carpeta.join("README.md"), "# cambiado\notra\n").unwrap();
        let diff = diff_trabajo(&git, "README.md").unwrap();
        assert_eq!(diff.preparadas.as_ref().map(Vec::len), Some(2));

        // Lo que ya no es un cambio sigue fallando como antes, aunque el último
        // estado diga lo contrario.
        drop(estado_detallado(&git, None).unwrap());
        fs::remove_file(carpeta.join("nuevo.txt")).unwrap();
        fs::write(carpeta.join("otro.txt"), "").unwrap();
        fs::remove_file(carpeta.join("otro.txt")).unwrap();
        assert!(ultimo_estado(&git).is_some());
        for ruta in ["nuevo.txt", "otro.txt", "../fuera", ".git/config"] {
            assert!(diff_trabajo(&git, ruta).is_err(), "{ruta}");
        }
        assert_eq!(
            diff_trabajo(&git, "nuevo.txt").unwrap_err().codigo(),
            "cambio_desactualizado"
        );
    }

    #[test]
    fn lo_preparado_desde_fuera_llega_como_lineas_preparadas() {
        let (_tmp, git) = repo_temporal();
        let ruta = "a.txt";
        fs::write(git.carpeta().join(ruta), "uno\ndos\ntres\ncuatro\ncinco\n").unwrap();
        git.ejecutar(&["add", "--", ruta]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", "test: base"]).unwrap();
        // Desde la terminal: se prepara el cambio de la línea 1; la 5 queda pendiente.
        fs::write(git.carpeta().join(ruta), "UNO\ndos\ntres\ncuatro\ncinco\n").unwrap();
        git.ejecutar(&["add", "--", ruta]).unwrap();
        fs::write(git.carpeta().join(ruta), "UNO\ndos\ntres\ncuatro\nCINCO\n").unwrap();
        let diff = diff_trabajo(&git, ruta).unwrap();
        let mut preparadas = diff.preparadas.clone().unwrap();
        preparadas.sort_unstable();
        let mut esperadas = ids(&diff, |l| l.anterior == Some(1) || l.nueva == Some(1));
        esperadas.sort_unstable();
        assert_eq!(preparadas, esperadas);

        // Entra como estaba en el índice, aunque el disco tenga más cambios.
        let seleccion = Seleccion {
            indice: vec![ruta.into()],
            ..Seleccion::default()
        };
        armar_indice(&git, &estado(&git).unwrap(), &seleccion).unwrap();
        assert_eq!(en_indice(&git, ruta), "UNO\ndos\ntres\ncuatro\ncinco\n");
    }

    #[test]
    fn commit_solo_con_las_lineas_marcadas() {
        let (_tmp, git) = repo_temporal();
        let ruta = "archivo con espacios.txt";
        let antes = "primera\ncontexto\ntercera\nintermedia\núltima\n";
        fs::write(git.carpeta().join(ruta), antes).unwrap();
        git.ejecutar(&["add", "--", ruta]).unwrap();
        git.ejecutar(&["commit", "-m", "test: archivo inicial"])
            .unwrap();
        fs::write(
            git.carpeta().join(ruta),
            "primera nueva\ncontexto\ntercera nueva\nintermedia\núltima nueva\n",
        )
        .unwrap();
        let cambios = diff_trabajo(&git, ruta).unwrap();
        let seleccion = ids(&cambios, |l| l.anterior == Some(1) || l.nueva == Some(1));
        armar_lineas(&git, ruta, seleccion, &cambios.version).unwrap();
        git.ejecutar(&["commit", "-m", "test: primera línea"])
            .unwrap();
        assert_eq!(
            git.ejecutar(&["show", "HEAD:archivo con espacios.txt"])
                .unwrap()
                .stdout,
            "primera nueva\ncontexto\ntercera\nintermedia\núltima\n"
        );
        let queda = diff_trabajo(&git, ruta).unwrap();
        assert_eq!(ids(&queda, |_| true).len(), 4);
    }

    #[test]
    fn conserva_el_orden_al_incluir_un_reemplazo_contiguo() {
        let (_tmp, git) = repo_temporal();
        let ruta = "README.md";
        fs::write(
            git.carpeta().join(ruta),
            "encabezado\nprimera\nsegunda\nfinal\n",
        )
        .unwrap();
        git.ejecutar(&["add", "--", ruta]).unwrap();
        git.ejecutar(&["commit", "-m", "test: dos líneas"]).unwrap();
        fs::write(
            git.carpeta().join(ruta),
            "encabezado\nprimera editada\nsegunda editada\nfinal\n",
        )
        .unwrap();
        let cambios = diff_trabajo(&git, ruta).unwrap();
        let primera = ids(&cambios, |l| l.anterior == Some(2) || l.nueva == Some(2));
        armar_lineas(&git, ruta, primera, &cambios.version).unwrap();
        assert_eq!(
            en_indice(&git, ruta),
            "encabezado\nprimera editada\nsegunda\nfinal\n"
        );
        let segunda = ids(&cambios, |l| l.anterior == Some(3) || l.nueva == Some(3));
        armar_lineas(&git, ruta, segunda, &cambios.version).unwrap();
        assert_eq!(
            en_indice(&git, ruta),
            "encabezado\nprimera\nsegunda editada\nfinal\n"
        );
    }

    #[test]
    fn protege_el_origen_renombrado_y_excluye_descendientes_del_diff() {
        let (_tmp, git) = repo_temporal();
        for (ruta, texto) in [
            (".env.test", "contenido protegido"),
            ("ruta", "archivo original"),
        ] {
            fs::write(git.carpeta().join(ruta), texto).unwrap();
            git.ejecutar(&["add", "--", ruta]).unwrap();
        }
        git.ejecutar(&["commit", "-m", "test: archivos iniciales"])
            .unwrap();
        git.ejecutar(&["mv", "--", ".env.test", "renombrado"])
            .unwrap();
        assert_eq!(
            diff_trabajo(&git, "renombrado").unwrap_err().codigo(),
            "protegido"
        );
        assert_eq!(
            armar_completos(&git, &["renombrado"]).unwrap_err().codigo(),
            "protegido"
        );
        fs::remove_file(git.carpeta().join("ruta")).unwrap();
        fs::create_dir(git.carpeta().join("ruta")).unwrap();
        fs::write(git.carpeta().join("ruta/.env"), "prueba protegida").unwrap();
        let borrado = diff_trabajo(&git, "ruta").unwrap();
        assert_eq!(borrado.bloques.len(), 1);
        assert_eq!(borrado.bloques[0].lineas[0].texto, "archivo original");
    }

    #[test]
    fn incluye_parte_de_un_archivo_nuevo() {
        let (_tmp, git) = repo_temporal();
        let ruta = "-música.txt";
        fs::write(git.carpeta().join(ruta), "uno\ndos").unwrap();
        let cambios = diff_trabajo(&git, ruta).unwrap();
        let seleccion = ids(&cambios, |l| l.nueva == Some(2));
        armar_lineas(&git, ruta, seleccion, &cambios.version).unwrap();
        assert_eq!(en_indice(&git, ruta), "dos");
    }

    #[test]
    fn aplica_varios_bloques_con_desplazamientos_y_archivos_eliminados() {
        let (_tmp, git) = repo_temporal();
        let ruta = "dir/archivo";
        fs::create_dir(git.carpeta().join("dir")).unwrap();
        let antes = (1..=30).map(|i| format!("línea {i}\n")).collect::<String>();
        fs::write(git.carpeta().join(ruta), &antes).unwrap();
        git.ejecutar(&["add", "--", ruta]).unwrap();
        git.ejecutar(&["commit", "-m", "test: archivo inicial"])
            .unwrap();
        let despues = antes
            .replace("línea 1\n", "uno\ndos\n")
            .replace("línea 16\n", "")
            .replace("línea 30\n", "fin\n");
        fs::write(git.carpeta().join(ruta), &despues).unwrap();
        let cambios = diff_trabajo(&git, ruta).unwrap();
        assert_eq!(cambios.bloques.len(), 3);
        let seleccion = cambios
            .bloques
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != 1)
            .flat_map(|(_, b)| &b.lineas)
            .filter(|l| l.tipo != ' ')
            .map(|l| l.id)
            .collect::<Vec<_>>();
        armar_lineas(&git, ruta, seleccion, &cambios.version).unwrap();
        let esperado = antes
            .replace("línea 1\n", "uno\ndos\n")
            .replace("línea 30\n", "fin\n");
        assert_eq!(en_indice(&git, "dir/archivo"), esperado);

        // Archivo borrado junto con su carpeta: se puede quitar solo una línea.
        fs::remove_dir_all(git.carpeta().join("dir")).unwrap();
        let cambios = diff_trabajo(&git, ruta).unwrap();
        armar_lineas(
            &git,
            ruta,
            ids(&cambios, |l| l.anterior == Some(1)),
            &cambios.version,
        )
        .unwrap();
        assert_eq!(
            en_indice(&git, "dir/archivo"),
            antes.replace("línea 1\n", "")
        );
    }

    #[test]
    fn arma_completos_con_renombres_altas_y_bajas() {
        let (_tmp, git) = repo_temporal();
        for ruta in ["a.txt", "c.txt", "queda.txt"] {
            fs::write(git.carpeta().join(ruta), ruta).unwrap();
        }
        git.ejecutar(&["add", "."]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", "test: base"]).unwrap();
        git.ejecutar(&["mv", "--", "a.txt", "b.txt"]).unwrap();
        fs::remove_file(git.carpeta().join("c.txt")).unwrap();
        fs::write(git.carpeta().join("d.txt"), "nuevo\n").unwrap();
        fs::write(git.carpeta().join("queda.txt"), "sin marcar\n").unwrap();
        armar_completos(&git, &["b.txt", "c.txt", "d.txt"]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", "test: selección"])
            .unwrap();
        let arbol = git
            .ejecutar(&["ls-tree", "--name-only", "HEAD"])
            .unwrap()
            .stdout;
        assert_eq!(arbol, "README.md\nb.txt\nd.txt\nqueda.txt\n");
        assert_eq!(
            git.ejecutar(&["show", "HEAD:queda.txt"]).unwrap().stdout,
            "queda.txt"
        );
        let resto = estado(&git).unwrap();
        assert_eq!(resto.archivos.len(), 1);
        assert_eq!(resto.archivos[0].ruta, "queda.txt");
    }

    #[test]
    fn lo_no_elegido_sale_del_indice_aunque_estuviera_preparado() {
        let (_tmp, git) = repo_temporal();
        fs::write(git.carpeta().join("README.md"), "preparado\n").unwrap();
        fs::write(git.carpeta().join("otro.txt"), "otro\n").unwrap();
        git.ejecutar(&["add", "--", "README.md"]).unwrap();
        armar_completos(&git, &["otro.txt"]).unwrap();
        let preparados = git
            .ejecutar(&["diff", "--cached", "--name-only"])
            .unwrap()
            .stdout;
        assert_eq!(preparados, "otro.txt\n");
    }

    #[test]
    fn bloquea_protegidos_y_enlaces_externos_y_avisa_para_binarios_y_grandes() {
        use std::os::unix::fs::symlink;
        let (_tmp, git) = repo_temporal();
        for ruta in [".env.g", "server.pem"] {
            fs::write(git.carpeta().join(ruta), b"prueba").unwrap();
            assert_eq!(diff_trabajo(&git, ruta).unwrap_err().codigo(), "protegido");
            assert_eq!(
                armar_completos(&git, &[ruta]).unwrap_err().codigo(),
                "protegido"
            );
        }
        fs::write(git.carpeta().join("binario"), b"a\0b").unwrap();
        fs::write(
            git.carpeta().join("grande"),
            vec![b'a'; LIMITE_DIFF as usize + 1],
        )
        .unwrap();
        assert!(
            diff_trabajo(&git, "binario")
                .unwrap()
                .aviso
                .unwrap()
                .contains("binario")
        );
        assert!(
            diff_trabajo(&git, "grande")
                .unwrap()
                .aviso
                .unwrap()
                .contains("grande")
        );
        symlink("/dev/null", git.carpeta().join("enlace")).unwrap();
        assert_eq!(
            diff_trabajo(&git, "enlace").unwrap_err().codigo(),
            "fuera_del_workspace"
        );
        symlink(".env.g", git.carpeta().join("alias")).unwrap();
        assert_eq!(
            diff_trabajo(&git, "alias").unwrap_err().codigo(),
            "protegido"
        );
    }

    #[test]
    fn rechaza_lineas_de_un_diff_viejo_sin_tocar_el_indice_y_trata_rutas_literales() {
        let (_tmp, git) = repo_temporal();
        let ruta = ":(glob)*";
        fs::write(git.carpeta().join(ruta), "uno\n").unwrap();
        fs::write(git.carpeta().join("otro"), "otro\n").unwrap();
        fs::write(git.carpeta().join("README.md"), "preparado\n").unwrap();
        git.ejecutar(&["add", "--", "README.md"]).unwrap();
        let cambios = diff_trabajo(&git, ruta).unwrap();
        fs::write(git.carpeta().join(ruta), "dos\n").unwrap();
        assert_eq!(
            armar_lineas(&git, ruta, ids(&cambios, |_| true), &cambios.version)
                .unwrap_err()
                .codigo(),
            "cambio_en_disco"
        );
        assert_eq!(en_indice(&git, "README.md"), "preparado\n", "nada se tocó");
        armar_completos(&git, &[ruta]).unwrap();
        let preparados = git
            .ejecutar(&["diff", "--cached", "--name-only", "-z"])
            .unwrap()
            .stdout;
        assert_eq!(preparados, format!("{ruta}\0"));
        assert_eq!(
            armar_completos(&git, &["no-existe"]).unwrap_err().codigo(),
            "cambio_desactualizado"
        );
        assert_eq!(
            armar_completos(&git, &["otro", "otro"])
                .unwrap_err()
                .codigo(),
            "seleccion_invalida"
        );
    }

    /// RP-01: `cargo test [--release] mide_el_diff_por_clic -- --ignored --nocapture`.
    /// Repo de 151 archivos con diffs de unas 20, 300 y 3000 líneas. Con
    /// `ARGOS_MEDIR_REPO` y `ARGOS_MEDIR_RUTA` mide además un archivo de un repo
    /// real (solo lectura: `GIT_OPTIONAL_LOCKS=0`).
    #[test]
    #[ignore = "medición, no prueba"]
    fn mide_el_diff_por_clic() {
        let (_tmp, git) = repo_temporal();
        let carpeta = git.carpeta();
        let texto = |n: usize, marca: &str| -> String {
            (0..n)
                .map(|i| format!("    private int campo{i} = {i}; // {marca}\n"))
                .collect()
        };
        fs::create_dir(carpeta.join("src")).unwrap();
        for f in 0..150 {
            fs::write(carpeta.join(format!("src/Clase{f}.java")), texto(1600, "a")).unwrap();
        }
        git.ejecutar(&["add", "."]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", "test: base"]).unwrap();
        let mut casos = Vec::new();
        for (f, cambiadas) in [(0, 7), (1, 147), (2, 1497)] {
            let ruta = format!("src/Clase{f}.java");
            let mut nuevo = texto(1600, "a");
            nuevo.replace_range(.., &{
                let mut lineas: Vec<String> = nuevo.lines().map(str::to_string).collect();
                for linea in lineas.iter_mut().skip(50).take(cambiadas) {
                    *linea = linea.replace("// a", "// b");
                }
                lineas.join("\n") + "\n"
            });
            fs::write(carpeta.join(&ruta), nuevo).unwrap();
            casos.push(ruta);
        }
        let medir = |nombre: &str, f: &dyn Fn()| {
            f();
            let mut tiempos: Vec<_> = (0..9)
                .map(|_| {
                    let inicio = std::time::Instant::now();
                    f();
                    inicio.elapsed()
                })
                .collect();
            tiempos.sort();
            println!("{nombre}: mediana {:?}", tiempos[4]);
        };
        // El estado detallado de la recarga deja lista la caché del último estado.
        drop(estado_detallado(&git, None).unwrap());
        medir("estado", &|| drop(estado(&git).unwrap()));
        for ruta in &casos {
            let lineas = diff_trabajo(&git, ruta)
                .unwrap()
                .bloques
                .iter()
                .map(|b| b.lineas.len())
                .sum::<usize>();
            medir(&format!("diff_trabajo {lineas} líneas"), &|| {
                drop(diff_trabajo(&git, ruta).unwrap())
            });
        }
        if let (Ok(repo), Ok(ruta)) = (
            std::env::var("ARGOS_MEDIR_REPO"),
            std::env::var("ARGOS_MEDIR_RUTA"),
        ) {
            let real = Git::nuevo(Path::new(&repo).canonicalize().unwrap());
            drop(estado_detallado(&real, None).unwrap());
            medir("repo real: estado", &|| drop(estado(&real).unwrap()));
            medir("repo real: diff_trabajo", &|| {
                drop(diff_trabajo(&real, &ruta).unwrap())
            });
        }
    }
}
