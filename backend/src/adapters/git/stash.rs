//! Lote I: comandos de Git de stash y de descarte, construidos sobre `super::Git`.
//!
//! Este archivo solo habla con Git. Las reglas (nombres, confirmaciones,
//! archivos protegidos) viven en `application/stash.rs`.
//!
//! Todas las rutas llegan a Git detrás de `--` y con `--literal-pathspecs`, de
//! modo que un nombre de archivo nunca se interpreta como opción ni como patrón.

use super::cambios::interpretar_numstat;
use super::{Git, Salida};
use crate::error::{ArgosError, Resultado};
use std::collections::{BTreeMap, HashMap};

/// Tope de caracteres del diff que se entrega a la interfaz.
const MAX_DIFF: usize = 1024 * 1024;

/// Un archivo dentro de un stash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivoStash {
    pub ruta: String,
    /// `M`, `A`, `D`, `T`. Los archivos sin seguimiento se guardan como `A`.
    pub estado: String,
    pub no_seguido: bool,
    /// Líneas agregadas y quitadas; `None` en binarios.
    pub cifras: Option<(u32, u32)>,
}

/// Una entrada de `git stash list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaStash {
    pub indice: usize,
    pub nombre: String,
    pub rama: Option<String>,
    /// Fecha del stash en formato ISO 8601 estricto.
    pub fecha: String,
}

/// Una línea de `git status --porcelain`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaEstado {
    /// Columna del índice (`X`).
    pub x: char,
    /// Columna del árbol de trabajo (`Y`).
    pub y: char,
    pub ruta: String,
    /// Ruta anterior si fue renombrado o copiado.
    pub origen: Option<String>,
}

impl EntradaEstado {
    pub fn sin_seguimiento(&self) -> bool {
        self.x == '?' && self.y == '?'
    }

    pub fn con_conflicto(&self) -> bool {
        matches!(
            (self.x, self.y),
            ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D')
        )
    }
}

/// `stash@{n}`. El índice es numérico: nunca entra texto de la interfaz.
pub fn referencia(indice: usize) -> String {
    format!("stash@{{{indice}}}")
}

fn ejecutar_literal(git: &Git, args: &[&str]) -> Resultado<Salida> {
    let mut todos = vec!["--literal-pathspecs"];
    todos.extend_from_slice(args);
    git.ejecutar(&todos)
}

/// Estado del árbol de trabajo, con cada archivo sin seguimiento por separado.
pub fn estado(git: &Git) -> Resultado<Vec<EntradaEstado>> {
    let salida = git.ejecutar(&["status", "--porcelain=v1", "-z", "-uall"])?;
    let mut partes = salida.stdout.split('\0').filter(|p| !p.is_empty());
    let mut entradas = Vec::new();
    while let Some(parte) = partes.next() {
        let mut letras = parte.chars();
        let (Some(x), Some(y)) = (letras.next(), letras.next()) else {
            continue;
        };
        let ruta: String = parte.chars().skip(3).collect();
        let origen = if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            partes.next().map(str::to_string)
        } else {
            None
        };
        entradas.push(EntradaEstado { x, y, ruta, origen });
    }
    Ok(entradas)
}

/// Hay algo que guardar: cambios en archivos seguidos o, si `con_no_seguidos`, archivos nuevos.
pub fn hay_cambios(git: &Git, con_no_seguidos: bool) -> Resultado<bool> {
    Ok(estado(git)?
        .iter()
        .any(|e| con_no_seguidos || !e.sin_seguimiento()))
}

/// `git stash push` limitado a `rutas`; sin rutas guarda todos los cambios.
pub fn guardar_rutas(
    git: &Git,
    mensaje: &str,
    con_no_seguidos: bool,
    rutas: &[String],
) -> Resultado<()> {
    let mut args = vec!["stash", "push"];
    if con_no_seguidos {
        args.push("--include-untracked");
    }
    args.extend(["-m", mensaje]);
    if !rutas.is_empty() {
        args.push("--");
        args.extend(rutas.iter().map(String::as_str));
    }
    git.ejecutar(&args)?;
    Ok(())
}

