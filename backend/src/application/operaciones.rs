//! Lote C (Kiro): crear, renombrar, mover a la Papelera, y resolver qué abrir
//! con otra app o en la terminal. Toda ruta pasa por `adapters/fs/rutas.rs`.

use crate::adapters::fs::rutas::{exigir_legible, resolver_existente, resolver_nuevo};
use crate::domain::protegidos::es_llave;
use crate::domain::workspace::Workspace;
use crate::error::{ArgosError, Resultado};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};

const MAX_NOMBRE: usize = 255;

/// Valida el nombre de un archivo o carpeta nuevos (una sola parte, sin `/`).
/// La interfaz aplica las mismas reglas antes de llamar.
pub fn validar_nombre(nombre: &str) -> Resultado<&str> {
    let n = nombre.trim();
    let invalido = |motivo: &str| Err(ArgosError::RutaInvalida(motivo.to_string()));
    if n.is_empty() {
        return invalido("el nombre no puede estar vacío");
    }
    if n == "." || n == ".." {
        return invalido("el nombre no es válido");
    }
    if n.len() > MAX_NOMBRE {
        return invalido("el nombre es demasiado largo");
    }
    if n.chars()
        .any(|c| matches!(c, '/' | '\\' | ':') || c.is_control())
    {
        return invalido("el nombre no puede contener / \\ : ni caracteres de control");
    }
    Ok(n)
}

fn unir(carpeta: &str, nombre: &str) -> String {
    if carpeta.is_empty() {
        nombre.to_string()
    } else {
        format!("{}/{nombre}", carpeta.trim_end_matches('/'))
    }
}

fn ya_existe(nombre: &str) -> ArgosError {
    ArgosError::RutaInvalida(format!("ya existe «{nombre}» en esa carpeta"))
}

fn destino_nuevo(ws: &Workspace, carpeta: &str, nombre: &str) -> Resultado<(PathBuf, String)> {
    let nombre = validar_nombre(nombre)?;
    if !resolver_existente(&ws.raiz, carpeta)?.is_dir() {
        return Err(ArgosError::NoEsCarpeta);
    }
    let relativa = unir(carpeta, nombre);
    let destino = resolver_nuevo(&ws.raiz, &relativa)?;
    if destino.symlink_metadata().is_ok() {
        return Err(ya_existe(nombre));
    }
    Ok((destino, relativa))
}

fn destino_nuevo_en_raiz(raiz: &Path, carpeta: &str, nombre: &str) -> Resultado<(PathBuf, String)> {
    let nombre = validar_nombre(nombre)?;
    if !resolver_existente(raiz, carpeta)?.is_dir() {
        return Err(ArgosError::NoEsCarpeta);
    }
    let relativa = unir(carpeta, nombre);
    let destino = resolver_nuevo(raiz, &relativa)?;
    if destino.symlink_metadata().is_ok() {
        return Err(ya_existe(nombre));
    }
    Ok((destino, relativa))
}

/// Crea un archivo vacío dentro de `carpeta`. Devuelve su ruta relativa.
pub fn crear_archivo(ws: &Workspace, carpeta: &str, nombre: &str) -> Resultado<String> {
    let (destino, relativa) = destino_nuevo(ws, carpeta, nombre)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destino)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => ya_existe(nombre.trim()),
            _ => e.into(),
        })?;
    Ok(relativa)
}

/// Crea una carpeta dentro de `carpeta`. Devuelve su ruta relativa.
pub fn crear_carpeta(ws: &Workspace, carpeta: &str, nombre: &str) -> Resultado<String> {
    let (destino, relativa) = destino_nuevo(ws, carpeta, nombre)?;
    fs::create_dir(&destino).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => ya_existe(nombre.trim()),
        _ => e.into(),
    })?;
    Ok(relativa)
}

/// Variante global de [`crear_archivo`] que valida todo respecto a una raíz.
pub fn crear_archivo_en_raiz(raiz: &Path, carpeta: &str, nombre: &str) -> Resultado<String> {
    let (destino, relativa) = destino_nuevo_en_raiz(raiz, carpeta, nombre)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destino)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => ya_existe(nombre.trim()),
            _ => e.into(),
        })?;
    Ok(relativa)
}

