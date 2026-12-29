//! Configuración de Git por workspace: proveedor, ramas protegidas y convención
//! de commits. Es el **contrato** que usan varios lotes:
//!
//! - Lote G pregunta si una rama está protegida y si un mensaje cumple la convención.
//! - Lote H no deja eliminar ramas protegidas.
//! - Lote J elige el proveedor (Azure DevOps o GitHub).
//! - Lote F (dueño de este archivo) la persiste en SQLite y construye su pantalla.
//!
//! Trae los valores por defecto de la maqueta, las dos reglas y la persistencia
//! en SQLite (tabla `config_workspace`, con migraciones por `user_version`).
//! La interfaz pública que usan los demás lotes no cambió: `obtener(&Workspace)`
//! sigue devolviendo siempre una configuración.

// Temporal: lo usan los comandos de los lotes F a J. Quitar este permiso cuando estén registrados.

use crate::domain::workspace::Workspace;
use crate::error::{ArgosError, Resultado};
use regex::Regex;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

/// Tamaño máximo de un patrón y de un texto corto, para no guardar basura.
const MAX_PATRON: usize = 500;
const MAX_TEXTO: usize = 200;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Proveedor {
    Azure,
    Github,
}

impl Proveedor {
    fn como_texto(self) -> &'static str {
        match self {
            Self::Azure => "azure",
            Self::Github => "github",
        }
    }

    fn desde_texto(texto: &str) -> Option<Self> {
        match texto {
            "azure" => Some(Self::Azure),
            "github" => Some(Self::Github),
            _ => None,
        }
    }
}

/// Los patrones son expresiones regulares (sintaxis del crate `regex`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConfigWorkspace {
    #[serde(default)]
    pub automatico: bool,
    pub proveedor: Proveedor,
    /// Ramas protegidas: no se hace commit directo ni se eliminan. Vacío = ninguna.
    pub ramas_protegidas: String,
    /// Convención del mensaje de commit. Vacío = cualquiera.
    pub convencion: String,
    /// Texto corto que se muestra cuando el mensaje no cumple, por ejemplo `tipo: [RT-XXX] descripción`.
    pub convencion_ejemplo: String,
    /// Dónde se leen los destinos de los túneles.
    pub origen_tuneles: String,
    /// Azure DevOps: organización. Vacío si el proveedor es GitHub.
    #[serde(default)]
    pub organizacion: String,
    /// Azure DevOps: proyecto.
    #[serde(default)]
    pub proyecto: String,
    /// GitHub: cuenta (usuario u organización).
    #[serde(default)]
    pub cuenta: String,
}

/// Clave con la que se guarda el token del proveedor en el Llavero:
/// `azure:<organizacion>` o `github:<cuenta>`.
pub fn clave_token(config: &ConfigWorkspace) -> String {
    match config.proveedor {
        Proveedor::Azure => format!("azure:{}", config.organizacion.trim()),
        Proveedor::Github => format!("github:{}", config.cuenta.trim()),
    }
}

impl ConfigWorkspace {
    /// Valores de la maqueta: un workspace de Banrural usa Azure DevOps con
    /// ramas protegidas y RT en los commits; cualquier otro usa GitHub sin reglas estrictas.
    pub fn por_defecto(nombre_workspace: &str) -> Self {
        if nombre_workspace.to_lowercase().contains("banrural") {
            Self {
                automatico: true,
                proveedor: Proveedor::Azure,
                ramas_protegidas: r"^(develop|main|master|release/)".into(),
                convencion: r"^(feat|fix|chore|refactor|docs|test|build|ci|perf)(\([\w-]+\))?: \[RT-\d+\] \S".into(),
                convencion_ejemplo: "tipo: [RT-XXX] descripción".into(),
                origen_tuneles: "certificados/README.md".into(),
                organizacion: String::new(),
                proyecto: String::new(),
                cuenta: String::new(),
            }
        } else {
            Self {
                automatico: true,
                proveedor: Proveedor::Github,
                ramas_protegidas: String::new(),
                convencion: r"^(feat|fix|chore|refactor|docs|test|build|ci|perf)(\([\w-]+\))?: \S"
                    .into(),
                convencion_ejemplo: "tipo: descripción".into(),
                origen_tuneles: "~/.ssh/config".into(),
                organizacion: String::new(),
                proyecto: String::new(),
                cuenta: String::new(),
            }
        }
    }

