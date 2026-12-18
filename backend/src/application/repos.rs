//! Registro de repositorios Git de cada workspace.
//!
//! Lote F. Todos los lotes resuelven un `repo_id` a una carpeta validada con
//! `obtener`/`git`; la interfaz usa `listar`, `detectar`, `agregar` y `quitar`.
//! Quitar un repo solo lo saca de la lista: no borra nada del disco.
//!
//! Un repo puede estar fuera del workspace («Otras ubicaciones», regla 1 de
//! `AGENTS.md`) solo si el usuario lo agrega a mano y la carpeta es la raíz de
//! un repositorio. `detectar` nunca busca fuera.

use crate::adapters::fs::rutas::canonicalizar_raiz;
use crate::adapters::git::Git;
use crate::domain::repo::Repo;
use crate::domain::workspace::Workspace;
use crate::error::{ArgosError, Resultado};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

/// Cómo se guarda cada repo en el archivo. Los del workspace son solo su raíz
/// (el formato de siempre); los externos llevan también su workspace, porque
/// su ruta no dice a cuál pertenecen.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Guardado {
    Raiz(PathBuf),
    Externo { raiz: PathBuf, workspace: String },
}

pub struct RegistroRepos {
    archivo: Option<PathBuf>,
    lista: Mutex<Vec<Repo>>,
    /// Entradas de otros workspaces. El módulo solo carga el workspace activo: al guardar
    /// se conservan tal cual para no perder los repos de los demás.
    otros: Vec<Guardado>,
}

