//! Núcleo común para ejecutar Git. Lo usan todos los lotes de Repos (F a J).
//!
//! Reglas: se ejecuta el binario `git` con argumentos separados (nunca por
//! `sh -c`), sin pedir credenciales por terminal, con un tiempo máximo y con
//! una salida acotada. Los archivos de cada lote (`cambios.rs`, `historial.rs`,
//! `ramas.rs`, `remoto.rs`, `stash.rs`) construyen sus comandos sobre [`Git`].
// Temporal: lo usan los comandos de los lotes F a J. Quitar este permiso cuando estén registrados.

pub mod cambios;
pub mod historial;
pub mod ramas;
pub mod remoto;
pub mod stash;

use crate::adapters::utf8::Utf8Partido;
use crate::error::{ArgosError, Resultado};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

/// Tiempo máximo por defecto de un comando local.
pub const TIEMPO_LOCAL: Duration = Duration::from_secs(30);
/// Tiempo máximo para comandos de red (fetch, pull, push).
pub const TIEMPO_RED: Duration = Duration::from_secs(120);
/// Tiempo máximo de un commit: sus hooks pueden compilar o correr pruebas (Gradle, pre-commit).
pub const TIEMPO_HOOKS: Duration = Duration::from_secs(600);
/// Tope de bytes que se conservan de la salida de un comando.
const MAX_SALIDA: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Salida {
    pub stdout: String,
    pub stderr: String,
    pub codigo: i32,
}

#[derive(serde::Serialize)]
pub struct IdentidadGit {
    pub nombre: String,
    pub correo: String,
    pub origen: Option<String>,
}

fn configuracion_identidad(git: &Git, clave: &str) -> Resultado<Option<(String, String)>> {
    let salida = git.ejecutar_sin_fallar(&["config", "--show-scope", "--get", clave], None)?;
    Ok(salida
        .stdout
        .trim_end_matches(['\r', '\n'])
        .split_once('\t')
        .map(|(origen, valor)| (origen.into(), valor.into())))
}

/// Variable de entorno con la que se entrega la cabecera de autorización a Git.
const VARIABLE_AUTORIZACION: &str = "ARGOS_GIT_AUTH";

/// Cabecera HTTP de autorización para un host. Nunca se imprime.
#[derive(Clone)]
struct Autorizacion {
    host: String,
    cabecera: String,
}

/// Un repositorio sobre el que se ejecutan comandos de Git.
#[derive(Clone)]
pub struct Git {
    carpeta: PathBuf,
    tiempo: Duration,
    autorizacion: Option<Autorizacion>,
}

impl std::fmt::Debug for Git {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Git")
            .field("carpeta", &self.carpeta)
            .field("tiempo", &self.tiempo)
            .field("autorizacion", &self.autorizacion.as_ref().map(|a| &a.host))
            .finish()
    }
}

impl Git {
    /// `carpeta` debe ser la raíz de un repositorio ya validada y canónica.
    pub fn nuevo(carpeta: impl Into<PathBuf>) -> Self {
        Self {
            carpeta: carpeta.into(),
            tiempo: TIEMPO_LOCAL,
            autorizacion: None,
        }
    }

    pub fn con_tiempo(mut self, tiempo: Duration) -> Self {
        self.tiempo = tiempo;
        self
    }

    /// Envía `cabecera` (por ejemplo `Authorization: Basic …`) solo a `https://<host>/`.
    /// Va por variable de entorno con `--config-env`: no queda en `.git/config` ni en la línea de comandos.
    pub fn con_autorizacion(mut self, host: &str, cabecera: String) -> Self {
        self.autorizacion = Some(Autorizacion {
            host: host.into(),
            cabecera,
        });
        self
    }

    #[cfg(test)]
    pub fn tiene_autorizacion(&self) -> bool {
        self.autorizacion.is_some()
    }

    pub fn carpeta(&self) -> &Path {
        &self.carpeta
    }