/// Variante global de [`crear_carpeta`] que valida todo respecto a una raíz.
pub fn crear_carpeta_en_raiz(raiz: &Path, carpeta: &str, nombre: &str) -> Resultado<String> {
    let (destino, relativa) = destino_nuevo_en_raiz(raiz, carpeta, nombre)?;
    fs::create_dir(&destino).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => ya_existe(nombre.trim()),
        _ => e.into(),
    })?;
    Ok(relativa)
}

/// Resuelve una entrada existente sin seguir un enlace simbólico final: así
/// renombrar o mover un enlace afecta al enlace y no a lo que apunta. La carpeta
/// que la contiene sí se resuelve y se comprueba dentro de la raíz.
/// Devuelve la ruta absoluta y la ruta relativa de la carpeta contenedora.
fn resolver_entrada(raiz: &Path, ruta: &str) -> Resultado<(PathBuf, String)> {
    let relativa = Path::new(ruta);
    let nombre = relativa
        .file_name()
        .ok_or_else(|| ArgosError::RutaInvalida("no se puede operar sobre la raíz".into()))?;
    let padre_rel = relativa
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let padre = resolver_existente(raiz, &padre_rel)?;
    let absoluta = padre.join(nombre);
    absoluta
        .symlink_metadata()
        .map_err(|_| ArgosError::NoEncontrado(PathBuf::from(ruta)))?;
    Ok((absoluta, padre_rel))
}

fn exigir_movible(ruta: &Path) -> Resultado<()> {
    match ruta.file_name().and_then(|n| n.to_str()) {
        Some(nombre) if es_llave(nombre) => Err(ArgosError::Protegido(nombre.to_string())),
        _ => Ok(()),
    }
}

/// Cambia el nombre de una entrada. Devuelve su nueva ruta relativa.
pub fn renombrar(ws: &Workspace, ruta: &str, nuevo_nombre: &str) -> Resultado<String> {
    renombrar_en_raiz(&ws.raiz, ruta, nuevo_nombre)
}

/// Variante global de [`renombrar`] que valida todo respecto a una raíz.
pub fn renombrar_en_raiz(raiz: &Path, ruta: &str, nuevo_nombre: &str) -> Resultado<String> {
    let nuevo = validar_nombre(nuevo_nombre)?;
    let (origen, padre_rel) = resolver_entrada(raiz, ruta)?;
    exigir_movible(&origen)?;
    let relativa = unir(&padre_rel, nuevo);
    // Valida que el destino quede dentro de la raíz.
    resolver_nuevo(raiz, &relativa)?;
    let destino = origen.with_file_name(nuevo);
    let ocupado = destino.symlink_metadata().is_ok()
        && destino.canonicalize().ok() != origen.canonicalize().ok();
    if ocupado {
        return Err(ya_existe(nuevo));
    }
    if destino != origen {
        fs::rename(&origen, &destino)?;
    }
    Ok(relativa)
}

/// Carpeta de destino existente dentro de la raíz, como ruta absoluta.
fn carpeta_destino(raiz: &Path, carpeta: &str) -> Resultado<PathBuf> {
    let destino = resolver_existente(raiz, carpeta)?;
    if !destino.is_dir() {
        return Err(ArgosError::NoEsCarpeta);
    }
    Ok(destino)
}

/// Una carpeta no se puede mover ni copiar dentro de sí misma.
fn exigir_fuera_de(origen: &Path, destino: &Path) -> Resultado<()> {
    let origen = origen.canonicalize()?;
    if destino.starts_with(&origen) {
        return Err(ArgosError::RutaInvalida(
            "no se puede poner una carpeta dentro de sí misma".into(),
        ));
    }
    Ok(())
}

/// Mueve una entrada a otra carpeta del workspace, con el mismo nombre. No
/// sobrescribe: si ya existe algo con ese nombre, falla. Devuelve la nueva ruta.
pub fn mover(ws: &Workspace, ruta: &str, carpeta: &str) -> Resultado<String> {
    mover_en_raiz(&ws.raiz, ruta, carpeta)
}