impl RegistroRepos {
    /// `archivo` guarda las raíces como JSON. Descarta las que ya no existen.
    /// Hay que llamar a [`reasignar`](Self::reasignar) cuando se conocen los workspaces.
    pub fn cargar(archivo: Option<PathBuf>, workspaces: &[Workspace]) -> Self {
        let guardados: Vec<Guardado> = archivo
            .as_deref()
            .and_then(|a| fs::read(a).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let (propios, otros): (Vec<Guardado>, Vec<Guardado>) =
            guardados.into_iter().partition(|g| match g {
                Guardado::Raiz(r) => workspaces.iter().any(|w| r.starts_with(&w.raiz)),
                Guardado::Externo { workspace, .. } => workspaces.iter().any(|w| &w.id == workspace),
            });
        let lista = propios
            .iter()
            .filter_map(|g| match g {
                Guardado::Raiz(r) => workspaces.iter().find_map(|w| crear(w, r).ok()),
                Guardado::Externo { raiz, workspace } => workspaces
                    .iter()
                    .find(|w| &w.id == workspace)
                    .and_then(|w| crear_externo(w, raiz).ok()),
            })
            .collect();
        Self {
            archivo,
            lista: Mutex::new(lista),
            otros,
        }
    }

    pub fn listar(&self, workspace: &str) -> Vec<Repo> {
        self.bloquear()
            .iter()
            .filter(|r| r.workspace == workspace)
            .cloned()
            .collect()
    }

    pub fn obtener(&self, id: &str) -> Resultado<Repo> {
        self.bloquear()
            .iter()
            .find(|r| r.id == id)
            .cloned()
            .ok_or_else(|| ArgosError::RepoDesconocido(id.to_string()))
    }

    /// El `Git` listo para ejecutar comandos sobre el repo `id`. Es la forma
    /// de entrada de todos los comandos de los lotes G a J.
    pub fn git(&self, id: &str) -> Resultado<Git> {
        Ok(Git::nuevo(self.obtener(id)?.raiz))
    }

    /// Agrega la raíz de un repositorio elegida por el usuario. Si está fuera
    /// del workspace, queda como externo. La ruta debe ser absoluta, sin `..`.
    pub fn agregar(&self, ws: &Workspace, raiz: &Path) -> Resultado<Repo> {
        validar_entrada(raiz)?;
        let repo = match crear(ws, raiz) {
            Err(ArgosError::FueraDelWorkspace) => crear_externo(ws, raiz)?,
            otro => otro?,
        };
        self.registrar(repo)
    }

    fn registrar(&self, repo: Repo) -> Resultado<Repo> {
        let mut lista = self.bloquear();
        if let Some(existente) = lista.iter().find(|r| r.id == repo.id) {
            return Ok(existente.clone());
        }
        lista.push(repo.clone());
        self.guardar(&lista)?;
        Ok(repo)
    }

    /// Busca repositorios dentro del workspace y agrega los que no estaban.
    /// Devuelve todos los de ese workspace, ordenados por ruta.
    pub fn detectar(&self, ws: &Workspace) -> Resultado<Vec<Repo>> {
        for raiz in buscar_repos(&ws.raiz) {
            // Una carpeta que no se pueda agregar (por ejemplo, un enlace que
            // escapa) se omite sin detener la búsqueda. Nunca entra como externo.
            let _ = crear(ws, &raiz).and_then(|repo| self.registrar(repo));
        }
        let mut repos = self.listar(&ws.id);
        repos.sort_by(|a, b| a.ruta.cmp(&b.ruta));
        Ok(repos)
    }

    pub fn quitar(&self, id: &str) -> Resultado<()> {
        let mut lista = self.bloquear();
        let antes = lista.len();
        lista.retain(|r| r.id != id);
        if lista.len() == antes {
            return Err(ArgosError::RepoDesconocido(id.to_string()));
        }
        self.guardar(&lista)
    }

    fn bloquear(&self) -> std::sync::MutexGuard<'_, Vec<Repo>> {
        self.lista.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn guardar(&self, lista: &[Repo]) -> Resultado<()> {
        let Some(archivo) = &self.archivo else {
            return Ok(());
        };
        if let Some(c) = archivo.parent() {
            fs::create_dir_all(c)?;
        }
        let guardados: Vec<&Guardado> = self.otros.iter().collect();
        let propios: Vec<Guardado> = lista
            .iter()
            .map(|r| match r.externo {
                false => Guardado::Raiz(r.raiz.clone()),
                true => Guardado::Externo {
                    raiz: r.raiz.clone(),
                    workspace: r.workspace.clone(),
                },
            })
            .collect();
        let guardados: Vec<&Guardado> = guardados.into_iter().chain(&propios).collect();
        let json =
            serde_json::to_vec_pretty(&guardados).map_err(|e| ArgosError::Io(e.to_string()))?;
        fs::write(archivo, json)?;
        Ok(())
    }
}

/// Carpetas que nunca se recorren al buscar repositorios.
const IGNORADAS: [&str; 3] = ["node_modules", "target", "build"];
/// Cuántos niveles bajo la raíz se recorren y cuántos repos se devuelven como máximo.
const MAX_PROFUNDIDAD: usize = 6;
const MAX_REPOS: usize = 300;

/// Carpetas con `.git` bajo `raiz`. No sigue enlaces simbólicos ni entra en
/// carpetas ocultas, en `node_modules`, `target` ni `build`, ni dentro de un repo
/// ya encontrado (salvo la propia raíz).
pub(crate) fn buscar_repos(raiz: &Path) -> Vec<PathBuf> {
    let mut encontrados = Vec::new();
    let mut pendientes = vec![(raiz.to_path_buf(), 0usize)];
    while let Some((carpeta, nivel)) = pendientes.pop() {
        if encontrados.len() >= MAX_REPOS {
            break;
        }
        let es_repo = Git::es_repo(&carpeta);
        if es_repo {
            encontrados.push(carpeta.clone());
            if nivel > 0 {
                continue;
            }
        }
        if nivel >= MAX_PROFUNDIDAD {
            continue;
        }
        let Ok(entradas) = fs::read_dir(&carpeta) else {
            continue;
        };
        for entrada in entradas.flatten() {
            let nombre = entrada.file_name();
            let nombre = nombre.to_string_lossy();
            let es_carpeta = entrada.file_type().is_ok_and(|t| t.is_dir());
            if es_carpeta && !nombre.starts_with('.') && !IGNORADAS.contains(&nombre.as_ref()) {
                pendientes.push((entrada.path(), nivel + 1));
            }
        }
    }
    encontrados.sort();
    encontrados.truncate(MAX_REPOS);
    encontrados
}

fn crear(ws: &Workspace, raiz: &Path) -> Resultado<Repo> {
    let raiz = canonicalizar_raiz(raiz)?;
    let ruta = raiz
        .strip_prefix(&ws.raiz)
        .map_err(|_| ArgosError::FueraDelWorkspace)?;
    if !Git::es_repo(&raiz) {
        return Err(ArgosError::NoEsRepo(raiz.display().to_string()));
    }
    let ruta = ruta
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    let nombre = raiz
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| raiz.display().to_string());
    Ok(Repo {
        id: id_de(&raiz),
        nombre,
        workspace: ws.id.clone(),
        raiz,
        ruta,
        externo: false,
    })
}

