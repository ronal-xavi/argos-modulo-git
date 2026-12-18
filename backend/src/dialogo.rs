//! Selector de carpetas de macOS. El sidecar no tiene ventana propia: lo pide a
//! `osascript`, que muestra el panel del sistema y devuelve la ruta elegida.

use crate::error::{ArgosError, Resultado};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Escapa un texto para meterlo entre comillas en AppleScript.
fn cadena(texto: &str) -> String {
    format!("\"{}\"", texto.replace('\\', "\\\\").replace('"', "\\\""))
}

/// La carpeta elegida, o `None` si el usuario cancela.
pub fn elegir_carpeta(titulo: &str, inicio: &Path) -> Resultado<Option<PathBuf>> {
    let mut guion = format!("set f to choose folder with prompt {}", cadena(titulo));
    if inicio.is_dir() {
        guion.push_str(&format!(
            " default location (POSIX file {})",
            cadena(&inicio.to_string_lossy())
        ));
    }
    let salida = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(&guion)
        .arg("-e")
        .arg("POSIX path of f")
        .output()
        .map_err(|_| ArgosError::Io("no se pudo abrir el selector de carpetas".into()))?;
    if !salida.status.success() {
        // -128: el usuario canceló.
        return Ok(None);
    }
    let ruta = String::from_utf8_lossy(&salida.stdout).trim().to_owned();
    if ruta.is_empty() {
        return Ok(None);
    }
    Ok(Some(PathBuf::from(ruta.trim_end_matches('/'))))
}

#[cfg(test)]
mod tests {
    use super::cadena;

    #[test]
    fn escapa_comillas_y_barras() {
        assert_eq!(cadena(r#"a "b" \c"#), r#""a \"b\" \\c""#);
    }
}