    /// Ejecuta `git <args>` y falla si termina con código distinto de cero.
    pub fn ejecutar(&self, args: &[&str]) -> Resultado<Salida> {
        let salida = self.ejecutar_sin_fallar(args, None)?;
        if salida.codigo == 0 {
            Ok(salida)
        } else {
            Err(ArgosError::GitFallo {
                codigo: salida.codigo,
                mensaje: limpiar(&salida.stderr),
            })
        }
    }

    /// Como [`ejecutar`](Self::ejecutar), pero envía `entrada` por la entrada
    /// estándar (por ejemplo un parche para `git apply`).
    pub fn ejecutar_con_entrada(&self, args: &[&str], entrada: &[u8]) -> Resultado<Salida> {
        let salida = self.ejecutar_sin_fallar(args, Some(entrada))?;
        if salida.codigo == 0 {
            Ok(salida)
        } else {
            Err(ArgosError::GitFallo {
                codigo: salida.codigo,
                mensaje: limpiar(&salida.stderr),
            })
        }
    }

    /// Devuelve la salida aunque el código no sea cero (útil para `git diff --exit-code`).
    pub fn ejecutar_sin_fallar(&self, args: &[&str], entrada: Option<&[u8]>) -> Resultado<Salida> {
        self.ejecutar_con_entorno(args, entrada, None)
    }

    pub(crate) fn ejecutar_con_entorno(
        &self,
        args: &[&str],
        entrada: Option<&[u8]>,
        entorno: Option<(&str, &str)>,
    ) -> Resultado<Salida> {
        let mut hijo = self.lanzar(args, entrada, entorno)?;
        let mut stdout = hijo.stdout.take();
        let mut stderr = hijo.stderr.take();
        let lector_out = thread::spawn(move || leer(stdout.as_mut()));
        let lector_err = thread::spawn(move || leer(stderr.as_mut()));

        let inicio = Instant::now();
        let estado = loop {
            if let Some(e) = hijo.try_wait()? {
                break e;
            }
            if inicio.elapsed() >= self.tiempo {
                let _ = hijo.kill();
                let _ = hijo.wait();
                return Err(ArgosError::GitTiempoAgotado(self.tiempo.as_secs()));
            }
            thread::sleep(Duration::from_millis(10));
        };
        let out = lector_out.join().unwrap_or_default();
        let err = lector_err.join().unwrap_or_default();
        Ok(Salida {
            stdout: String::from_utf8_lossy(&out).into_owned(),
            stderr: String::from_utf8_lossy(&err).into_owned(),
            codigo: estado.code().unwrap_or(-1),
        })
    }