/// Lo que se exige a la ruta que escribe o elige el usuario, antes de resolverla.
fn validar_entrada(raiz: &Path) -> Resultado<()> {
    if raiz.components().any(|c| c == Component::ParentDir) {
        return Err(ArgosError::RutaInvalida("no se permite «..»".into()));
    }
    if raiz.to_string_lossy().starts_with('-') {
        return Err(ArgosError::RutaInvalida("no puede empezar con «-»".into()));
    }
    Ok(())
}

/// Un repo fuera del workspace: la carpeta debe ser la raíz de un repositorio
/// (con `.git`), no un enlace simbólico ni una subcarpeta de otro repo.
fn crear_externo(ws: &Workspace, raiz: &Path) -> Resultado<Repo> {
    if raiz
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink())
    {
        return Err(ArgosError::RutaInvalida(
            "es un enlace simbólico: elige la carpeta real del repositorio".into(),
        ));
    }
    let raiz = canonicalizar_raiz(raiz)?;
    if !Git::es_repo(&raiz) {
        if let Some(contenedor) = raiz.ancestors().skip(1).find(|a| Git::es_repo(a)) {
            return Err(ArgosError::Dominio {
                codigo: "no_es_raiz_repo",
                mensaje: format!(
                    "«{}» está dentro de un repositorio, pero no es su raíz. Elige «{}».",
                    raiz.display(),
                    contenedor.display()
                ),
            });
        }
        return Err(ArgosError::NoEsRepo(raiz.display().to_string()));
    }
    let nombre = raiz
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| raiz.display().to_string());
    Ok(Repo {
        id: id_de(&raiz),
        nombre,
        workspace: ws.id.clone(),
        ruta: raiz.display().to_string(),
        raiz,
        externo: true,
    })
}

