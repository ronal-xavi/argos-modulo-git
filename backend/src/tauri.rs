//! Lo mínimo de Tauri que usan los comandos copiados de Core, para conservarlos casi
//! intactos: `State` es una referencia al servicio, `async_runtime` es Tokio, `AppHandle`
//! abre URL con `open` y `WebviewWindow` emite por el canal del módulo.

use argos_sidecar::Emisor;
use serde::Serialize;
use std::ops::Deref;
use std::process::Command;

/// Servicio que el comando recibe ya resuelto.
pub struct State<'a, T: ?Sized>(pub &'a T);

impl<'a, T: ?Sized> State<'a, T> {
    pub fn inner(&self) -> &'a T {
        self.0
    }
}

impl<T: ?Sized> Deref for State<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0
    }
}

pub mod async_runtime {
    pub use tokio::task::{spawn, spawn_blocking};

    #[cfg(test)]
    pub fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("runtime de pruebas")
            .block_on(f)
    }
}

/// Abre URL en el navegador del sistema.
#[derive(Clone, Copy, Default)]
pub struct AppHandle;

pub trait OpenerExt {
    fn opener(&self) -> Abridor;
}

impl OpenerExt for AppHandle {
    fn opener(&self) -> Abridor {
        Abridor
    }
}

pub struct Abridor;

impl Abridor {
    pub fn open_url(&self, url: &str, _con: Option<&str>) -> Result<(), ()> {
        match Command::new("/usr/bin/open").arg(url).status() {
            Ok(estado) if estado.success() => Ok(()),
            _ => Err(()),
        }
    }
}

/// La ventana que hizo la petición: los eventos salen por el canal del módulo y Core los
/// entrega a su interfaz.
pub struct WebviewWindow {
    pub emisor: Emisor,
}

impl WebviewWindow {
    pub fn label(&self) -> &str {
        "main"
    }

    pub fn emit_to<S: Serialize>(&self, _destino: &str, evento: &str, datos: S) -> Result<(), ()> {
        self.emisor.emitir(evento, datos);
        Ok(())
    }
}