    /// Como [`ejecutar_sin_fallar`](Self::ejecutar_sin_fallar), pero entrega la
    /// salida a `al_leer` mientras el comando corre (stdout y stderr en el orden
    /// en que llegan, aunque una línea venga a medias). Así se ve el avance de
    /// los hooks de un commit en lugar de esperar a que terminen.
    pub fn ejecutar_en_vivo(
        &self,
        args: &[&str],
        entrada: Option<&[u8]>,
        mut al_leer: impl FnMut(&str),
    ) -> Resultado<Salida> {
        let mut hijo = self.lanzar(args, entrada, None)?;
        let (envio, recepcion) = mpsc::channel();
        if let Some(stdout) = hijo.stdout.take() {
            leer_en_trozos(stdout, Flujo::Salida, envio.clone());
        }
        if let Some(stderr) = hijo.stderr.take() {
            leer_en_trozos(stderr, Flujo::Error, envio);
        }

        let mut out = Recibido::default();
        let mut err = Recibido::default();
        let inicio = Instant::now();
        let mut terminado = None;
        let mut cerrados = false;
        loop {
            if terminado.is_none() {
                terminado = hijo.try_wait()?.map(|estado| (estado, Instant::now()));
            }
            match terminado {
                // Terminó: se espera un momento lo que quede en las tuberías. Un
                // proceso hijo que las herede (un daemon) no debe colgar el commit.
                Some((_, fin)) if cerrados || fin.elapsed() >= GRACIA => break,
                None if inicio.elapsed() >= self.tiempo => {
                    let _ = hijo.kill();
                    let _ = hijo.wait();
                    return Err(ArgosError::GitTiempoAgotado(self.tiempo.as_secs()));
                }
                _ => {}
            }
            if cerrados {
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            match recepcion.recv_timeout(Duration::from_millis(20)) {
                Ok((flujo, trozo)) => {
                    let recibido = match flujo {
                        Flujo::Salida => &mut out,
                        Flujo::Error => &mut err,
                    };
                    let texto = recibido.agregar(&trozo);
                    if !texto.is_empty() {
                        al_leer(&texto);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => cerrados = true,
            }
        }
        for recibido in [&mut out, &mut err] {
            let resto = recibido.cerrar();
            if !resto.is_empty() {
                al_leer(&resto);
            }
        }
        let codigo = terminado
            .and_then(|(estado, _)| estado.code())
            .unwrap_or(-1);
        Ok(Salida {
            stdout: String::from_utf8_lossy(&out.total).into_owned(),
            stderr: String::from_utf8_lossy(&err.total).into_owned(),
            codigo,
        })
    }

    /// Arranca `git <args>` con el entorno seguro y, si hay `entrada`, la escribe en su stdin.
    fn lanzar(
        &self,
        args: &[&str],
        entrada: Option<&[u8]>,
        entorno: Option<(&str, &str)>,
    ) -> Resultado<Child> {
        let mut orden = Command::new("git");
        orden.arg("-C").arg(&self.carpeta);
        if let Some(autorizacion) = &self.autorizacion {
            orden
                .args(["-c", "http.followRedirects=false", "--config-env"])
                .arg(format!(
                    "http.https://{}/.extraHeader={VARIABLE_AUTORIZACION}",
                    autorizacion.host
                ))
                .env(VARIABLE_AUTORIZACION, &autorizacion.cabecera);
        }
        orden
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("LC_ALL", "C")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .stdin(if entrada.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some((clave, valor)) = entorno {
            orden.env(clave, valor);
        }
        let mut hijo = orden.spawn().map_err(|e| match e.kind() {
            ErrorKind::NotFound => ArgosError::GitNoInstalado,
            _ => e.into(),
        })?;

        if let (Some(datos), Some(mut stdin)) = (entrada, hijo.stdin.take()) {
            let datos = datos.to_vec();
            thread::spawn(move || {
                use std::io::Write;
                let _ = stdin.write_all(&datos);
            });
        }
        Ok(hijo)
    }

    /// Resuelve la identidad de autor tal como la usaría Git para un commit nuevo.
    pub fn identidad(&self) -> Resultado<Option<IdentidadGit>> {
        let salida = self.ejecutar_sin_fallar(&["var", "GIT_AUTHOR_IDENT"], None)?;
        let Some((persona, _)) = salida.stdout.rsplit_once('>') else {
            return Ok(None);
        };
        let Some((nombre, correo)) = persona.rsplit_once(" <") else {
            return Ok(None);
        };
        if salida.codigo != 0 || nombre.is_empty() || correo.is_empty() {
            return Ok(None);
        }
        let origen = match (
            configuracion_identidad(self, "user.name")?,
            configuracion_identidad(self, "user.email")?,
        ) {
            (Some((origen, n)), Some((otro, c))) if n == nombre && c == correo => {
                Some(if origen == otro {
                    origen
                } else {
                    "mixto".into()
                })
            }
            _ => None,
        };
        Ok(Some(IdentidadGit {
            nombre: nombre.into(),
            correo: correo.into(),
            origen,
        }))
    }

    /// `true` si la carpeta es la raíz de un repositorio de trabajo.
    pub fn es_repo(carpeta: &Path) -> bool {
        carpeta.join(".git").exists()
    }
}

fn leer(origen: Option<&mut impl Read>) -> Vec<u8> {
    let mut buffer = Vec::new();
    if let Some(r) = origen {
        let _ = r.take(MAX_SALIDA as u64).read_to_end(&mut buffer);
    }
    buffer
}

/// Cuánto se esperan las tuberías después de que el proceso terminó.
const GRACIA: Duration = Duration::from_millis(300);

#[derive(Clone, Copy)]
enum Flujo {
    Salida,
    Error,
}

/// Lee `origen` en un hilo propio y envía cada trozo apenas llega.
fn leer_en_trozos(
    mut origen: impl Read + Send + 'static,
    flujo: Flujo,
    envio: Sender<(Flujo, Vec<u8>)>,
) {
    thread::spawn(move || {
        let mut buffer = [0u8; 8192];
        loop {
            match origen.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if envio.send((flujo, buffer[..n].to_vec())).is_err() {
                        break;
                    }
                }
            }
        }
    });
}

/// Lo recibido de un flujo: todo (hasta [`MAX_SALIDA`]) y los bytes de un
/// carácter UTF-8 que llegó partido entre dos trozos.
#[derive(Default)]
struct Recibido {
    total: Vec<u8>,
    partido: Utf8Partido,
}

impl Recibido {
    /// Guarda el trozo y devuelve el texto que ya se puede mostrar.
    fn agregar(&mut self, trozo: &[u8]) -> String {
        let cabe = MAX_SALIDA.saturating_sub(self.total.len()).min(trozo.len());
        self.total.extend_from_slice(&trozo[..cabe]);
        self.partido.agregar(trozo)
    }

    /// Lo que quedó a medias al cerrar el flujo.
    fn cerrar(&mut self) -> String {
        self.partido.cerrar()
    }
}

/// Quita saltos finales y recorta mensajes enormes; nunca incluye variables de entorno.
fn limpiar(texto: &str) -> String {
    let t = texto.trim();
    if t.chars().count() > 2000 {
        let corto: String = t.chars().take(2000).collect();
        format!("{corto}…")
    } else {
        t.to_string()
    }
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;
    use tempfile::TempDir;

    /// Crea un repositorio temporal con un commit inicial en la rama `main`.
    pub fn repo_temporal() -> (TempDir, Git) {
        let tmp = TempDir::new().unwrap();
        let carpeta = tmp.path().canonicalize().unwrap();
        let git = Git::nuevo(&carpeta);
        git.ejecutar(&["init", "-q", "-b", "main"]).unwrap();
        for (k, v) in [
            ("user.name", "Prueba"),
            ("user.email", "prueba@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            git.ejecutar(&["config", k, v]).unwrap();
        }
        std::fs::write(carpeta.join("README.md"), "# prueba\n").unwrap();
        git.ejecutar(&["add", "README.md"]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", "feat: commit inicial"])
            .unwrap();
        (tmp, git)
    }
}

#[cfg(test)]
mod tests {
    use super::pruebas::repo_temporal;
    use super::*;

    #[test]
    fn ejecuta_y_devuelve_la_salida() {
        let (_t, git) = repo_temporal();
        let s = git
            .ejecutar(&["rev-parse", "--abbrev-ref", "HEAD"])
            .unwrap();
        assert_eq!(s.stdout.trim(), "main");
    }

    #[test]
    fn diagnostico_lee_identidad_efectiva_y_origen_local() {
        let (_t, git) = repo_temporal();
        let identidad = git.identidad().unwrap().unwrap();
        assert_eq!(identidad.nombre, "Prueba");
        assert_eq!(identidad.correo, "prueba@example.com");
        assert_eq!(identidad.origen.as_deref(), Some("local"));
    }

    #[test]
    fn un_error_de_git_se_devuelve_tipado() {
        let (_t, git) = repo_temporal();
        let e = git
            .ejecutar(&["checkout", "rama-que-no-existe"])
            .unwrap_err();
        assert_eq!(e.codigo(), "git_fallo");
    }

    #[test]
    fn sin_fallar_conserva_el_codigo() {
        let (_t, git) = repo_temporal();
        let s = git
            .ejecutar_sin_fallar(&["diff", "--quiet", "--exit-code", "HEAD"], None)
            .unwrap();
        assert_eq!(s.codigo, 0);
    }

    #[test]
    fn acepta_entrada_estandar() {
        let (t, git) = repo_temporal();
        std::fs::write(t.path().join("a.txt"), "uno\n").unwrap();
        let s = git
            .ejecutar_con_entrada(&["hash-object", "--stdin"], b"hola")
            .unwrap();
        assert_eq!(s.stdout.trim().len(), 40);
    }

    #[test]
    fn cancela_lo_que_tarda_demasiado() {
        let (_t, git) = repo_temporal();
        let git = git.con_tiempo(Duration::from_millis(100));
        let e = git
            .ejecutar(&["-c", "alias.dormir=!sleep 5", "dormir"])
            .unwrap_err();
        assert_eq!(e.codigo(), "git_tiempo_agotado");
    }

    #[test]
    fn en_vivo_entrega_la_salida_mientras_corre() {
        let (_t, git) = repo_temporal();
        let inicio = Instant::now();
        let mut trozos: Vec<(String, Duration)> = Vec::new();
        let s = git
            .ejecutar_en_vivo(
                &[
                    "-c",
                    "alias.pasos=!printf 'uno...'; sleep 0.5; printf 'Passed\\n' >&2",
                    "pasos",
                ],
                None,
                |texto| trozos.push((texto.to_string(), inicio.elapsed())),
            )
            .unwrap();
        assert_eq!(s.codigo, 0);
        assert_eq!(s.stdout, "uno...");
        assert_eq!(s.stderr, "Passed\n");
        let unido: String = trozos.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(unido, "uno...Passed\n");
        // La línea a medias llega antes de que el comando termine.
        assert!(trozos[0].1 < Duration::from_millis(400), "{trozos:?}");
    }

    #[test]
    fn en_vivo_respeta_el_tiempo_maximo() {
        let (_t, git) = repo_temporal();
        let git = git.con_tiempo(Duration::from_millis(100));
        let e = git
            .ejecutar_en_vivo(&["-c", "alias.dormir=!sleep 5", "dormir"], None, |_| {})
            .unwrap_err();
        assert_eq!(e.codigo(), "git_tiempo_agotado");
    }

    #[test]
    fn los_argumentos_no_pasan_por_shell() {
        let (_t, git) = repo_temporal();
        let e = git
            .ejecutar(&["log", "--format=%H; echo hackeado"])
            .unwrap();
        assert!(!e.stdout.contains("hackeado") || e.stdout.contains("; echo hackeado"));
    }

    #[test]
    fn detecta_repos() {
        let (t, _git) = repo_temporal();
        assert!(Git::es_repo(t.path()));
        assert!(!Git::es_repo(&t.path().join("no-existe")));
    }

    #[test]
    fn la_autorizacion_llega_a_git_sin_quedar_en_el_repo_ni_en_debug() {
        let (_t, git) = repo_temporal();
        let cabecera = "Authorization: Basic cHJ1ZWJhOnNlY3JldG8=";
        let con = git
            .clone()
            .con_autorizacion("dev.azure.com", cabecera.into());
        assert!(con.tiene_autorizacion() && !git.tiene_autorizacion());

        let leida = con
            .ejecutar(&["config", "--get", "http.https://dev.azure.com/.extraheader"])
            .unwrap();
        assert_eq!(leida.stdout.trim(), cabecera);
        let redirecciones = con
            .ejecutar(&["config", "--get", "http.followRedirects"])
            .unwrap();
        assert_eq!(redirecciones.stdout.trim(), "false");

        let local = git
            .ejecutar_sin_fallar(&["config", "--local", "--list"], None)
            .unwrap();
        assert!(!local.stdout.contains("cHJ1ZWJh"));
        let sin = git
            .ejecutar_sin_fallar(
                &["config", "--get", "http.https://dev.azure.com/.extraheader"],
                None,
            )
            .unwrap();
        assert!(sin.stdout.trim().is_empty());

        let depuracion = format!("{con:?}");
        assert!(depuracion.contains("dev.azure.com"));
        assert!(!depuracion.contains("cHJ1ZWJh"));
    }
}