pub fn existe(git: &Git, indice: usize) -> Resultado<bool> {
    let r = referencia(indice);
    let salida = git.ejecutar_sin_fallar(&["rev-parse", "--verify", "--quiet", &r], None)?;
    Ok(salida.codigo == 0)
}

/// Identificador (hash) del commit de un stash.
pub fn hash(git: &Git, indice: usize) -> Resultado<String> {
    let r = referencia(indice);
    Ok(git
        .ejecutar(&["rev-parse", "--verify", "--quiet", &r])?
        .stdout
        .trim()
        .to_string())
}

/// Lista los stashes, del más reciente al más antiguo.
pub fn listar(git: &Git) -> Resultado<Vec<EntradaStash>> {
    let salida = git.ejecutar(&["stash", "list", "--format=%gd%x1f%cI%x1f%gs%x1e"])?;
    let mut lista = Vec::new();
    for registro in salida.stdout.split('\x1e') {
        let registro = registro.trim_matches(['\n', '\r']);
        if registro.is_empty() {
            continue;
        }
        let mut campos = registro.splitn(3, '\x1f');
        let (Some(gd), Some(fecha), Some(asunto)) = (campos.next(), campos.next(), campos.next())
        else {
            continue;
        };
        let Some(indice) = gd
            .strip_prefix("stash@{")
            .and_then(|r| r.strip_suffix('}'))
            .and_then(|n| n.parse::<usize>().ok())
        else {
            continue;
        };
        let (rama, nombre) = separar_asunto(asunto);
        lista.push(EntradaStash {
            indice,
            nombre,
            rama,
            fecha: fecha.to_string(),
        });
    }
    Ok(lista)
}

/// Git escribe `On <rama>: <mensaje>` o `WIP on <rama>: <hash> <asunto>`.
fn separar_asunto(asunto: &str) -> (Option<String>, String) {
    for prefijo in ["On ", "WIP on "] {
        if let Some(resto) = asunto.strip_prefix(prefijo)
            && let Some((rama, nombre)) = resto.split_once(": ")
        {
            return (Some(rama.to_string()), nombre.to_string());
        }
    }
    (None, asunto.to_string())
}

/// Archivos de un stash: los seguidos y, si los hay, los sin seguimiento.
pub fn archivos(git: &Git, indice: usize) -> Resultado<Vec<ArchivoStash>> {
    let r = referencia(indice);
    let base = format!("{r}^1");
    let mut lista = Vec::new();
    let seguidos = git.ejecutar(&[
        "diff",
        "--name-status",
        "-z",
        "--no-renames",
        "--no-ext-diff",
        &base,
        &r,
    ])?;
    let cifras = cifras_entre(git, "diff", &[&base, &r])?;
    let mut partes = seguidos.stdout.split('\0').filter(|p| !p.is_empty());
    while let (Some(estado), Some(ruta)) = (partes.next(), partes.next()) {
        lista.push(ArchivoStash {
            ruta: ruta.to_string(),
            estado: estado.chars().take(1).collect(),
            no_seguido: false,
            cifras: cifras.get(ruta).copied().flatten(),
        });
    }
    if let Some(tercero) = no_seguidos(git, indice)? {
        let cifras = cifras_entre(
            git,
            "diff-tree",
            &["-r", "--root", "--no-commit-id", &tercero],
        )?;
        let nuevos = git.ejecutar(&["ls-tree", "-r", "--name-only", "-z", &tercero])?;
        for ruta in nuevos.stdout.split('\0').filter(|p| !p.is_empty()) {
            lista.push(ArchivoStash {
                ruta: ruta.to_string(),
                estado: "A".into(),
                no_seguido: true,
                cifras: cifras.get(ruta).copied().flatten(),
            });
        }
    }
    Ok(lista)
}

/// `stash@{n}^3`, el commit con los archivos sin seguimiento, si el stash lo tiene.
pub fn no_seguidos(git: &Git, indice: usize) -> Resultado<Option<String>> {
    let tercero = format!("{}^3", referencia(indice));
    let salida = git.ejecutar_sin_fallar(&["rev-parse", "--verify", "--quiet", &tercero], None)?;
    Ok((salida.codigo == 0).then_some(tercero))
}