/// Variante global de [`mover`] que valida todo respecto a una raíz.
pub fn mover_en_raiz(raiz: &Path, ruta: &str, carpeta: &str) -> Resultado<String> {
    let (origen, padre_rel) = resolver_entrada(raiz, ruta)?;
    exigir_movible(&origen)?;
    let nombre = origen
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| ArgosError::RutaInvalida("el nombre no es válido".into()))?
        .to_string();
    let destino_dir = carpeta_destino(raiz, carpeta)?;
    exigir_fuera_de(&origen, &destino_dir)?;
    let relativa = unir(carpeta, &nombre);
    if padre_rel.trim_end_matches('/') == carpeta.trim_end_matches('/') {
        return Ok(relativa);
    }
    let destino = resolver_nuevo(raiz, &relativa)?;
    if destino.symlink_metadata().is_ok() {
        return Err(ya_existe(&nombre));
    }
    fs::rename(&origen, &destino)?;
    Ok(relativa)
}

/// Copia una entrada (archivo o carpeta entera) a otra carpeta del workspace.
/// Si el nombre ya existe en el destino, usa «nombre copia», «nombre copia 2»...,
/// como el Finder. Devuelve la ruta de la copia.
pub fn copiar(ws: &Workspace, ruta: &str, carpeta: &str) -> Resultado<String> {
    copiar_en_raiz(&ws.raiz, ruta, carpeta)
}

/// Variante global de [`copiar`] que valida todo respecto a una raíz.
pub fn copiar_en_raiz(raiz: &Path, ruta: &str, carpeta: &str) -> Resultado<String> {
    let (origen, _) = resolver_entrada(raiz, ruta)?;
    exigir_movible(&origen)?;
    let nombre = origen
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| ArgosError::RutaInvalida("el nombre no es válido".into()))?
        .to_string();
    let destino_dir = carpeta_destino(raiz, carpeta)?;
    if origen.is_dir() {
        exigir_fuera_de(&origen, &destino_dir)?;
    }
    let libre = nombre_libre(&destino_dir, &nombre);
    let relativa = unir(carpeta, &libre);
    let destino = resolver_nuevo(raiz, &relativa)?;
    copiar_recursivo(&origen, &destino)?;
    Ok(relativa)
}

/// `nombre`, o `nombre copia.ext`, `nombre copia 2.ext`... el primero que no exista.
fn nombre_libre(carpeta: &Path, nombre: &str) -> String {
    if carpeta.join(nombre).symlink_metadata().is_err() {
        return nombre.to_string();
    }
    let (base, ext) = match nombre.rfind('.') {
        Some(i) if i > 0 => (&nombre[..i], &nombre[i..]),
        _ => (nombre, ""),
    };
    (1..)
        .map(|n| {
            if n == 1 {
                format!("{base} copia{ext}")
            } else {
                format!("{base} copia {n}{ext}")
            }
        })
        .find(|candidato| carpeta.join(candidato).symlink_metadata().is_err())
        .unwrap_or_else(|| format!("{base} copia{ext}"))
}

/// Copia un archivo o una carpeta con todo su contenido. Los enlaces simbólicos
/// se copian como enlaces, sin seguirlos.
fn copiar_recursivo(origen: &Path, destino: &Path) -> Resultado<()> {
    let meta = origen.symlink_metadata()?;
    if meta.file_type().is_symlink() {
        #[cfg(unix)]
        std::os::unix::fs::symlink(fs::read_link(origen)?, destino)?;
        return Ok(());
    }
    if meta.is_dir() {
        fs::create_dir(destino)?;
        for entrada in fs::read_dir(origen)? {
            let entrada = entrada?;
            copiar_recursivo(&entrada.path(), &destino.join(entrada.file_name()))?;
        }
        return Ok(());
    }
    fs::copy(origen, destino)?;
    Ok(())
}

/// Mueve una entrada a la Papelera del sistema. Nunca borra de forma directa.
/// Los archivos protegidos y la raíz del workspace se rechazan.
pub fn mover_a_papelera(ws: &Workspace, ruta: &str) -> Resultado<()> {
    mover_a_papelera_en_raiz(&ws.raiz, ruta)
}

