//! Validación de rutas. Toda ruta que llega de la interfaz es relativa a la
//! raíz de un workspace y pasa por aquí antes de tocar el disco.
//!
//! Reglas: la ruta relativa no puede ser absoluta ni contener `..`; después de
//! resolver enlaces simbólicos (`canonicalize`) tiene que seguir dentro de la
//! raíz. Así, un enlace que apunta fuera del workspace se rechaza aunque su
//! nombre parezca inocente.

use crate::domain::protegidos::es_llave;
use crate::error::{ArgosError, Resultado};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

/// Resuelve y valida la carpeta que el usuario eligió como workspace.
pub fn canonicalizar_raiz(raiz: &Path) -> Resultado<PathBuf> {
    if !raiz.is_absolute() {
        return Err(ArgosError::RutaInvalida(
            "la raíz debe ser una ruta absoluta".into(),
        ));
    }
    let canonica = canonicalizar(raiz, &raiz.display().to_string())?;
    if !canonica.is_dir() {
        return Err(ArgosError::RutaInvalida(
            "la raíz debe ser una carpeta".into(),
        ));
    }
    Ok(canonica)
}

/// Resuelve una ruta relativa que debe existir dentro de `raiz` (ya canónica).
/// Una ruta vacía representa la propia raíz.
pub fn resolver_existente(raiz: &Path, relativa: &str) -> Resultado<PathBuf> {
    let rel = validar_relativa(relativa)?;
    let canonica = canonicalizar(&raiz.join(&rel), relativa)?;
    dentro_de(raiz, canonica)
}

/// Resuelve la ruta de algo que se va a crear o renombrar: la carpeta padre
/// tiene que existir dentro de `raiz`. Si el destino ya existe, también se
/// comprueba que no escape por un enlace simbólico.
// La usan crear y renombrar (lote C); ya está probada aquí.
#[allow(dead_code)]
pub fn resolver_nuevo(raiz: &Path, relativa: &str) -> Resultado<PathBuf> {
    let rel = validar_relativa(relativa)?;
    let nombre = rel
        .file_name()
        .ok_or_else(|| ArgosError::RutaInvalida("falta el nombre".into()))?;
    let padre_rel = rel.parent().unwrap_or_else(|| Path::new(""));
    let padre = dentro_de(raiz, canonicalizar(&raiz.join(padre_rel), relativa)?)?;
    let destino = padre.join(nombre);
    if destino.symlink_metadata().is_ok() {
        return resolver_existente(raiz, relativa);
    }
    Ok(destino)
}

/// Falla si el archivo es una llave o credencial. Se llama antes de leer o
/// escribir contenido; listar el nombre sí está permitido. Los `.env` se leen.
pub fn exigir_legible(ruta: &Path) -> Resultado<()> {
    match ruta.file_name().and_then(|n| n.to_str()) {
        Some(nombre) if es_llave(nombre) => Err(ArgosError::Protegido(nombre.to_string())),
        _ => Ok(()),
    }
}

fn validar_relativa(relativa: &str) -> Resultado<PathBuf> {
    if relativa.contains('\0') {
        return Err(ArgosError::RutaInvalida(
            "contiene caracteres no permitidos".into(),
        ));
    }
    let ruta = Path::new(relativa);
    let mut limpia = PathBuf::new();
    for componente in ruta.components() {
        match componente {
            Component::Normal(parte) => limpia.push(parte),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(ArgosError::RutaInvalida("no se permite «..»".into()));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(ArgosError::RutaInvalida(
                    "debe ser relativa al workspace".into(),
                ));
            }
        }
    }
    Ok(limpia)
}

fn canonicalizar(ruta: &Path, para_mostrar: &str) -> Resultado<PathBuf> {
    ruta.canonicalize().map_err(|e| match e.kind() {
        ErrorKind::NotFound => ArgosError::NoEncontrado(PathBuf::from(para_mostrar)),
        _ => e.into(),
    })
}