    /// `true` si la rama coincide con el patrón de ramas protegidas.
    pub fn es_protegida(&self, rama: &str) -> Resultado<bool> {
        if self.ramas_protegidas.is_empty() {
            return Ok(false);
        }
        Ok(compilar(&self.ramas_protegidas, "ramas protegidas")?.is_match(rama))
    }

    /// `true` si el mensaje cumple la convención (la primera línea es la que cuenta).
    pub fn mensaje_valido(&self, mensaje: &str) -> Resultado<bool> {
        if self.convencion.is_empty() {
            return Ok(!mensaje.trim().is_empty());
        }
        let primera = mensaje.lines().next().unwrap_or("");
        Ok(compilar(&self.convencion, "convención de commits")?.is_match(primera))
    }

    /// Comprueba que los dos patrones se puedan compilar (para validar antes de guardar).
    pub fn validar(&self) -> Resultado<()> {
        if self.ramas_protegidas.len() > MAX_PATRON || self.convencion.len() > MAX_PATRON {
            return Err(patron_invalido("patrón demasiado largo"));
        }
        self.es_protegida("x")?;
        self.mensaje_valido("x")?;
        let textos = [
            &self.convencion_ejemplo,
            &self.origen_tuneles,
            &self.organizacion,
            &self.proyecto,
            &self.cuenta,
        ];
        if textos
            .iter()
            .any(|t| t.len() > MAX_TEXTO || t.chars().any(char::is_control))
        {
            return Err(ArgosError::Dominio {
                codigo: "config_invalida",
                mensaje:
                    "Un campo de la configuración es demasiado largo o tiene caracteres no válidos"
                        .into(),
            });
        }
        Ok(())
    }
}

fn compilar(patron: &str, que: &str) -> Resultado<Regex> {
    Regex::new(patron).map_err(|_| {
        patron_invalido(&format!(
            "El patrón de {que} no es una expresión regular válida"
        ))
    })
}

fn patron_invalido(mensaje: &str) -> ArgosError {
    ArgosError::Dominio {
        codigo: "patron_invalido",
        mensaje: mensaje.to_string(),
    }
}

fn error_base(_: rusqlite::Error) -> ArgosError {
    // El detalle de SQLite puede incluir rutas: no se envía a la interfaz.
    ArgosError::Dominio {
        codigo: "config_base",
        mensaje: "No se pudo usar la base de configuración".into(),
    }
}

/// Cada migración sube `user_version` en uno. Nunca se edita una ya publicada.
const MIGRACIONES: [&str; 2] = [
    "CREATE TABLE config_workspace (
        workspace TEXT PRIMARY KEY NOT NULL,
        proveedor TEXT NOT NULL,
        ramas_protegidas TEXT NOT NULL,
        convencion TEXT NOT NULL,
        convencion_ejemplo TEXT NOT NULL,
        origen_tuneles TEXT NOT NULL,
        organizacion TEXT NOT NULL,
        proyecto TEXT NOT NULL,
        cuenta TEXT NOT NULL
    ) WITHOUT ROWID;",
    "ALTER TABLE config_workspace ADD COLUMN automatico INTEGER NOT NULL DEFAULT 0;",
];

fn migrar(conexion: &mut Connection) -> rusqlite::Result<()> {
    let version: i64 = conexion.query_row("PRAGMA user_version", [], |f| f.get(0))?;
    for (indice, sql) in MIGRACIONES
        .iter()
        .enumerate()
        .skip(usize::try_from(version).unwrap_or(0))
    {
        let transaccion = conexion.transaction()?;
        transaccion.execute_batch(sql)?;
        transaccion.execute_batch(&format!("PRAGMA user_version = {}", indice + 1))?;
        transaccion.commit()?;
    }
    Ok(())
}

