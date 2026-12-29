//! Backend de Git (Repos). Core lo lanza al abrir el módulo y le habla por stdin y stdout.
//!
//! Los métodos se llaman igual que los antiguos comandos de Tauri y reciben los mismos
//! parámetros. Cada uno trabaja solo con el workspace activo y con los permisos que Core
//! le pasa en la petición.

// `application`, `adapters`, `domain` y `commands` se copiaron de Core: algunas funciones
// solo las usan las pruebas o Core.
#![allow(dead_code)]

mod ajustes;
mod adapters;
mod application;
mod commands;
mod dialogo;
mod domain;
mod error;
mod metodos;
mod sidecar;
mod tauri;

fn main() -> std::io::Result<()> {
    ajustes::registrar(metodos::registrar(argos_sidecar::Modulo::new())).servir()
}