fn dentro_de(raiz: &Path, canonica: PathBuf) -> Resultado<PathBuf> {
    if canonica.starts_with(raiz) {
        Ok(canonica)
    } else {
        Err(ArgosError::FueraDelWorkspace)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    struct Escenario {
        _tmp: TempDir,
        raiz: PathBuf,
        fuera: PathBuf,
    }

    /// raiz/
    ///   a/b.txt
    ///   Túneles/notas con espacios.md
    ///   .env.sonar
    ///   enlace-interno -> a
    ///   enlace-externo -> ../fuera
    /// fuera/secreto.txt
    fn escenario() -> Escenario {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let raiz = base.join("raiz");
        let fuera = base.join("fuera");
        fs::create_dir_all(raiz.join("a")).unwrap();
        fs::create_dir_all(raiz.join("Túneles")).unwrap();
        fs::create_dir_all(&fuera).unwrap();
        fs::write(raiz.join("a/b.txt"), "hola").unwrap();
        fs::write(raiz.join("Túneles/notas con espacios.md"), "# notas").unwrap();
        fs::write(raiz.join(".env.sonar"), "TOKEN=x").unwrap();
        fs::write(raiz.join("llave.pem"), "x").unwrap();
        fs::write(fuera.join("secreto.txt"), "no").unwrap();
        symlink(raiz.join("a"), raiz.join("enlace-interno")).unwrap();
        symlink(&fuera, raiz.join("enlace-externo")).unwrap();
        Escenario {
            _tmp: tmp,
            raiz,
            fuera,
        }
    }

    #[test]
    fn la_raiz_debe_ser_absoluta_y_carpeta() {
        let e = escenario();
        assert!(canonicalizar_raiz(Path::new("relativa")).is_err());
        assert!(canonicalizar_raiz(&e.raiz.join("a/b.txt")).is_err());
        assert_eq!(canonicalizar_raiz(&e.raiz).unwrap(), e.raiz);
    }

    #[test]
    fn resuelve_rutas_validas() {
        let e = escenario();
        assert_eq!(resolver_existente(&e.raiz, "").unwrap(), e.raiz);
        assert_eq!(
            resolver_existente(&e.raiz, "a/b.txt").unwrap(),
            e.raiz.join("a/b.txt")
        );
        assert_eq!(
            resolver_existente(&e.raiz, "./a/./b.txt").unwrap(),
            e.raiz.join("a/b.txt")
        );
    }

    #[test]
    fn acepta_tildes_y_espacios() {
        let e = escenario();
        let ruta = resolver_existente(&e.raiz, "Túneles/notas con espacios.md").unwrap();
        assert!(ruta.ends_with("notas con espacios.md"));
    }

    #[test]
    fn rechaza_subir_de_carpeta() {
        let e = escenario();
        for rel in ["..", "../fuera/secreto.txt", "a/../../fuera", "a/../b"] {
            let err = resolver_existente(&e.raiz, rel).unwrap_err();
            assert_eq!(err.codigo(), "ruta_invalida", "{rel}");
        }
    }

    #[test]
    fn rechaza_rutas_absolutas() {
        let e = escenario();
        let absoluta = e.fuera.join("secreto.txt");
        let err = resolver_existente(&e.raiz, absoluta.to_str().unwrap()).unwrap_err();
        assert_eq!(err.codigo(), "ruta_invalida");
    }

    #[test]
    fn rechaza_enlaces_que_salen_del_workspace() {
        let e = escenario();
        for rel in ["enlace-externo", "enlace-externo/secreto.txt"] {
            let err = resolver_existente(&e.raiz, rel).unwrap_err();
            assert_eq!(err.codigo(), "fuera_del_workspace", "{rel}");
        }
    }

    #[test]
    fn acepta_enlaces_que_quedan_dentro() {
        let e = escenario();
        let ruta = resolver_existente(&e.raiz, "enlace-interno/b.txt").unwrap();
        assert_eq!(ruta, e.raiz.join("a/b.txt"));
    }

    #[test]
    fn informa_lo_que_no_existe() {
        let e = escenario();
        let err = resolver_existente(&e.raiz, "a/no-existe.txt").unwrap_err();
        assert_eq!(err.codigo(), "no_encontrado");
        assert!(
            !err.to_string().contains(e.raiz.to_str().unwrap()),
            "no expone la raíz"
        );
    }

    #[test]
    fn rechaza_caracter_nulo() {
        let e = escenario();
        assert_eq!(
            resolver_existente(&e.raiz, "a/b\0.txt")
                .unwrap_err()
                .codigo(),
            "ruta_invalida"
        );
    }

    #[test]
    fn resuelve_destinos_nuevos_dentro_del_workspace() {
        let e = escenario();
        assert_eq!(
            resolver_nuevo(&e.raiz, "a/nuevo.md").unwrap(),
            e.raiz.join("a/nuevo.md")
        );
        assert_eq!(
            resolver_nuevo(&e.raiz, "nuevo.md").unwrap(),
            e.raiz.join("nuevo.md")
        );
        assert_eq!(
            resolver_nuevo(&e.raiz, "a/b.txt").unwrap(),
            e.raiz.join("a/b.txt")
        );
    }

    #[test]
    fn rechaza_destinos_nuevos_fuera() {
        let e = escenario();
        assert_eq!(
            resolver_nuevo(&e.raiz, "enlace-externo/x.md")
                .unwrap_err()
                .codigo(),
            "fuera_del_workspace"
        );
        assert_eq!(
            resolver_nuevo(&e.raiz, "enlace-externo")
                .unwrap_err()
                .codigo(),
            "fuera_del_workspace"
        );
        assert_eq!(
            resolver_nuevo(&e.raiz, "../x.md").unwrap_err().codigo(),
            "ruta_invalida"
        );
        assert_eq!(
            resolver_nuevo(&e.raiz, "no-existe/x.md")
                .unwrap_err()
                .codigo(),
            "no_encontrado"
        );
        assert_eq!(
            resolver_nuevo(&e.raiz, "").unwrap_err().codigo(),
            "ruta_invalida"
        );
    }

    #[test]
    fn bloquea_la_lectura_de_protegidos() {
        let e = escenario();
        let ruta = resolver_existente(&e.raiz, "llave.pem").unwrap();
        assert_eq!(exigir_legible(&ruta).unwrap_err().codigo(), "protegido");
        // Los `.env` se leen como cualquier archivo (decisión del 2026-11-22).
        let env = resolver_existente(&e.raiz, ".env.sonar").unwrap();
        assert!(exigir_legible(&env).is_ok());
        assert!(exigir_legible(&e.raiz.join("a/b.txt")).is_ok());
    }
}