/// Cifras `+a −d` por ruta de un `diff` o `diff-tree`. Si Git falla, no hay cifras.
fn cifras_entre(
    git: &Git,
    comando: &str,
    resto: &[&str],
) -> Resultado<HashMap<String, Option<(u32, u32)>>> {
    let mut args = vec![
        comando,
        "--numstat",
        "-z",
        "--no-renames",
        "--no-ext-diff",
        "--no-textconv",
    ];
    args.extend_from_slice(resto);
    let salida = git.ejecutar_sin_fallar(&args, None)?;
    Ok(if salida.codigo == 0 {
        interpretar_numstat(&salida.stdout)
    } else {
        HashMap::new()
    })
}

// ---- recuperar algunos archivos de un stash ----
//
// Git no tiene `stash pop` parcial. Se escribe en el árbol de trabajo la versión
// del stash de cada archivo elegido (`restore --source`) y, en un pop, se crea un
// stash nuevo sin esos archivos (árboles con `mktree`, commits con `commit-tree`)
// que reemplaza al anterior. Nada de esto toca el índice ni el árbol de trabajo
// salvo `restaurar_desde` y `agregar`.

/// Entrada de un árbol tal como la escribe `ls-tree`: `modo tipo hash`.
pub type EntradaArbol = String;

/// Entradas (`modo tipo hash`) de `rutas` en el commit o árbol `origen`. Una ruta
/// que no existe allí no aparece en el resultado.
pub fn entradas(
    git: &Git,
    origen: &str,
    rutas: &[String],
) -> Resultado<HashMap<String, EntradaArbol>> {
    let mut mapa = HashMap::new();
    if rutas.is_empty() {
        return Ok(mapa);
    }
    let mut args = vec!["--literal-pathspecs", "ls-tree", "-r", "-z", origen, "--"];
    args.extend(rutas.iter().map(String::as_str));
    let salida = git.ejecutar(&args)?.stdout;
    exigir_texto(&salida)?;
    for registro in salida.split_terminator('\0') {
        let (meta, ruta) = registro.split_once('\t').ok_or_else(arbol_invalido)?;
        if rutas.iter().any(|r| r == ruta) {
            mapa.insert(ruta.to_string(), meta.to_string());
        }
    }
    Ok(mapa)
}

/// Hash de `objeto` (por ejemplo `stash@{0}^{tree}`).
pub fn resolver(git: &Git, objeto: &str) -> Resultado<String> {
    Ok(git
        .ejecutar(&[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            objeto,
        ])?
        .stdout
        .trim()
        .to_string())
}

/// Asunto de la entrada `stash@{n}` en el reflog (`On <rama>: <nombre>`).
pub fn asunto(git: &Git, indice: usize) -> Resultado<String> {
    let r = referencia(indice);
    Ok(git
        .ejecutar(&["log", "-g", "-1", "--format=%gs", &r, "--"])?
        .stdout
        .trim_end()
        .to_string())
}

/// Mensaje completo de un commit.
pub fn mensaje(git: &Git, commit: &str) -> Resultado<String> {
    Ok(git
        .ejecutar(&["log", "-1", "--format=%B", commit, "--"])?
        .stdout
        .trim_end()
        .to_string())
}

/// Copia de `arbol` con cada ruta de `cambios` reemplazada por su entrada o
/// quitada (`None`). Solo se reescriben las carpetas que llevan a esas rutas.
/// Devuelve `None` si el árbol queda vacío.
pub fn reescribir_arbol(
    git: &Git,
    arbol: Option<&str>,
    cambios: &[(&str, Option<&str>)],
) -> Resultado<Option<String>> {
    let mut actuales: BTreeMap<String, String> = BTreeMap::new();
    if let Some(arbol) = arbol {
        let salida = git.ejecutar(&["ls-tree", "-z", arbol])?.stdout;
        exigir_texto(&salida)?;
        for registro in salida.split_terminator('\0') {
            let (meta, nombre) = registro.split_once('\t').ok_or_else(arbol_invalido)?;
            actuales.insert(nombre.to_string(), meta.to_string());
        }
    }
    let mut carpetas: BTreeMap<&str, Vec<(&str, Option<&str>)>> = BTreeMap::new();
    for (ruta, entrada) in cambios {
        match ruta.split_once('/') {
            Some((carpeta, resto)) => carpetas.entry(carpeta).or_default().push((resto, *entrada)),
            None => {
                match entrada {
                    Some(meta) => actuales.insert((*ruta).to_string(), (*meta).to_string()),
                    None => actuales.remove(*ruta),
                };
            }
        }
    }
    for (carpeta, internos) in carpetas {
        let subarbol = actuales.get(carpeta).and_then(|meta| {
            let mut campos = meta.split(' ');
            let tipo = campos.nth(1)?;
            (tipo == "tree")
                .then(|| campos.next())
                .flatten()
                .map(str::to_string)
        });
        match reescribir_arbol(git, subarbol.as_deref(), &internos)? {
            Some(hash) => actuales.insert(carpeta.to_string(), format!("040000 tree {hash}")),
            None => actuales.remove(carpeta),
        };
    }
    if actuales.is_empty() {
        return Ok(None);
    }
    Ok(Some(crear_arbol(git, &actuales)?))
}