/// Variante global de [`mover_a_papelera`] que valida todo respecto a una raíz.
pub fn mover_a_papelera_en_raiz(raiz: &Path, ruta: &str) -> Resultado<()> {
    let (origen, _) = resolver_entrada(raiz, ruta)?;
    exigir_movible(&origen)?;
    enviar_a_papelera(&origen)
}

#[cfg(target_os = "macos")]
fn enviar_a_papelera(ruta: &Path) -> Resultado<()> {
    use trash::TrashContext;
    use trash::macos::{DeleteMethod, TrashContextExtMacos};
    // NSFileManager no pide permisos de automatización como el Finder.
    let mut contexto = TrashContext::default();
    contexto.set_delete_method(DeleteMethod::NsFileManager);
    contexto
        .delete(ruta)
        .map_err(|_| ArgosError::Io("no se pudo mover a la Papelera".into()))
}

#[cfg(not(target_os = "macos"))]
fn enviar_a_papelera(ruta: &Path) -> Resultado<()> {
    trash::delete(ruta).map_err(|_| ArgosError::Io("no se pudo mover a la Papelera".into()))
}

/// Aplicaciones que Argos sabe abrir. La interfaz manda un identificador, nunca
/// un nombre de programa.
pub fn aplicacion(id: &str) -> Resultado<&'static str> {
    match id {
        "vscode" => Ok("Visual Studio Code"),
        "idea" => Ok("IntelliJ IDEA"),
        _ => Err(ArgosError::RutaInvalida("aplicación no admitida".into())),
    }
}

/// Ruta absoluta de un archivo o carpeta para abrirlo con otra app.
/// Los archivos protegidos no se entregan a otras aplicaciones.
pub fn ruta_para_abrir(ws: &Workspace, ruta: &str) -> Resultado<PathBuf> {
    ruta_para_abrir_en_raiz(&ws.raiz, ruta)
}

/// Variante global de [`ruta_para_abrir`] que valida todo respecto a una raíz.
pub fn ruta_para_abrir_en_raiz(raiz: &Path, ruta: &str) -> Resultado<PathBuf> {
    let abs = resolver_existente(raiz, ruta)?;
    exigir_legible(&abs)?;
    Ok(abs)
}

/// Carpeta donde abrir la terminal: la propia si es carpeta, o la que contiene
/// al archivo.
pub fn carpeta_para_terminal(ws: &Workspace, ruta: &str) -> Resultado<PathBuf> {
    carpeta_para_terminal_en_raiz(&ws.raiz, ruta)
}