fn leer_todo(conexion: &Connection) -> rusqlite::Result<HashMap<String, ConfigWorkspace>> {
    let mut consulta = conexion.prepare(
        "SELECT workspace, proveedor, ramas_protegidas, convencion, convencion_ejemplo,
                origen_tuneles, organizacion, proyecto, cuenta, automatico FROM config_workspace",
    )?;
    let filas = consulta.query_map([], |f| {
        let proveedor: String = f.get(1)?;
        Ok((
            f.get::<_, String>(0)?,
            Proveedor::desde_texto(&proveedor),
            ConfigWorkspace {
                proveedor: Proveedor::Github,
                ramas_protegidas: f.get(2)?,
                convencion: f.get(3)?,
                convencion_ejemplo: f.get(4)?,
                origen_tuneles: f.get(5)?,
                organizacion: f.get(6)?,
                proyecto: f.get(7)?,
                cuenta: f.get(8)?,
                automatico: f.get(9)?,
            },
        ))
    })?;
    let mut todo = HashMap::new();
    for fila in filas {
        let (id, proveedor, config) = fila?;
        // Una fila con proveedor desconocido se ignora: vale la de por defecto.
        if let Some(proveedor) = proveedor {
            todo.insert(
                id,
                ConfigWorkspace {
                    proveedor,
                    ..config
                },
            );
        }
    }
    Ok(todo)
}

/// Configuración de todos los workspaces. Se guarda en SQLite si hay base; sin
/// base (pruebas o si no se pudo abrir) vive solo en memoria.
pub struct AlmacenConfigWorkspace {
    valores: Mutex<HashMap<String, ConfigWorkspace>>,
    base: Option<Mutex<Connection>>,
}

impl AlmacenConfigWorkspace {
    /// Almacén solo en memoria.
    pub fn nuevo() -> Self {
        Self {
            valores: Mutex::new(HashMap::new()),
            base: None,
        }
    }

    /// Abre (o crea) la base en `ruta` y aplica las migraciones pendientes.
    pub fn abrir(ruta: &Path) -> Resultado<Self> {
        if let Some(carpeta) = ruta.parent() {
            std::fs::create_dir_all(carpeta)?;
        }
        Self::con(Connection::open(ruta).map_err(error_base)?)
    }

    #[cfg(test)]
    fn en_memoria() -> Resultado<Self> {
        Self::con(Connection::open_in_memory().map_err(error_base)?)
    }

    fn con(mut conexion: Connection) -> Resultado<Self> {
        migrar(&mut conexion).map_err(error_base)?;
        let valores = leer_todo(&conexion).map_err(error_base)?;
        Ok(Self {
            valores: Mutex::new(valores),
            base: Some(Mutex::new(conexion)),
        })
    }

    pub fn persistente(&self) -> bool {
        self.base.is_some()
    }

    /// La configuración guardada del workspace, o la de por defecto.
    pub fn obtener(&self, ws: &Workspace) -> ConfigWorkspace {
        self.valores
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&ws.id)
            .cloned()
            .unwrap_or_else(|| ConfigWorkspace::por_defecto(&ws.nombre))
    }

    /// Valida y guarda. Si algo no es válido no se escribe nada.
    pub fn guardar(&self, ws: &Workspace, cfg: ConfigWorkspace) -> Resultado<()> {
        cfg.validar()?;
        if let Some(base) = &self.base {
            base.lock()
                .unwrap_or_else(|p| p.into_inner())
                .execute(
                    "INSERT INTO config_workspace
                        (workspace, proveedor, ramas_protegidas, convencion, convencion_ejemplo,
                         origen_tuneles, organizacion, proyecto, cuenta, automatico)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                     ON CONFLICT(workspace) DO UPDATE SET
                        proveedor = excluded.proveedor,
                        ramas_protegidas = excluded.ramas_protegidas,
                        convencion = excluded.convencion,
                        convencion_ejemplo = excluded.convencion_ejemplo,
                        origen_tuneles = excluded.origen_tuneles,
                        organizacion = excluded.organizacion,
                        proyecto = excluded.proyecto,
                        cuenta = excluded.cuenta,
                        automatico = excluded.automatico",
                    params![
                        ws.id,
                        cfg.proveedor.como_texto(),
                        cfg.ramas_protegidas,
                        cfg.convencion,
                        cfg.convencion_ejemplo,
                        cfg.origen_tuneles,
                        cfg.organizacion,
                        cfg.proyecto,
                        cfg.cuenta,
                        cfg.automatico,
                    ],
                )
                .map_err(error_base)?;
        }
        self.valores
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(ws.id.clone(), cfg);
        Ok(())
    }
}