/// Crea un árbol con las entradas dadas (`nombre` → `modo tipo hash`).
pub fn crear_arbol(git: &Git, entradas: &BTreeMap<String, String>) -> Resultado<String> {
    let mut entrada = String::new();
    for (nombre, meta) in entradas {
        entrada.push_str(meta);
        entrada.push('\t');
        entrada.push_str(nombre);
        entrada.push('\0');
    }
    Ok(git
        .ejecutar_con_entrada(&["mktree", "-z"], entrada.as_bytes())?
        .stdout
        .trim()
        .to_string())
}

/// Crea un commit con `arbol`, `padres` y `mensaje`, sin firmar, como hace `git stash`.
pub fn crear_commit(git: &Git, arbol: &str, padres: &[&str], mensaje: &str) -> Resultado<String> {
    let mut args = vec!["commit-tree", "--no-gpg-sign"];
    for padre in padres {
        args.extend(["-p", *padre]);
    }
    args.extend(["-F", "-", arbol]);
    Ok(git
        .ejecutar_con_entrada(&args, mensaje.as_bytes())?
        .stdout
        .trim()
        .to_string())
}

/// Escribe en el árbol de trabajo la versión de `rutas` que hay en `origen`, sin
/// tocar el índice. Una ruta seguida que no existe en `origen` se borra.
pub fn restaurar_desde(git: &Git, origen: &str, rutas: &[String]) -> Resultado<()> {
    if rutas.is_empty() {
        return Ok(());
    }
    let fuente = format!("--source={origen}");
    let mut args = vec![
        "--literal-pathspecs",
        "restore",
        &fuente,
        "--worktree",
        "--",
    ];
    args.extend(rutas.iter().map(String::as_str));
    git.ejecutar(&args)?;
    Ok(())
}

/// Agrega archivos al índice, como deja `stash pop` los archivos nuevos que estaban preparados.
pub fn agregar(git: &Git, rutas: &[String]) -> Resultado<()> {
    if rutas.is_empty() {
        return Ok(());
    }
    let mut args = vec!["--literal-pathspecs", "add", "--"];
    args.extend(rutas.iter().map(String::as_str));
    git.ejecutar(&args)?;
    Ok(())
}

/// Las rutas con bytes que no son UTF-8 no se pueden reescribir sin dañarlas.
fn exigir_texto(salida: &str) -> Resultado<()> {
    if salida.contains('\u{fffd}') {
        return Err(arbol_invalido());
    }
    Ok(())
}

fn arbol_invalido() -> ArgosError {
    ArgosError::Dominio {
        codigo: "stash_no_parcial",
        mensaje: "Este stash no se puede recuperar por partes: recupéralo completo".into(),
    }
}

