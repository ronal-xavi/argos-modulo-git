//! Los comandos de Repos que tenía Core, casi sin cambios. Cada archivo termina con su
//! módulo `rpc`, generado, que los expone como métodos del sidecar.

pub mod cambios;
pub mod clonar;
pub mod historial;
pub mod pipelines;
pub mod proveedor;
pub mod pull_requests;
pub mod ramas;
pub mod repos;
pub mod sincronizar;
pub mod stash;
