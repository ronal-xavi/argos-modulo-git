//! Archivos sensibles: variables de entorno (`.env*`) y llaves privadas.
//!
//! - **Llaves y credenciales** (`es_llave`): se listan con candado y el lector
//!   de texto general las bloquea. Archivos tiene un visor local explícito para
//!   `.pem`, `.key` y `.crt`.
//! - **Variables de entorno** (`es_entorno`): en Archivos se ven y se editan como
//!   cualquier archivo, con su propio ícono (decisión del usuario, 2026-11-22).
//! - En Git (`es_protegido`, las dos cosas) no se muestran ni se confirman, para
//!   que un token no termine en un commit.

const EXTENSIONES: &[&str] = &["pem", "key", "p12", "pfx", "jks", "keystore", "ppk"];
const LLAVES_SSH: &[&str] = &["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];
const NOMBRES: &[&str] = &["credentials", ".netrc", ".pgpass"];
/// Variantes de `.env` que sí son plantillas sin secretos.
const PLANTILLAS_ENV: &[&str] = &[".env.example", ".env.sample", ".env.template"];

/// Protegido en Git: variables de entorno con secretos o llaves.
pub fn es_protegido(nombre: &str) -> bool {
    let minusculas = nombre.to_lowercase();
    (es_entorno(&minusculas) && !PLANTILLAS_ENV.contains(&minusculas.as_str()))
        || es_llave(&minusculas)
}

/// Archivo de variables de entorno: `.env` o `.env.<algo>` (también las plantillas).
pub fn es_entorno(nombre: &str) -> bool {
    let n = nombre.to_lowercase();
    n == ".env" || n.starts_with(".env.")
}

/// Llave privada o archivo de credenciales protegido en la lectura general.
pub fn es_llave(nombre: &str) -> bool {
    let minusculas = nombre.to_lowercase();
    let n = minusculas.as_str();
    if NOMBRES.contains(&n) || LLAVES_SSH.contains(&n) {
        return true;
    }
    match n.rsplit_once('.') {
        Some((_, ext)) => EXTENSIONES.contains(&ext),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{es_entorno, es_llave, es_protegido};

    #[test]
    fn los_env_se_leen_en_archivos_pero_las_llaves_no() {
        for n in [".env", ".env.sonar", ".ENV.POSTMAN", ".env.example"] {
            assert!(es_entorno(n) && !es_llave(n), "{n} es de entorno y se lee");
        }
        for n in ["servidor.pem", "id_rsa", "credentials"] {
            assert!(es_llave(n) && !es_entorno(n), "{n} es una llave");
        }
        assert!(!es_entorno("environment.ts") && !es_entorno(".envrc"));
    }

    #[test]
    fn protege_los_env_del_workspace() {
        for n in [
            ".env",
            ".env.sonar",
            ".env.azure-devops",
            ".env.postman",
            ".ENV.SONAR",
        ] {
            assert!(es_protegido(n), "{n} debería estar protegido");
        }
    }

    #[test]
    fn protege_llaves_y_certificados() {
        for n in [
            "aws-bdr-key-pair-integracion-qa-01.pem",
            "servidor.key",
            "cert.p12",
            "id_rsa",
            "id_ed25519",
            "credentials",
        ] {
            assert!(es_protegido(n), "{n} debería estar protegido");
        }
    }

    #[test]
    fn deja_pasar_archivos_normales_y_plantillas() {
        for n in [
            ".env.example",
            "id_rsa.pub",
            "CLAUDE.md",
            "projects.yaml",
            "environment.ts",
            "keys.json",
            "Makefile",
        ] {
            assert!(!es_protegido(n), "{n} no debería estar protegido");
        }
    }
}