/// Diff de un archivo del stash. Devuelve el texto y si se recortó.
pub fn diff(git: &Git, indice: usize, archivo: &ArchivoStash) -> Resultado<(String, bool)> {
    let r = referencia(indice);
    let salida = if archivo.no_seguido {
        let tercero = format!("{r}^3");
        ejecutar_literal(
            git,
            &[
                "show",
                "--format=",
                "--no-color",
                "--no-ext-diff",
                &tercero,
                "--",
                &archivo.ruta,
            ],
        )?
    } else {
        let base = format!("{r}^1");
        ejecutar_literal(
            git,
            &[
                "diff",
                "--no-color",
                "--no-ext-diff",
                &base,
                &r,
                "--",
                &archivo.ruta,
            ],
        )?
    };
    let mut texto = salida.stdout;
    let truncado = texto.chars().count() > MAX_DIFF;
    if truncado {
        texto = texto.chars().take(MAX_DIFF).collect();
    }
    Ok((texto, truncado))
}

/// Aplica un stash (`apply`) o lo aplica y lo quita (`pop`). Devuelve la salida
/// sin fallar para que el llamador distinga un conflicto de otro error.
pub fn aplicar(git: &Git, indice: usize, quitar: bool) -> Resultado<Salida> {
    let r = referencia(indice);
    let accion = if quitar { "pop" } else { "apply" };
    git.ejecutar_sin_fallar(&["stash", accion, &r], None)
}

/// Guarda un commit de stash ya existente con otro mensaje (`git stash store`).
pub fn almacenar(git: &Git, hash: &str, mensaje: &str) -> Resultado<()> {
    git.ejecutar(&["stash", "store", "-m", mensaje, hash])?;
    Ok(())
}

pub fn eliminar(git: &Git, indice: usize) -> Resultado<()> {
    let r = referencia(indice);
    git.ejecutar(&["stash", "drop", "--quiet", &r])?;
    Ok(())
}

/// Devuelve archivos al estado de HEAD, en el índice y en el árbol de trabajo.
pub fn restaurar_desde_head(git: &Git, rutas: &[String]) -> Resultado<()> {
    if rutas.is_empty() {
        return Ok(());
    }
    let mut args = vec![
        "--literal-pathspecs",
        "restore",
        "--source=HEAD",
        "--staged",
        "--worktree",
        "--",
    ];
    args.extend(rutas.iter().map(String::as_str));
    git.ejecutar(&args)?;
    Ok(())
}

/// Saca archivos nuevos del índice sin tocar el disco.
pub fn quitar_del_indice(git: &Git, rutas: &[String]) -> Resultado<()> {
    if rutas.is_empty() {
        return Ok(());
    }
    let mut args = vec!["--literal-pathspecs", "rm", "--cached", "-q", "-f", "--"];
    args.extend(rutas.iter().map(String::as_str));
    git.ejecutar(&args)?;
    Ok(())
}

/// Mueve un archivo sin seguimiento a la Papelera. Nunca usa `git clean`.
pub fn enviar_a_papelera(git: &Git, ruta: &str) -> Resultado<bool> {
    use std::path::{Component, Path};
    let relativa = Path::new(ruta);
    if relativa.is_absolute()
        || relativa
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(ArgosError::RutaInvalida(ruta.to_string()));
    }
    let raiz = git.carpeta().canonicalize()?;
    let destino = raiz.join(relativa);
    let Ok(meta) = std::fs::symlink_metadata(&destino) else {
        return Ok(false);
    };
    if meta.is_dir() {
        return Ok(false);
    }
    // El directorio que contiene al archivo debe seguir dentro del repo.
    let padre = destino
        .parent()
        .ok_or_else(|| ArgosError::RutaInvalida(ruta.to_string()))?
        .canonicalize()?;
    if !padre.starts_with(&raiz) {
        return Err(ArgosError::FueraDelWorkspace);
    }
    mover_a_papelera(&destino)?;
    Ok(true)
}

#[cfg(target_os = "macos")]
fn mover_a_papelera(ruta: &std::path::Path) -> Resultado<()> {
    use trash::TrashContext;
    use trash::macos::{DeleteMethod, TrashContextExtMacos};
    let mut contexto = TrashContext::default();
    contexto.set_delete_method(DeleteMethod::NsFileManager);
    contexto
        .delete(ruta)
        .map_err(|_| ArgosError::Io("no se pudo mover a la Papelera".into()))
}