/// Variante global de [`carpeta_para_terminal`] que valida todo respecto a una raíz.
pub fn carpeta_para_terminal_en_raiz(raiz: &Path, ruta: &str) -> Resultado<PathBuf> {
    let abs = resolver_existente(raiz, ruta)?;
    if abs.is_dir() {
        return Ok(abs);
    }
    abs.parent()
        .map(Path::to_path_buf)
        .ok_or(ArgosError::NoEsCarpeta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    fn escenario() -> (TempDir, Workspace) {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let raiz = base.join("raiz");
        fs::create_dir_all(raiz.join("docs")).unwrap();
        fs::create_dir_all(raiz.join("Túneles")).unwrap();
        fs::create_dir_all(base.join("fuera")).unwrap();
        fs::write(raiz.join("docs/a.txt"), "a").unwrap();
        fs::write(raiz.join("docs/b.txt"), "b").unwrap();
        fs::write(raiz.join(".env.sonar"), "TOKEN=x").unwrap();
        fs::write(raiz.join("llave.pem"), "x").unwrap();
        fs::write(base.join("fuera/secreto.txt"), "no").unwrap();
        symlink(base.join("fuera"), raiz.join("enlace-externo")).unwrap();
        symlink(raiz.join("docs/a.txt"), raiz.join("enlace-a")).unwrap();
        let ws = Workspace {
            id: "ws".into(),
            nombre: "raiz".into(),
            raiz,
        };
        (tmp, ws)
    }

    #[test]
    fn valida_los_nombres() {
        for bueno in ["a.txt", "notas con espacios.md", "Año nuevo", ".gitignore"] {
            assert!(validar_nombre(bueno).is_ok(), "{bueno}");
        }
        assert_eq!(validar_nombre("  a.txt ").unwrap(), "a.txt");
        for malo in ["", "   ", ".", "..", "a/b", "a\\b", "a:b", "a\nb", "a\0b"] {
            assert_eq!(
                validar_nombre(malo).unwrap_err().codigo(),
                "ruta_invalida",
                "{malo:?}"
            );
        }
        assert!(validar_nombre(&"x".repeat(256)).is_err());
    }

    #[test]
    fn crea_archivos_y_carpetas() {
        let (_t, ws) = escenario();
        assert_eq!(
            crear_archivo(&ws, "docs", "nuevo.md").unwrap(),
            "docs/nuevo.md"
        );
        assert!(ws.raiz.join("docs/nuevo.md").is_file());
        assert_eq!(crear_carpeta(&ws, "", "Año").unwrap(), "Año");
        assert!(ws.raiz.join("Año").is_dir());
        assert_eq!(
            crear_archivo(&ws, "Túneles", "con espacios.txt").unwrap(),
            "Túneles/con espacios.txt"
        );
    }

    #[test]
    fn no_pisa_lo_que_ya_existe() {
        let (_t, ws) = escenario();
        for resultado in [
            crear_archivo(&ws, "docs", "a.txt"),
            crear_carpeta(&ws, "", "docs"),
            crear_archivo(&ws, "", "enlace-externo"),
        ] {
            assert!(resultado.is_err());
        }
        assert_eq!(fs::read_to_string(ws.raiz.join("docs/a.txt")).unwrap(), "a");
    }

    #[test]
    fn crear_rechaza_destinos_invalidos() {
        let (_t, ws) = escenario();
        assert_eq!(
            crear_archivo(&ws, "docs", "../x").unwrap_err().codigo(),
            "ruta_invalida"
        );
        assert_eq!(
            crear_archivo(&ws, "..", "x").unwrap_err().codigo(),
            "ruta_invalida"
        );
        assert_eq!(
            crear_archivo(&ws, "enlace-externo", "x")
                .unwrap_err()
                .codigo(),
            "fuera_del_workspace"
        );
        assert_eq!(
            crear_archivo(&ws, "docs/a.txt", "x").unwrap_err().codigo(),
            "no_es_carpeta"
        );
        assert_eq!(
            crear_archivo(&ws, "no-existe", "x").unwrap_err().codigo(),
            "no_encontrado"
        );
        assert!(!ws.raiz.parent().unwrap().join("fuera/x").exists());
    }

    #[test]
    fn renombra_archivos_y_carpetas() {
        let (_t, ws) = escenario();
        assert_eq!(renombrar(&ws, "docs/a.txt", "c.txt").unwrap(), "docs/c.txt");
        assert!(!ws.raiz.join("docs/a.txt").exists());
        assert!(ws.raiz.join("docs/c.txt").is_file());
        assert_eq!(renombrar(&ws, "docs", "documentos").unwrap(), "documentos");
        assert!(ws.raiz.join("documentos/b.txt").is_file());
        // Mismo nombre: no hace nada y no falla.
        assert_eq!(renombrar(&ws, "Túneles", "Túneles").unwrap(), "Túneles");
    }

    #[test]
    fn renombrar_no_pisa_ni_sale_del_workspace() {
        let (_t, ws) = escenario();
        assert!(renombrar(&ws, "docs/a.txt", "b.txt").is_err());
        assert_eq!(fs::read_to_string(ws.raiz.join("docs/b.txt")).unwrap(), "b");
        assert_eq!(
            renombrar(&ws, "docs/a.txt", "../a.txt")
                .unwrap_err()
                .codigo(),
            "ruta_invalida"
        );
        assert_eq!(
            renombrar(&ws, "enlace-externo/secreto.txt", "x")
                .unwrap_err()
                .codigo(),
            "fuera_del_workspace"
        );
        assert_eq!(
            renombrar(&ws, "../fuera/secreto.txt", "x")
                .unwrap_err()
                .codigo(),
            "ruta_invalida"
        );
        assert_eq!(
            renombrar(&ws, "", "x").unwrap_err().codigo(),
            "ruta_invalida"
        );
    }

    #[test]
    fn renombrar_un_enlace_no_toca_su_destino() {
        let (_t, ws) = escenario();
        renombrar(&ws, "enlace-a", "enlace-b").unwrap();
        assert!(ws.raiz.join("docs/a.txt").is_file());
        assert!(ws.raiz.join("enlace-b").symlink_metadata().is_ok());
        assert!(ws.raiz.join("enlace-a").symlink_metadata().is_err());
    }

    #[test]
    fn los_protegidos_no_se_renombran() {
        let (_t, ws) = escenario();
        let ruta = "llave.pem";
        assert_eq!(
            renombrar(&ws, ruta, "otro").unwrap_err().codigo(),
            "protegido"
        );
        assert!(ws.raiz.join(ruta).exists());
    }

    #[test]
    fn mover_a_la_papelera_saca_el_archivo_de_la_carpeta() {
        let (_t, ws) = escenario();
        fs::write(ws.raiz.join("docs/solo-para-la-papelera-argos.txt"), "x").unwrap();
        mover_a_papelera(&ws, "docs/solo-para-la-papelera-argos.txt").unwrap();
        assert!(
            !ws.raiz
                .join("docs/solo-para-la-papelera-argos.txt")
                .exists()
        );
        assert!(ws.raiz.join("docs/a.txt").exists(), "no toca a los demás");
    }

    #[test]
    fn mover_un_enlace_no_mueve_su_destino() {
        let (_t, ws) = escenario();
        mover_a_papelera(&ws, "enlace-a").unwrap();
        assert!(ws.raiz.join("enlace-a").symlink_metadata().is_err());
        assert!(ws.raiz.join("docs/a.txt").is_file());
    }

    #[test]
    fn la_raiz_y_los_protegidos_no_se_mueven() {
        let (_t, ws) = escenario();
        for ruta in ["", ".", "./"] {
            assert_eq!(
                mover_a_papelera(&ws, ruta).unwrap_err().codigo(),
                "ruta_invalida",
                "{ruta:?}"
            );
        }
        assert!(ws.raiz.is_dir());
        let ruta = "llave.pem";
        assert_eq!(
            mover_a_papelera(&ws, ruta).unwrap_err().codigo(),
            "protegido"
        );
        assert!(ws.raiz.join(ruta).exists());
    }

    #[test]
    fn mover_rechaza_rutas_fuera_del_workspace() {
        let (_t, ws) = escenario();
        let fuera = ws.raiz.parent().unwrap().join("fuera/secreto.txt");
        for ruta in [
            "../fuera/secreto.txt",
            "enlace-externo/secreto.txt",
            fuera.to_str().unwrap(),
        ] {
            assert!(mover_a_papelera(&ws, ruta).is_err(), "{ruta}");
        }
        assert!(fuera.exists());
        assert_eq!(
            mover_a_papelera(&ws, "no-existe").unwrap_err().codigo(),
            "no_encontrado"
        );
    }

    #[test]
    fn solo_abre_las_aplicaciones_conocidas() {
        assert_eq!(aplicacion("vscode").unwrap(), "Visual Studio Code");
        assert_eq!(aplicacion("idea").unwrap(), "IntelliJ IDEA");
        assert!(aplicacion("rm -rf").is_err());
    }

    #[test]
    fn abrir_con_valida_la_ruta_y_los_protegidos() {
        let (_t, ws) = escenario();
        assert_eq!(ruta_para_abrir(&ws, "docs").unwrap(), ws.raiz.join("docs"));
        assert_eq!(
            ruta_para_abrir(&ws, "llave.pem").unwrap_err().codigo(),
            "protegido"
        );
        assert!(ruta_para_abrir(&ws, "enlace-externo").is_err());
        assert!(ruta_para_abrir(&ws, "../fuera").is_err());
    }

    #[test]
    fn la_terminal_se_abre_en_una_carpeta() {
        let (_t, ws) = escenario();
        assert_eq!(
            carpeta_para_terminal(&ws, "docs").unwrap(),
            ws.raiz.join("docs")
        );
        assert_eq!(
            carpeta_para_terminal(&ws, "docs/a.txt").unwrap(),
            ws.raiz.join("docs")
        );
        assert_eq!(carpeta_para_terminal(&ws, "").unwrap(), ws.raiz);
        assert!(carpeta_para_terminal(&ws, "enlace-externo").is_err());
    }

    #[test]
    fn mueve_archivos_y_carpetas_sin_sobrescribir() {
        let (_t, ws) = escenario();
        fs::create_dir_all(ws.raiz.join("destino")).unwrap();
        assert_eq!(
            mover(&ws, "docs/a.txt", "destino").unwrap(),
            "destino/a.txt"
        );
        assert!(ws.raiz.join("destino/a.txt").exists() && !ws.raiz.join("docs/a.txt").exists());
        // Mover una carpeta con su contenido.
        assert_eq!(mover(&ws, "docs", "destino").unwrap(), "destino/docs");
        assert!(ws.raiz.join("destino/docs/b.txt").exists());
        // No sobrescribe.
        fs::write(ws.raiz.join("otro.txt"), "x").unwrap();
        fs::write(ws.raiz.join("destino/otro.txt"), "y").unwrap();
        assert_eq!(
            mover(&ws, "otro.txt", "destino").unwrap_err().codigo(),
            "ruta_invalida"
        );
        assert_eq!(
            fs::read_to_string(ws.raiz.join("destino/otro.txt")).unwrap(),
            "y"
        );
    }

    #[test]
    fn no_mueve_una_carpeta_dentro_de_si_misma_ni_fuera_del_workspace() {
        let (_t, ws) = escenario();
        fs::create_dir_all(ws.raiz.join("docs/sub")).unwrap();
        assert_eq!(
            mover(&ws, "docs", "docs/sub").unwrap_err().codigo(),
            "ruta_invalida"
        );
        assert!(mover(&ws, "docs/a.txt", "../fuera").is_err());
        assert!(mover(&ws, "docs/a.txt", "enlace-externo").is_err());
        assert_eq!(
            mover(&ws, "llave.pem", "docs").unwrap_err().codigo(),
            "protegido"
        );
        // A su misma carpeta: no hace nada.
        assert_eq!(mover(&ws, "docs/a.txt", "docs").unwrap(), "docs/a.txt");
    }

    #[test]
    fn copia_con_nombre_libre_como_el_finder() {
        let (_t, ws) = escenario();
        assert_eq!(
            copiar(&ws, "docs/a.txt", "docs").unwrap(),
            "docs/a copia.txt"
        );
        assert_eq!(
            copiar(&ws, "docs/a.txt", "docs").unwrap(),
            "docs/a copia 2.txt"
        );
        assert_eq!(
            fs::read_to_string(ws.raiz.join("docs/a copia.txt")).unwrap(),
            "a"
        );
        // Una carpeta entera, a la raíz.
        assert_eq!(copiar(&ws, "docs", "").unwrap(), "docs copia");
        assert!(ws.raiz.join("docs copia/b.txt").exists());
        assert!(ws.raiz.join("docs/a.txt").exists());
        assert_eq!(
            copiar(&ws, "docs", "docs").unwrap_err().codigo(),
            "ruta_invalida"
        );
    }

    #[test]
    fn las_variantes_en_raiz_no_salen_de_su_raiz() {
        let (_t, ws) = escenario();
        let raiz = ws.raiz.as_path();
        assert_eq!(
            renombrar_en_raiz(raiz, "docs/a.txt", "c.txt").unwrap(),
            "docs/c.txt"
        );
        assert_eq!(
            mover_en_raiz(raiz, "docs/c.txt", "Túneles").unwrap(),
            "Túneles/c.txt"
        );
        assert_eq!(copiar_en_raiz(raiz, "Túneles/c.txt", "").unwrap(), "c.txt");
        assert!(renombrar_en_raiz(raiz, "", "x").is_err());
        assert!(mover_en_raiz(raiz, "docs/b.txt", "../fuera").is_err());
        assert!(mover_en_raiz(raiz, "llave.pem", "docs").is_err());
        assert!(mover_a_papelera_en_raiz(raiz, "../fuera/secreto.txt").is_err());
        assert!(ruta_para_abrir_en_raiz(raiz, "llave.pem").is_err());
        assert_eq!(
            carpeta_para_terminal_en_raiz(raiz, "docs/b.txt").unwrap(),
            raiz.join("docs")
        );
    }
}