/// Punto único donde `lib.rs` crea el almacén. Con `carpeta` abre
/// `config_workspace.sqlite` en ella; si no se puede abrir (o no hay carpeta)
/// trabaja en memoria con los valores por defecto.
pub fn crear_almacen(carpeta: Option<&Path>) -> AlmacenConfigWorkspace {
    carpeta
        .and_then(|c| AlmacenConfigWorkspace::abrir(&c.join("config_workspace.sqlite")).ok())
        .unwrap_or_else(AlmacenConfigWorkspace::nuevo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws(nombre: &str) -> Workspace {
        Workspace {
            id: nombre.into(),
            nombre: nombre.into(),
            raiz: "/tmp".into(),
        }
    }

    #[test]
    fn banrural_protege_develop_y_releases_y_exige_rt() {
        let c = ConfigWorkspace::por_defecto("workspace_banrural");
        assert_eq!(c.proveedor, Proveedor::Azure);
        for r in ["develop", "main", "master", "release/1.4.0"] {
            assert!(c.es_protegida(r).unwrap(), "{r}");
        }
        assert!(!c.es_protegida("feature/RT-044-audit").unwrap());
        assert!(
            c.mensaje_valido("feat: [RT-044] se agrega formateado")
                .unwrap()
        );
        assert!(
            c.mensaje_valido("fix(audit): [RT-051] valida moneda nula\n\ndetalle")
                .unwrap()
        );
        assert!(!c.mensaje_valido("feat: sin RT").unwrap());
    }

    #[test]
    fn personal_no_protege_nada_y_pide_solo_el_tipo() {
        let c = ConfigWorkspace::por_defecto("personal");
        assert_eq!(c.proveedor, Proveedor::Github);
        assert!(!c.es_protegida("main").unwrap());
        assert!(c.mensaje_valido("feat: algo").unwrap());
        assert!(!c.mensaje_valido("hice cosas").unwrap());
    }

    #[test]
    fn un_patron_invalido_se_informa_sin_romper() {
        let mut c = ConfigWorkspace::por_defecto("personal");
        c.ramas_protegidas = "(".into();
        assert_eq!(c.es_protegida("x").unwrap_err().codigo(), "patron_invalido");
        assert_eq!(c.validar().unwrap_err().codigo(), "patron_invalido");
    }

    #[test]
    fn el_almacen_usa_los_valores_por_defecto_hasta_que_se_guarda() {
        let almacen = crear_almacen(None);
        let w = ws("personal");
        assert_eq!(almacen.obtener(&w).proveedor, Proveedor::Github);
        let mut c = almacen.obtener(&w);
        c.ramas_protegidas = "^main$".into();
        almacen.guardar(&w, c).unwrap();
        assert!(almacen.obtener(&w).es_protegida("main").unwrap());
        let mala = ConfigWorkspace {
            convencion: "[".into(),
            ..almacen.obtener(&w)
        };
        assert!(almacen.guardar(&w, mala).is_err());
    }

    #[test]
    fn un_patron_invalido_no_se_guarda_ni_cambia_lo_anterior() {
        let almacen = AlmacenConfigWorkspace::en_memoria().unwrap();
        let w = ws("personal");
        let mut buena = almacen.obtener(&w);
        buena.ramas_protegidas = "^main$".into();
        almacen.guardar(&w, buena.clone()).unwrap();
        let mala = ConfigWorkspace {
            ramas_protegidas: "(".into(),
            ..buena.clone()
        };
        assert_eq!(
            almacen.guardar(&w, mala).unwrap_err().codigo(),
            "patron_invalido"
        );
        assert_eq!(almacen.obtener(&w), buena);
        let conteo: i64 = almacen
            .base
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .query_row("SELECT count(*) FROM config_workspace", [], |f| f.get(0))
            .unwrap();
        assert_eq!(conteo, 1);
    }

    #[test]
    fn persiste_en_disco_entre_sesiones_y_migra_una_sola_vez() {
        let carpeta = tempfile::tempdir().unwrap();
        let w = ws("banrural");
        {
            let almacen = crear_almacen(Some(carpeta.path()));
            let mut c = almacen.obtener(&w);
            c.organizacion = "mi-org".into();
            c.proyecto = "mi-proyecto".into();
            almacen.guardar(&w, c).unwrap();
        }
        let almacen = crear_almacen(Some(carpeta.path()));
        let c = almacen.obtener(&w);
        assert_eq!(c.organizacion, "mi-org");
        assert_eq!(c.proyecto, "mi-proyecto");
        assert_eq!(c.proveedor, Proveedor::Azure);
        let version: i64 = almacen
            .base
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .query_row("PRAGMA user_version", [], |f| f.get(0))
            .unwrap();
        assert_eq!(usize::try_from(version).ok(), Some(MIGRACIONES.len()));
    }

    #[test]
    fn migrar_conserva_el_proveedor_manual_y_recuerda_automatico() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(MIGRACIONES[0]).unwrap();
        db.execute_batch("PRAGMA user_version=1; INSERT INTO config_workspace VALUES ('w','azure','^main$','','','','org','p','')").unwrap();
        migrar(&mut db).unwrap();
        let mut c = leer_todo(&db).unwrap().remove("w").unwrap();
        assert!(!c.automatico);
        assert_eq!(c.proveedor, Proveedor::Azure);
        assert_eq!(c.ramas_protegidas, "^main$");
        c.automatico = true;
        let a = AlmacenConfigWorkspace::con(db).unwrap();
        let mut w = ws("personal");
        w.id = "w".into();
        a.guardar(&w, c).unwrap();
        let db = a.base.unwrap().into_inner().unwrap();
        assert!(leer_todo(&db).unwrap()["w"].automatico);
    }

    #[test]
    fn la_clave_del_token_sale_del_proveedor() {
        let mut c = ConfigWorkspace::por_defecto("banrural");
        c.organizacion = " mi-org ".into();
        c.cuenta = "yo".into();
        assert_eq!(clave_token(&c), "azure:mi-org");
        c.proveedor = Proveedor::Github;
        assert_eq!(clave_token(&c), "github:yo");
    }

    #[test]
    fn rechaza_textos_demasiado_largos_o_con_control() {
        let mut c = ConfigWorkspace::por_defecto("personal");
        c.cuenta = "a\nb".into();
        assert_eq!(c.validar().unwrap_err().codigo(), "config_invalida");
        c.cuenta = "x".repeat(MAX_TEXTO + 1);
        assert_eq!(c.validar().unwrap_err().codigo(), "config_invalida");
        c.cuenta = String::new();
        c.convencion = "a".repeat(MAX_PATRON + 1);
        assert_eq!(c.validar().unwrap_err().codigo(), "patron_invalido");
    }

    #[test]
    fn la_configuracion_viaja_en_camel_case() {
        let json = serde_json::to_value(ConfigWorkspace::por_defecto("x")).unwrap();
        assert!(json["ramasProtegidas"].is_string());
        assert!(json["organizacion"].is_string());
        let sin_nuevos = r#"{"proveedor":"github","ramasProtegidas":"","convencion":"","convencionEjemplo":"","origenTuneles":""}"#;
        let c: ConfigWorkspace = serde_json::from_str(sin_nuevos).unwrap();
        assert_eq!(c.cuenta, "");
    }
}