#[cfg(not(target_os = "macos"))]
fn mover_a_papelera(ruta: &std::path::Path) -> Resultado<()> {
    trash::delete(ruta).map_err(|_| ArgosError::Io("no se pudo mover a la Papelera".into()))
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::repo_temporal;
    use super::*;
    use std::fs;

    #[test]
    fn separa_el_asunto_de_git() {
        assert_eq!(
            separar_asunto("On main: mi trabajo"),
            (Some("main".into()), "mi trabajo".into())
        );
        assert_eq!(
            separar_asunto("WIP on feature/x: abc1234 feat: algo"),
            (Some("feature/x".into()), "abc1234 feat: algo".into())
        );
        assert_eq!(separar_asunto("suelto"), (None, "suelto".into()));
    }

    #[test]
    fn guarda_lista_y_describe_un_stash() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "# cambiado\n").unwrap();
        fs::write(t.path().join("nuevo.txt"), "nuevo\n").unwrap();
        assert!(hay_cambios(&git, false).unwrap());
        guardar_rutas(&git, "mi trabajo", true, &[]).unwrap();
        let lista = listar(&git).unwrap();
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].indice, 0);
        assert_eq!(lista[0].nombre, "mi trabajo");
        assert_eq!(lista[0].rama.as_deref(), Some("main"));
        let mut archivos = archivos(&git, 0).unwrap();
        archivos.sort_by(|a, b| a.ruta.cmp(&b.ruta));
        assert_eq!(archivos.len(), 2);
        assert_eq!(archivos[0].ruta, "README.md");
        assert!(!archivos[0].no_seguido);
        assert_eq!(archivos[1].ruta, "nuevo.txt");
        assert!(archivos[1].no_seguido);
        assert!(!hay_cambios(&git, true).unwrap());
    }

    #[test]
    fn el_diff_de_un_archivo_seguido_y_de_uno_nuevo() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "# cambiado\n").unwrap();
        fs::write(t.path().join("nuevo.txt"), "contenido nuevo\n").unwrap();
        guardar_rutas(&git, "d", true, &[]).unwrap();
        let todos = archivos(&git, 0).unwrap();
        for a in &todos {
            let (texto, truncado) = diff(&git, 0, a).unwrap();
            assert!(!truncado);
            if a.no_seguido {
                assert!(texto.contains("+contenido nuevo"), "{texto}");
            } else {
                assert!(texto.contains("+# cambiado"), "{texto}");
            }
        }
    }

    #[test]
    fn sin_incluir_nuevos_no_los_considera_cambios() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("nuevo.txt"), "x\n").unwrap();
        assert!(!hay_cambios(&git, false).unwrap());
        assert!(hay_cambios(&git, true).unwrap());
    }

    #[test]
    fn aplica_y_elimina() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "# cambiado\n").unwrap();
        guardar_rutas(&git, "a", false, &[]).unwrap();
        assert_eq!(
            fs::read_to_string(t.path().join("README.md")).unwrap(),
            "# prueba\n"
        );
        assert!(aplicar(&git, 0, false).unwrap().codigo == 0);
        assert_eq!(listar(&git).unwrap().len(), 1, "apply conserva el stash");
        assert_eq!(
            fs::read_to_string(t.path().join("README.md")).unwrap(),
            "# cambiado\n"
        );
        eliminar(&git, 0).unwrap();
        assert!(listar(&git).unwrap().is_empty());
        assert!(!existe(&git, 0).unwrap());
    }

    #[test]
    fn lee_el_estado_con_renombres_y_nuevos() {
        let (t, git) = repo_temporal();
        git.ejecutar(&["mv", "README.md", "LEEME.md"]).unwrap();
        fs::write(t.path().join("suelto.txt"), "x\n").unwrap();
        let e = estado(&git).unwrap();
        let r = e.iter().find(|e| e.x == 'R').unwrap();
        assert_eq!(r.ruta, "LEEME.md");
        assert_eq!(r.origen.as_deref(), Some("README.md"));
        assert!(
            e.iter()
                .any(|e| e.sin_seguimiento() && e.ruta == "suelto.txt")
        );
    }

    #[test]
    fn la_papelera_rechaza_rutas_que_salen_del_repo() {
        let (_t, git) = repo_temporal();
        assert!(enviar_a_papelera(&git, "../fuera.txt").is_err());
        assert!(enviar_a_papelera(&git, "/etc/hosts").is_err());
    }
}