fn id_de(raiz: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in raiz.as_os_str().as_encoded_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("r{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::git::pruebas::repo_temporal;

    fn ws_de(git: &Git) -> Workspace {
        let raiz = git.carpeta().parent().unwrap().to_path_buf();
        Workspace {
            id: "ws".into(),
            nombre: "ws".into(),
            raiz,
        }
    }

    #[test]
    fn agrega_obtiene_y_quita() {
        let (_t, git) = repo_temporal();
        let ws = ws_de(&git);
        let registro = RegistroRepos::cargar(None, &[]);
        let repo = registro.agregar(&ws, git.carpeta()).unwrap();
        assert_eq!(
            registro.agregar(&ws, git.carpeta()).unwrap().id,
            repo.id,
            "no se duplica"
        );
        assert_eq!(registro.listar("ws"), vec![repo.clone()]);
        assert_eq!(registro.git(&repo.id).unwrap().carpeta(), git.carpeta());
        registro.quitar(&repo.id).unwrap();
        assert_eq!(
            registro.obtener(&repo.id).unwrap_err().codigo(),
            "repo_desconocido"
        );
    }

    #[test]
    fn rechaza_carpetas_que_no_son_repos_y_rutas_relativas() {
        let (t, git) = repo_temporal();
        let ws = ws_de(&git);
        let registro = RegistroRepos::cargar(None, &[]);
        let sin_repo = t.path().join("carpeta");
        std::fs::create_dir(&sin_repo).unwrap();
        assert_eq!(
            registro.agregar(&ws, &sin_repo).unwrap_err().codigo(),
            "no_es_repo"
        );
        assert_eq!(
            registro
                .agregar(&ws, Path::new("relativa"))
                .unwrap_err()
                .codigo(),
            "ruta_invalida"
        );
    }

    /// Un workspace vacío y, en otra carpeta temporal, un repo: el repo queda fuera.
    fn ws_vacio() -> (tempfile::TempDir, Workspace) {
        let tmp = tempfile::tempdir().unwrap();
        let raiz = tmp.path().canonicalize().unwrap();
        let ws = Workspace {
            id: "ws".into(),
            nombre: "ws".into(),
            raiz,
        };
        (tmp, ws)
    }

    #[test]
    fn agrega_un_repo_externo_y_lo_recuerda_entre_sesiones() {
        let (_w, ws) = ws_vacio();
        let (t, git) = repo_temporal();
        let archivo = t.path().join("config/repos.json");
        let a = RegistroRepos::cargar(Some(archivo.clone()), std::slice::from_ref(&ws));
        let repo = a.agregar(&ws, git.carpeta()).unwrap();
        assert!(repo.externo);
        assert_eq!(repo.workspace, "ws");
        assert_eq!(repo.raiz, git.carpeta());
        assert_eq!(repo.ruta, git.carpeta().display().to_string());
        assert_eq!(a.git(&repo.id).unwrap().carpeta(), git.carpeta());
        // Detectar no lo quita ni busca fuera del workspace.
        assert_eq!(a.detectar(&ws).unwrap(), vec![repo.clone()]);
        let b = RegistroRepos::cargar(Some(archivo), &[ws]);
        assert_eq!(b.listar("ws"), vec![repo]);
    }

    #[test]
    fn lee_el_formato_anterior_del_archivo() {
        let (t, git) = repo_temporal();
        let ws = ws_de(&git);
        let archivo = t.path().join("repos.json");
        std::fs::write(&archivo, serde_json::to_vec(&[git.carpeta()]).unwrap()).unwrap();
        let registro = RegistroRepos::cargar(Some(archivo), std::slice::from_ref(&ws));
        let repos = registro.listar("ws");
        assert_eq!(repos.len(), 1);
        assert!(!repos[0].externo);
    }

    #[test]
    fn rechaza_externos_que_no_son_la_raiz_de_un_repo() {
        let (_w, ws) = ws_vacio();
        let (t, git) = repo_temporal();
        let registro = RegistroRepos::cargar(None, &[]);
        let sub = git.carpeta().join("sub");
        std::fs::create_dir(&sub).unwrap();
        let error = registro.agregar(&ws, &sub).unwrap_err();
        assert_eq!(error.codigo(), "no_es_raiz_repo");
        assert!(error.to_string().contains("no es su raíz"), "{error}");
        let suelta = tempfile::tempdir().unwrap();
        assert_eq!(
            registro.agregar(&ws, suelta.path()).unwrap_err().codigo(),
            "no_es_repo"
        );
        // Una ruta que sale del workspace con «..».
        let con_puntos = ws.raiz.join("..").join(git.carpeta().file_name().unwrap());
        assert_eq!(
            registro.agregar(&ws, &con_puntos).unwrap_err().codigo(),
            "ruta_invalida"
        );
        // Un enlace simbólico a la raíz de un repo.
        let enlace = t.path().join("enlace");
        #[cfg(unix)]
        std::os::unix::fs::symlink(git.carpeta(), &enlace).unwrap();
        assert_eq!(
            registro.agregar(&ws, &enlace).unwrap_err().codigo(),
            "ruta_invalida"
        );
        assert!(registro.listar("ws").is_empty());
    }

    #[test]
    fn estado_diff_y_commit_funcionan_en_un_repo_externo() {
        use crate::adapters::git::cambios;
        use crate::application::cambios::commit;
        use crate::application::config_workspace::ConfigWorkspace;
        let (_w, ws) = ws_vacio();
        let (_t, origen) = repo_temporal();
        let registro = RegistroRepos::cargar(None, &[]);
        let repo = registro.agregar(&ws, origen.carpeta()).unwrap();
        let git = registro.git(&repo.id).unwrap();
        git.ejecutar(&["switch", "-q", "-c", "feature/externo"])
            .unwrap();
        std::fs::write(git.carpeta().join("README.md"), "# cambiado\n").unwrap();
        let estado = cambios::estado(&git).unwrap();
        assert_eq!(estado.archivos.len(), 1);
        assert_eq!(estado.archivos[0].ruta, "README.md");
        assert!(cambios::diff(&git, "README.md", false).is_ok());
        cambios::marcar_archivo(&git, "README.md", true).unwrap();
        let config = ConfigWorkspace::por_defecto("Banrural");
        commit(
            &git,
            &config,
            "feat: [RT-13] repo externo",
            "",
            |_| {},
            |_| {},
        )
        .unwrap();
        assert!(cambios::estado(&git).unwrap().archivos.is_empty());
        // Las rutas siguen limitadas a la raíz del repo.
        assert!(cambios::diff(&git, "../fuera.txt", false).is_err());
    }

    #[test]
    fn recuerda_los_repos_entre_sesiones() {
        let (t, git) = repo_temporal();
        let ws = ws_de(&git);
        let archivo = t.path().join("fuera/repos.json");
        let a = RegistroRepos::cargar(Some(archivo.clone()), std::slice::from_ref(&ws));
        let repo = a.agregar(&ws, git.carpeta()).unwrap();
        let b = RegistroRepos::cargar(Some(archivo), &[ws]);
        assert_eq!(b.listar("ws"), vec![repo]);
    }

    #[test]
    fn detecta_repos_respetando_ocultos_y_carpetas_ignoradas() {
        let tmp = tempfile::tempdir().unwrap();
        let raiz = tmp.path().canonicalize().unwrap();
        let ws = Workspace {
            id: "ws".into(),
            nombre: "ws".into(),
            raiz: raiz.clone(),
        };
        let crear_repo = |ruta: &str| {
            let c = raiz.join(ruta);
            std::fs::create_dir_all(&c).unwrap();
            Git::nuevo(&c).ejecutar(&["init", "-q"]).unwrap();
        };
        crear_repo("grupo/uno");
        crear_repo("grupo/sub/dos");
        crear_repo("suelto");
        crear_repo("node_modules/paquete");
        crear_repo("target/debug/x");
        crear_repo("build/y");
        crear_repo(".oculta/z");
        crear_repo("suelto/anidado");
        let registro = RegistroRepos::cargar(None, &[]);
        let rutas: Vec<String> = registro
            .detectar(&ws)
            .unwrap()
            .into_iter()
            .map(|r| r.ruta)
            .collect();
        assert_eq!(rutas, ["grupo/sub/dos", "grupo/uno", "suelto"]);
        assert_eq!(registro.detectar(&ws).unwrap().len(), 3, "no se duplica");
    }

    #[test]
    fn la_busqueda_tiene_tope_de_profundidad_y_no_sigue_enlaces() {
        let tmp = tempfile::tempdir().unwrap();
        let raiz = tmp.path().canonicalize().unwrap();
        let profundo = raiz.join("a/b/c/d/e/f/g/repo");
        std::fs::create_dir_all(&profundo).unwrap();
        Git::nuevo(&profundo).ejecutar(&["init", "-q"]).unwrap();
        let fuera = tempfile::tempdir().unwrap();
        Git::nuevo(fuera.path()).ejecutar(&["init", "-q"]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(fuera.path(), raiz.join("enlace")).unwrap();
        assert!(buscar_repos(&raiz).is_empty());
    }

    #[test]
    fn la_raiz_cuenta_si_es_repo_y_sigue_buscando_dentro() {
        let tmp = tempfile::tempdir().unwrap();
        let raiz = tmp.path().canonicalize().unwrap();
        Git::nuevo(&raiz).ejecutar(&["init", "-q"]).unwrap();
        let hijo = raiz.join("hijo");
        std::fs::create_dir(&hijo).unwrap();
        Git::nuevo(&hijo).ejecutar(&["init", "-q"]).unwrap();
        assert_eq!(buscar_repos(&raiz), vec![raiz.clone(), hijo]);
    }

    #[test]
    fn quitar_no_borra_nada_del_disco() {
        let (_t, git) = repo_temporal();
        let ws = ws_de(&git);
        let registro = RegistroRepos::cargar(None, &[]);
        let repo = registro.agregar(&ws, git.carpeta()).unwrap();
        registro.quitar(&repo.id).unwrap();
        assert!(git.carpeta().join(".git").exists());
        assert!(git.carpeta().join("README.md").exists());
    }

    #[test]
    fn guardar_conserva_los_repos_de_otros_workspaces() {
        let (_w, ws) = ws_vacio();
        let t = tempfile::tempdir().unwrap();
        let archivo = t.path().join("repos.json");
        let ajeno = serde_json::json!(["/otro/workspace/repo", {"raiz": "/x", "workspace": "otro"}]);
        std::fs::write(&archivo, ajeno.to_string()).unwrap();
        let registro = RegistroRepos::cargar(Some(archivo.clone()), std::slice::from_ref(&ws));
        let (_t, origen) = repo_temporal();
        registro.agregar(&ws, origen.carpeta()).unwrap();
        let guardado: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&archivo).unwrap()).unwrap();
        let lista = guardado.as_array().unwrap();
        assert_eq!(lista.len(), 3);
        assert_eq!(lista[0], "/otro/workspace/repo");
        assert_eq!(lista[1]["workspace"], "otro");
    }
}