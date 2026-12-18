//! Pull requests del repositorio y revisión local de las ramas.

use super::config_workspace::Proveedor as Tipo;
use super::proveedor::{Cliente, Remoto, error, lista, rama, texto};
use crate::adapters::git::Git;
use crate::error::{ArgosError, Resultado};
use reqwest::{Method, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    id: u64,
    titulo: String,
    descripcion: String,
    origen: String,
    destino: String,
    estado: String,
    build: EstadoBuild,
    aprobaciones: Option<usize>,
    work_items: Vec<u64>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
enum EstadoBuild {
    #[default]
    SinDatos,
    Correcto,
    EnCurso,
    Fallido,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListaPr {
    proveedor: &'static str,
    pull_requests: Vec<PullRequest>,
}

#[derive(Serialize)]
pub struct RamasPr {
    actual: Option<String>,
    origenes: Vec<String>,
    destinos: HashMap<String, Vec<String>>,
}

#[derive(Serialize)]
pub struct Revision {
    conflictos: bool,
    publicado: bool,
    destino_publicado: bool,
    cantidad: u64,
    commits: Vec<CommitPr>,
    /// Archivos que cambian en el PR, desde la base común (`destino...origen`).
    cantidad_archivos: usize,
    archivos: Vec<ArchivoPr>,
}

#[derive(Serialize)]
pub struct CommitPr {
    id: String,
    titulo: String,
}

#[derive(Serialize)]
pub struct ArchivoPr {
    /// `A`, `M`, `D` o `T`.
    estado: String,
    ruta: String,
}

/// Tope de archivos que se entregan a la interfaz; la cantidad se cuenta completa.
const MAX_ARCHIVOS_PR: usize = 500;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NuevoPr {
    pub origen: String,
    pub destino: String,
    titulo: String,
    descripcion: String,
    work_items: Vec<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Creado {
    id: u64,
    proveedor: &'static str,
    vinculos: Vec<Vinculo>,
}

#[derive(Serialize)]
pub struct Vinculo {
    id: u64,
    verificado: bool,
    mensaje: String,
}

fn sin_destino() -> ArgosError {
    ArgosError::Dominio {
        codigo: "sin_destino",
        mensaje: "Elige una rama destino válida para este origen.".into(),
    }
}

pub(super) fn ref_rama(rama: &str) -> String {
    format!("refs/heads/{rama}")
}

pub fn ramas(git: &Git) -> Resultado<RamasPr> {
    let salida = git.ejecutar(&[
        "for-each-ref",
        "--sort=-version:refname",
        "--format=%(refname)",
        "refs/heads",
        "refs/remotes/origin",
    ])?;
    let mut origenes = Vec::new();
    let mut disponibles = Vec::new();
    for referencia in salida.stdout.lines() {
        let nombre = if let Some(local) = referencia.strip_prefix("refs/heads/") {
            origenes.push(local.to_owned());
            local
        } else if let Some(remota) = referencia.strip_prefix("refs/remotes/origin/") {
            if remota == "HEAD" {
                continue;
            }
            remota
        } else {
            continue;
        };
        if !disponibles.iter().any(|r| r == nombre) {
            disponibles.push(nombre.to_owned());
        }
    }
    let actual = git.ejecutar_sin_fallar(&["symbolic-ref", "--quiet", "--short", "HEAD"], None)?;
    let actual = (actual.codigo == 0).then(|| actual.stdout.trim().to_owned());
    let principal = git.ejecutar_sin_fallar(
        &["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"],
        None,
    )?;
    let principal = principal.stdout.trim().strip_prefix("refs/remotes/origin/");
    let destinos = origenes
        .iter()
        .map(|origen| {
            (
                origen.clone(),
                destinos_para(origen, &disponibles, principal),
            )
        })
        .collect();
    Ok(RamasPr {
        actual,
        origenes,
        destinos,
    })
}

fn destinos_para(origen: &str, disponibles: &[String], principal: Option<&str>) -> Vec<String> {
    let existe = |r: &str| disponibles.iter().any(|d| d == r && d != origen);
    let integrar = ["feature/", "bugfix/", "refactor/", "chore/"]
        .iter()
        .any(|p| origen.starts_with(p));
    let liberar = origen.starts_with("hotfix/") || origen.starts_with("release/");
    if origen == "develop" {
        return disponibles
            .iter()
            .filter(|r| r.starts_with("release/"))
            .cloned()
            .collect();
    }
    let sugerida = if integrar && existe("develop") {
        Some("develop")
    } else if liberar {
        principal
            .filter(|r| matches!(*r, "main" | "master") && existe(r))
            .or_else(|| ["main", "master"].into_iter().find(|r| existe(r)))
    } else {
        principal
            .filter(|r| existe(r))
            .or_else(|| ["main", "master"].into_iter().find(|r| existe(r)))
    };
    sugerida.into_iter().map(str::to_owned).collect()
}

pub fn validar_ramas(git: &Git, origen: &str, destino: &str) -> Resultado<()> {
    let opciones = ramas(git)?;
    if !origen.starts_with('-')
        && !destino.starts_with('-')
        && opciones
            .destinos
            .get(origen)
            .is_some_and(|ramas| ramas.iter().any(|r| r == destino))
    {
        Ok(())
    } else {
        Err(sin_destino())
    }
}

pub fn revisar(git: &Git, origen: &str, destino: &str) -> Resultado<Revision> {
    validar_ramas(git, origen, destino)?;
    let desde = resolver(git, &ref_rama(origen))?.ok_or_else(sin_destino)?;
    let publicado =
        resolver(git, &format!("refs/remotes/origin/{origen}"))?.as_ref() == Some(&desde);
    let remoto = resolver(git, &format!("refs/remotes/origin/{destino}"))?;
    let destino_publicado = remoto.is_some();
    let hasta = match remoto {
        Some(id) => id,
        None => resolver(git, &ref_rama(destino))?.ok_or_else(sin_destino)?,
    };
    let fusion = git.ejecutar_sin_fallar(&["merge-tree", "--write-tree", &hasta, &desde], None)?;
    if !matches!(fusion.codigo, 0 | 1) {
        return Err(error(
            "Git no pudo revisar la fusión. Comprueba que soporta merge-tree --write-tree y que las ramas tienen una base común.",
        ));
    }
    let rango = format!("{hasta}..{desde}");
    let cantidad = git
        .ejecutar(&["rev-list", "--count", &rango, "--"])?
        .stdout
        .trim()
        .parse()
        .map_err(|_| error("Git no devolvió el número de commits."))?;
    let commits = git
        .ejecutar(&["log", "-30", "--format=%h%x09%s", &rango, "--"])?
        .stdout
        .lines()
        .filter_map(|linea| {
            let (id, titulo) = linea.split_once('\t')?;
            Some(CommitPr {
                id: id.into(),
                titulo: titulo.into(),
            })
        })
        .collect();
    let archivos = archivos_entre(git, &hasta, &desde)?;
    Ok(Revision {
        conflictos: fusion.codigo == 1,
        publicado,
        destino_publicado,
        cantidad,
        commits,
        cantidad_archivos: archivos.len(),
        archivos: archivos.into_iter().take(MAX_ARCHIVOS_PR).collect(),
    })
}

/// `git diff --name-status destino...origen`: lo que el PR cambia desde la base común.
fn archivos_entre(git: &Git, hasta: &str, desde: &str) -> Resultado<Vec<ArchivoPr>> {
    let rango = format!("{hasta}...{desde}");
    let salida = git.ejecutar(&[
        "diff",
        "--name-status",
        "-z",
        "--no-renames",
        "--no-ext-diff",
        &rango,
        "--",
    ])?;
    let mut partes = salida.stdout.split('\0').filter(|p| !p.is_empty());
    let mut archivos = Vec::new();
    while let (Some(estado), Some(ruta)) = (partes.next(), partes.next()) {
        archivos.push(ArchivoPr {
            estado: estado.chars().take(1).collect(),
            ruta: ruta.into(),
        });
    }
    Ok(archivos)
}

fn resolver(git: &Git, referencia: &str) -> Resultado<Option<String>> {
    let salida = git.ejecutar_sin_fallar(
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            referencia,
        ],
        None,
    )?;
    Ok((salida.codigo == 0).then(|| salida.stdout.trim().to_owned()))
}

impl Revision {
    pub fn verificar_publicacion(&self) -> Resultado<()> {
        if self.conflictos {
            return Err(error(
                "Resuelve los conflictos entre las ramas antes de crear el pull request.",
            ));
        }
        if !self.publicado || !self.destino_publicado {
            return Err(error(
                "Actualiza las referencias de origin y publica los commits del origen antes de crear el pull request.",
            ));
        }
        if self.cantidad == 0 {
            return Err(error("La rama de origen no aporta commits al destino."));
        }
        Ok(())
    }
}

fn azure_repo(r: &Remoto) -> [&str; 7] {
    [
        &r.organizacion,
        &r.proyecto,
        "_apis",
        "git",
        "repositories",
        &r.repositorio,
        "pullRequests",
    ]
}

pub(super) fn github_repo(r: &Remoto) -> [&str; 3] {
    ["repos", &r.organizacion, &r.repositorio]
}

fn id_pr(tipo: Tipo, dato: &Value) -> Resultado<u64> {
    dato[match tipo { Tipo::Azure => "pullRequestId", Tipo::Github => "number" }]
        .as_u64().filter(|id| *id > 0)
        .ok_or_else(|| error("El proveedor no devolvió el identificador del pull request. Actualiza la lista antes de volver a intentarlo."))
}

pub fn etiqueta(tipo: Tipo) -> &'static str {
    match tipo {
        Tipo::Azure => "Azure DevOps",
        Tipo::Github => "GitHub",
    }
}

pub async fn listar(cliente: Cliente, r: Remoto) -> Resultado<ListaPr> {
    let datos = match cliente.tipo {
        Tipo::Azure => {
            cliente
                .get(
                    &azure_repo(&r),
                    &[("searchCriteria.status", "all"), ("$top", "20")],
                )
                .await?
        }
        Tipo::Github => {
            cliente
                .get(
                    &[github_repo(&r).as_slice(), &["pulls"]].concat(),
                    &[
                        ("state", "all"),
                        ("per_page", "20"),
                        ("sort", "created"),
                        ("direction", "desc"),
                    ],
                )
                .await?
        }
    };
    let datos = if cliente.tipo == Tipo::Azure {
        lista(&datos["value"])
    } else {
        lista(&datos)
    };
    let cliente = Arc::new(cliente);
    let remoto = Arc::new(r);
    let mut pull_requests = Vec::new();
    for lote in datos.chunks(4) {
        let mut consultas = Vec::new();
        for dato in lote {
            let id = id_pr(cliente.tipo, dato)?;
            let dato = dato.clone();
            let cliente = Arc::clone(&cliente);
            let remoto = Arc::clone(&remoto);
            consultas.push(crate::tauri::async_runtime::spawn(async move {
                match cliente.tipo {
                    Tipo::Azure => pr_azure(&cliente, &remoto, id, &dato).await,
                    Tipo::Github => pr_github(&cliente, &remoto, id, &dato).await,
                }
            }));
        }
        for consulta in consultas {
            pull_requests.push(
                consulta
                    .await
                    .map_err(|_| error("No se pudo consultar el detalle del pull request."))?,
            );
        }
    }
    Ok(ListaPr {
        proveedor: etiqueta(cliente.tipo),
        pull_requests,
    })
}

async fn pr_azure(c: &Cliente, r: &Remoto, id: u64, dato: &Value) -> PullRequest {
    let id_str = id.to_string();
    let estado = match (texto(dato, "status"), dato["isDraft"].as_bool()) {
        ("completed", _) => "Fusionado",
        ("abandoned", _) => "Abandonado",
        (_, Some(true)) => "Borrador",
        _ => "Activo",
    };
    let build = if let Some(proyecto) = dato["repository"]["project"]["id"].as_str() {
        politicas(c, r, proyecto, id)
            .await
            .ok()
            .map(|p| {
                lista(&p["value"])
                    .iter()
                    .filter(|v| {
                        let configuracion = &v["configuration"];
                        texto(&configuracion["type"], "id")
                            .eq_ignore_ascii_case("0609b952-1397-4640-95ec-e00a01b2c241")
                            || configuracion["settings"]["buildDefinitionId"].is_u64()
                    })
                    .map(|v| estado_build(texto(v, "status")))
                    .max()
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    } else {
        EstadoBuild::SinDatos
    };
    let work_items = c
        .get(
            &[azure_repo(r).as_slice(), &[&id_str, "workitems"]].concat(),
            &[],
        )
        .await
        .ok()
        .map(|v| ids_work_items(&v["value"]))
        .unwrap_or_default();
    let aprobaciones = dato["reviewers"].as_array().map(|v| {
        v.iter()
            .filter(|r| r["vote"].as_i64() == Some(10) && r["isContainer"].as_bool() != Some(true))
            .count()
    });
    PullRequest {
        id,
        titulo: texto(dato, "title").into(),
        descripcion: texto(dato, "description").into(),
        origen: rama(texto(dato, "sourceRefName")).into(),
        destino: rama(texto(dato, "targetRefName")).into(),
        estado: estado.into(),
        build,
        aprobaciones,
        work_items,
    }
}

async fn pr_github(c: &Cliente, r: &Remoto, id: u64, dato: &Value) -> PullRequest {
    let id_str = id.to_string();
    let base = github_repo(r);
    let reviews = c
        .get(
            &[base.as_slice(), &["pulls", &id_str, "reviews"]].concat(),
            &[("per_page", "100")],
        )
        .await;
    let aprobaciones = reviews.ok().map(|reviews| {
        let mut estados = HashMap::new();
        for review in lista(&reviews) {
            if let Some(usuario) = review["user"]["id"].as_u64() {
                let estado = texto(review, "state");
                if matches!(estado, "APPROVED" | "CHANGES_REQUESTED" | "DISMISSED") {
                    estados.insert(usuario, estado);
                }
            }
        }
        estados
            .values()
            .filter(|estado| **estado == "APPROVED")
            .count()
    });
    let sha = texto(&dato["head"], "sha");
    let mut build = EstadoBuild::SinDatos;
    if !sha.is_empty() {
        if let Ok(checks) = c
            .get(
                &[base.as_slice(), &["commits", sha, "check-runs"]].concat(),
                &[("per_page", "100"), ("filter", "latest")],
            )
            .await
        {
            build = lista(&checks["check_runs"])
                .iter()
                .map(|run| {
                    estado_build(if texto(run, "status") == "completed" {
                        texto(run, "conclusion")
                    } else {
                        texto(run, "status")
                    })
                })
                .max()
                .unwrap_or_default();
        }
        if let Ok(status) = c
            .get(
                &[base.as_slice(), &["commits", sha, "status"]].concat(),
                &[],
            )
            .await
            && status["total_count"]
                .as_u64()
                .is_some_and(|total| total > 0)
        {
            build = build.max(estado_build(texto(&status, "state")));
        }
    }
    let estado = if dato["merged_at"].is_string() {
        "Fusionado"
    } else if texto(dato, "state") == "closed" {
        "Cerrado"
    } else if dato["draft"].as_bool() == Some(true) {
        "Borrador"
    } else {
        "Activo"
    };
    let descripcion = texto(dato, "body");
    PullRequest {
        id,
        titulo: texto(dato, "title").into(),
        descripcion: descripcion.into(),
        origen: texto(&dato["head"], "ref").into(),
        destino: texto(&dato["base"], "ref").into(),
        estado: estado.into(),
        build,
        aprobaciones,
        work_items: descripcion
            .lines()
            .filter_map(|linea| linea.strip_prefix("Refs #")?.parse().ok())
            .collect(),
    }
}

fn estado_build(estado: &str) -> EstadoBuild {
    match estado {
        "approved" | "succeeded" | "success" => EstadoBuild::Correcto,
        "running" | "queued" | "pending" | "in_progress" | "requested" | "waiting" => {
            EstadoBuild::EnCurso
        }
        "rejected" | "broken" | "failed" | "failure" | "error" | "timed_out" | "cancelled"
        | "action_required" | "startup_failure" => EstadoBuild::Fallido,
        _ => EstadoBuild::SinDatos,
    }
}

fn validar_nuevo(nuevo: &NuevoPr) -> Resultado<()> {
    if nuevo.titulo.trim().is_empty()
        || nuevo.titulo.chars().count() > 255
        || nuevo.titulo.contains(['\n', '\r'])
    {
        return Err(error(
            "Escribe un título de una línea de hasta 255 caracteres.",
        ));
    }
    let titulos = [
        "## Historia relacionada",
        "## Descripción",
        "## Cambios realizados",
        "## Lista de validaciones mínimas",
    ];
    let encontrados: Vec<_> = nuevo
        .descripcion
        .lines()
        .filter(|l| l.starts_with("## "))
        .collect();
    if encontrados != titulos || nuevo.descripcion.len() > 32_768 {
        return Err(error(
            "Conserva las cuatro secciones de la descripción y limita el texto a 32 KiB.",
        ));
    }
    if nuevo.work_items.len() > 20 || nuevo.work_items.contains(&0) {
        return Err(error(
            "Indica hasta 20 identificadores positivos de work items.",
        ));
    }
    Ok(())
}

pub async fn crear(c: &Cliente, r: &Remoto, nuevo: NuevoPr) -> Resultado<Creado> {
    validar_nuevo(&nuevo)?;
    let origen = ref_rama(&nuevo.origen);
    let destino = ref_rama(&nuevo.destino);
    let items: Vec<_> = nuevo
        .work_items
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let dato = match c.tipo {
        Tipo::Azure => {
            let base = azure_repo(r);
            let existentes = c
                .get(
                    &base,
                    &[
                        ("searchCriteria.status", "active"),
                        ("searchCriteria.sourceRefName", &origen),
                        ("searchCriteria.targetRefName", &destino),
                        ("$top", "1"),
                    ],
                )
                .await?;
            asegurar_sin_pr(lista(&existentes["value"]))?;
            c.json(c.solicitar(Method::POST, &base)?.json(&json!({
                "sourceRefName": origen, "targetRefName": destino, "title": nuevo.titulo.trim(),
                "description": nuevo.descripcion, "isDraft": true
            })))
            .await?
        }
        Tipo::Github => {
            let base = github_repo(r);
            let endpoint = [base.as_slice(), &["pulls"]].concat();
            let head = format!("{}:{}", r.organizacion, nuevo.origen);
            let existentes = c
                .get(
                    &endpoint,
                    &[("state", "open"), ("head", &head), ("base", &nuevo.destino)],
                )
                .await?;
            asegurar_sin_pr(lista(&existentes))?;
            let mut body = nuevo.descripcion;
            if !items.is_empty() {
                body.push_str("\n\n");
                for id in &items {
                    body.push_str(&format!("Refs #{id}\n"));
                }
            }
            c.json(c.solicitar(Method::POST, &endpoint)?.json(&json!({
                "head": nuevo.origen, "base": nuevo.destino, "title": nuevo.titulo.trim(),
                "body": body, "draft": true
            })))
            .await?
        }
    };
    let id = id_pr(c.tipo, &dato)?;
    let vinculos = vincular_con_pr(c, r, id, &dato, &items).await;
    Ok(Creado {
        id,
        proveedor: etiqueta(c.tipo),
        vinculos,
    })
}

/// Mutación de GraphQL que quita el borrador de un PR de GitHub (REST no lo permite).
const GITHUB_PUBLICAR: &str = "mutation($id: ID!) { markPullRequestReadyForReview(input: {pullRequestId: $id}) { pullRequest { isDraft } } }";

/// Publica un PR en borrador: lo deja listo para revisión. Nunca lo completa ni lo
/// fusiona. Si ya estaba publicado, no hace nada.
pub async fn publicar(c: &Cliente, r: &Remoto, id: u64) -> Resultado<()> {
    let id_str = id.to_string();
    let no_abierto = || error("El pull request ya no está abierto: no se puede publicar.");
    match c.tipo {
        Tipo::Azure => {
            let ruta = [azure_repo(r).as_slice(), &[&id_str]].concat();
            let dato = c.get(&ruta, &[]).await?;
            if id_pr(c.tipo, &dato)? != id || texto(&dato, "status") != "active" {
                return Err(no_abierto());
            }
            if dato["isDraft"].as_bool() != Some(true) {
                return Ok(());
            }
            let respuesta = c
                .json(
                    c.solicitar(Method::PATCH, &ruta)?
                        .json(&json!({ "isDraft": false })),
                )
                .await?;
            if respuesta["isDraft"].as_bool() == Some(true) {
                return Err(error("Azure DevOps no publicó el pull request."));
            }
        }
        Tipo::Github => {
            let base = github_repo(r);
            let dato = c
                .get(&[base.as_slice(), &["pulls", &id_str]].concat(), &[])
                .await?;
            if id_pr(c.tipo, &dato)? != id || texto(&dato, "state") != "open" {
                return Err(no_abierto());
            }
            if dato["draft"].as_bool() != Some(true) {
                return Ok(());
            }
            let nodo = texto(&dato, "node_id");
            if nodo.is_empty() {
                return Err(error(
                    "GitHub no devolvió el identificador del pull request.",
                ));
            }
            let respuesta = c
                .json(c.solicitar(Method::POST, &["graphql"])?.json(&json!({
                    "query": GITHUB_PUBLICAR,
                    "variables": { "id": nodo },
                })))
                .await?;
            // GraphQL responde 200 aunque falle; su mensaje no se repite al usuario.
            let publicado =
                respuesta["data"]["markPullRequestReadyForReview"]["pullRequest"]["isDraft"]
                    .as_bool()
                    == Some(false);
            if respuesta.get("errors").is_some() || !publicado {
                return Err(error(
                    "GitHub no publicó el pull request. Revisa que la credencial pueda escribir en el repositorio.",
                ));
            }
        }
    }
    Ok(())
}

fn asegurar_sin_pr(datos: &[Value]) -> Resultado<()> {
    if datos.is_empty() {
        Ok(())
    } else {
        Err(error(
            "Ya hay un pull request abierto para estas ramas. Actualiza la lista para consultarlo.",
        ))
    }
}

pub async fn vincular(c: &Cliente, r: &Remoto, id: u64, items: &[u64]) -> Resultado<Creado> {
    if c.tipo != Tipo::Azure || items.len() > 20 || items.contains(&0) {
        return Err(error(
            "Selecciona work items válidos para un pull request de Azure DevOps.",
        ));
    }
    let dato = c
        .get(
            &[azure_repo(r).as_slice(), &[&id.to_string()]].concat(),
            &[],
        )
        .await?;
    if texto(&dato, "status") != "active" || id_pr(c.tipo, &dato)? != id {
        return Err(error("El pull request ya no está activo."));
    }
    let vinculos = vincular_con_pr(c, r, id, &dato, items).await;
    Ok(Creado {
        id,
        proveedor: etiqueta(c.tipo),
        vinculos,
    })
}

async fn vincular_con_pr(
    c: &Cliente,
    r: &Remoto,
    id: u64,
    pr: &Value,
    items: &[u64],
) -> Vec<Vinculo> {
    let mut vinculos = Vec::new();
    let mut vistos = HashSet::new();
    for &item in items.iter().filter(|id| vistos.insert(**id)) {
        let resultado = match c.tipo {
            Tipo::Azure => asociar_azure(c, r, pr, id, item).await,
            Tipo::Github => {
                let buscada = format!("Refs #{item}");
                if texto(pr, "body").lines().any(|linea| linea == buscada) {
                    Ok("Referencia incluida en el PR de GitHub.")
                } else {
                    Err(error("GitHub no confirmó la referencia en el PR."))
                }
            }
        };
        let (verificado, mensaje) = match resultado {
            Ok(mensaje) => (true, mensaje.to_owned()),
            Err(e) => (false, e.to_string()),
        };
        vinculos.push(Vinculo {
            id: item,
            verificado,
            mensaje,
        });
    }
    vinculos
}

async fn asociar_azure(
    c: &Cliente,
    r: &Remoto,
    pr: &Value,
    id: u64,
    item: u64,
) -> Resultado<&'static str> {
    let repo = &pr["repository"];
    let repositorio = texto(repo, "id");
    let proyecto = texto(&repo["project"], "id");
    if !es_uuid(proyecto) || !es_uuid(repositorio) {
        return Err(error(
            "Azure DevOps no devolvió los identificadores del proyecto y del repositorio.",
        ));
    }
    let item_str = item.to_string();
    let ruta = [&*r.organizacion, "_apis", "wit", "workitems", &item_str];
    let actual = c.get(&ruta, &[("$expand", "relations")]).await?;
    let prefijo = format!("vstfs:///Git/PullRequestId/{proyecto}");
    let correcto = format!("{prefijo}%2F{repositorio}%2F{id}");
    let incorrecto = format!("{prefijo}/{repositorio}/{id}");
    let mut parche = Vec::new();
    let mut existe = false;
    for (i, relacion) in lista(&actual["relations"]).iter().enumerate().rev() {
        if texto(relacion, "rel") != "ArtifactLink"
            || texto(&relacion["attributes"], "name") != "Pull Request"
        {
            continue;
        }
        let url = texto(relacion, "url");
        if url.eq_ignore_ascii_case(&correcto) {
            existe = true;
        } else if url.eq_ignore_ascii_case(&incorrecto) {
            parche.push(json!({ "op": "remove", "path": format!("/relations/{i}") }));
        }
    }
    if !existe {
        parche.push(json!({ "op": "add", "path": "/relations/-", "value": {
            "rel": "ArtifactLink", "url": correcto, "attributes": { "name": "Pull Request" }
        }}));
    }
    if !parche.is_empty() {
        let revision = actual["rev"]
            .as_u64()
            .ok_or_else(|| error("Azure DevOps no devolvió la revisión del work item."))?;
        parche.insert(
            0,
            json!({ "op": "test", "path": "/rev", "value": revision }),
        );
        c.json(
            c.solicitar(Method::PATCH, &ruta)?
                .header("Content-Type", "application/json-patch+json")
                .json(&parche),
        )
        .await?;
    }
    verificar_azure(c, r, proyecto, id, item).await?;
    Ok("Azure DevOps confirmó el vínculo.")
}

fn es_uuid(valor: &str) -> bool {
    valor.len() == 36
        && valor.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

async fn politicas(c: &Cliente, r: &Remoto, proyecto: &str, id: u64) -> Resultado<Value> {
    let artefacto = format!("vstfs:///CodeReview/CodeReviewId/{proyecto}/{id}");
    c.get(
        &[
            &r.organizacion,
            &r.proyecto,
            "_apis",
            "policy",
            "evaluations",
        ],
        &[("artifactId", &artefacto)],
    )
    .await
}

fn ids_work_items(valores: &Value) -> Vec<u64> {
    lista(valores)
        .iter()
        .filter_map(|v| v["id"].as_u64().or_else(|| v["id"].as_str()?.parse().ok()))
        .collect()
}

async fn verificar_azure(
    c: &Cliente,
    r: &Remoto,
    proyecto: &str,
    id: u64,
    item: u64,
) -> Resultado<()> {
    let id_str = id.to_string();
    let base = [azure_repo(r).as_slice(), &[&id_str]].concat();
    let items = c
        .get(&[base.as_slice(), &["workitems"]].concat(), &[])
        .await;
    let detalle = c.get(&base, &[("includeWorkItemRefs", "true")]).await;
    let evaluaciones = politicas(c, r, proyecto, id).await;
    let (items, detalle) = (items?, detalle?);
    let mut evaluaciones = evaluaciones?;
    let validado = |p: &Value| {
        lista(&p["value"]).iter().any(|v| {
            lista(&v["context"]["linkedWorkItemIds"])
                .iter()
                .any(|id| id.as_u64().or_else(|| id.as_str()?.parse().ok()) == Some(item))
        })
    };
    let pendiente = |p: &Value| {
        lista(&p["value"])
            .iter()
            .any(|v| matches!(texto(v, "status"), "queued" | "running"))
    };
    if !validado(&evaluaciones) && pendiente(&evaluaciones) {
        let _ = crate::tauri::async_runtime::spawn_blocking(|| {
            std::thread::sleep(std::time::Duration::from_secs(1))
        })
        .await;
        evaluaciones = politicas(c, r, proyecto, id).await?;
    }
    if !ids_work_items(&items["value"]).contains(&item)
        || !ids_work_items(&detalle["workItemRefs"]).contains(&item)
    {
        return Err(error(
            "Azure DevOps aún no confirma el vínculo en las dos consultas del pull request.",
        ));
    }
    if !validado(&evaluaciones) {
        return Err(error(if pendiente(&evaluaciones) {
            "El vínculo aparece en el PR. Aún está pendiente la verificación de la política."
        } else {
            "El vínculo aparece en el PR. La evaluación de política aún no confirma este work item."
        }));
    }
    Ok(())
}

pub fn url_web(
    tipo: Tipo,
    r: &Remoto,
    id: Option<u64>,
    ramas: Option<(&str, &str)>,
) -> Resultado<Url> {
    let origen = match tipo {
        Tipo::Azure => "https://dev.azure.com",
        Tipo::Github => "https://github.com",
    };
    let mut url =
        Url::parse(origen).map_err(|_| error("No se pudo preparar la dirección del proveedor."))?;
    {
        let mut segmentos = url
            .path_segments_mut()
            .map_err(|_| error("No se pudo preparar la dirección del proveedor."))?;
        match tipo {
            Tipo::Azure => {
                segmentos.extend([&*r.organizacion, &r.proyecto, "_git", &r.repositorio]);
                if let Some(id) = id {
                    segmentos.extend(["pullrequest", &id.to_string()]);
                } else {
                    segmentos.push("pullrequestcreate");
                }
            }
            Tipo::Github => {
                segmentos.extend([&*r.organizacion, &r.repositorio]);
                if let Some(id) = id {
                    segmentos.extend(["pull", &id.to_string()]);
                } else if let Some((origen, destino)) = ramas {
                    segmentos.extend(["compare", &format!("{destino}...{origen}")]);
                }
            }
        }
    }
    if let Some((origen, destino)) = ramas {
        match tipo {
            Tipo::Azure => {
                url.query_pairs_mut()
                    .append_pair("sourceRef", &ref_rama(origen))
                    .append_pair("targetRef", &ref_rama(destino));
            }
            Tipo::Github => {
                url.query_pairs_mut().append_pair("expand", "1");
            }
        }
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::git::pruebas::repo_temporal;
    use crate::application::proveedor::pruebas_http::{Respuesta, servidor};

    const PROYECTO: &str = "12345678-1234-1234-1234-123456789012";
    const REPO: &str = "23456789-1234-1234-1234-123456789012";

    fn remoto() -> Remoto {
        Remoto {
            organizacion: "org".into(),
            proyecto: "proyecto".into(),
            repositorio: "repo".into(),
        }
    }

    fn nuevo() -> NuevoPr {
        NuevoPr {
            origen: "feature/RT-10-prueba".into(), destino: "develop".into(), titulo: "RT-10".into(),
            descripcion: "## Historia relacionada\nRT-10\n## Descripción\nPrueba\n## Cambios realizados\nCaso de prueba\n## Lista de validaciones mínimas\n- [ ] Pruebas unitarias exitosas.".into(),
            work_items: vec![42],
        }
    }

    #[test]
    fn github_crea_pr_borrador_con_referencia_a_issue() {
        let (c, hilo) = servidor(
            Tipo::Github,
            vec![
                Respuesta::json(json!([])),
                Respuesta::json(json!({ "number": 12, "body": "Refs #42\n" })),
            ],
        );
        let pr = crate::tauri::async_runtime::block_on(crear(&c, &remoto(), nuevo())).unwrap();
        assert_eq!(pr.id, 12);
        assert!(pr.vinculos[0].verificado);
        let peticiones = hilo.join().unwrap();
        assert!(
            peticiones[0]
                .linea
                .starts_with("GET /repos/org/repo/pulls?")
        );
        assert!(
            peticiones[1]
                .linea
                .starts_with("POST /repos/org/repo/pulls ")
        );
        let cuerpo: Value = serde_json::from_str(&peticiones[1].cuerpo).unwrap();
        assert_eq!(cuerpo["draft"], true);
        assert_eq!(cuerpo["base"], "develop");
        let desc = texto(&cuerpo, "body");
        assert!(desc.contains("Refs #42"));
        assert!(!desc.contains("[x]"));
    }

    #[test]
    fn azure_crea_borrador_corrige_solo_el_vinculo_y_confirma_las_tres_consultas() {
        let datos_pr = json!({ "pullRequestId": 12, "repository": { "id": REPO, "project": {"id": PROYECTO} } });
        let (c, hilo) = servidor(
            Tipo::Azure,
            vec![
                Respuesta::json(json!({ "value": [] })),
                Respuesta::json(datos_pr),
                Respuesta::json(json!({ "rev": 7, "relations": [
                    {"rel": "Related", "url": "otro"},
                    {"rel": "ArtifactLink", "url": format!("vstfs:///Git/PullRequestId/{PROYECTO}/{REPO}/12"), "attributes": {"name": "Pull Request"} }
                ]})),
                Respuesta::json(json!({"rev": 8})),
                Respuesta::json(json!({"value": [{"id": "42"}]})),
                Respuesta::json(json!({"workItemRefs": [{"id": "42"}]})),
                Respuesta::json(json!({"value": [{"status": "queued"}]})),
                Respuesta::json(
                    json!({"value": [{"status": "approved", "context": {"linkedWorkItemIds": [42]}}]}),
                ),
            ],
        );
        let pr = crate::tauri::async_runtime::block_on(crear(&c, &remoto(), nuevo())).unwrap();
        assert_eq!(pr.id, 12);
        assert!(pr.vinculos[0].verificado);
        let peticiones = hilo.join().unwrap();
        let cuerpo: Value = serde_json::from_str(&peticiones[1].cuerpo).unwrap();
        assert_eq!(cuerpo["isDraft"], true);
        assert_eq!(cuerpo["targetRefName"], "refs/heads/develop");
        assert!(cuerpo.get("autoCompleteSetBy").is_none());
        let parche: Value = serde_json::from_str(&peticiones[3].cuerpo).unwrap();
        assert_eq!(parche[0], json!({"op": "test", "path": "/rev", "value": 7}));
        assert_eq!(parche[1]["path"], "/relations/1");
        assert_eq!(
            parche[2]["value"]["url"],
            format!("vstfs:///Git/PullRequestId/{PROYECTO}%2F{REPO}%2F12")
        );
        assert!(
            peticiones[3]
                .cabeceras
                .contains("application/json-patch+json")
        );
        assert!(peticiones[4].linea.contains("/12/workitems"));
        assert!(peticiones[5].linea.contains("includeWorkItemRefs=true"));
        assert!(peticiones[6].linea.contains("api-version=7.1-preview.1"));
        assert!(peticiones[7].linea.contains("artifactId="));
    }

    #[test]
    fn azure_conserva_el_id_del_pr_si_falla_el_vinculo() {
        let (c, hilo) = servidor(
            Tipo::Azure,
            vec![
                Respuesta::json(json!({"value": []})),
                Respuesta::json(json!({"pullRequestId": 18})),
            ],
        );
        let pr = crate::tauri::async_runtime::block_on(crear(&c, &remoto(), nuevo())).unwrap();
        assert_eq!(pr.id, 18);
        assert!(!pr.vinculos[0].verificado);
        assert_eq!(hilo.join().unwrap().len(), 2);
    }

    #[test]
    fn azure_publica_un_borrador_con_patch() {
        let (c, hilo) = servidor(
            Tipo::Azure,
            vec![
                Respuesta::json(
                    json!({ "pullRequestId": 12, "status": "active", "isDraft": true }),
                ),
                Respuesta::json(json!({ "pullRequestId": 12, "isDraft": false })),
            ],
        );
        crate::tauri::async_runtime::block_on(publicar(&c, &remoto(), 12)).unwrap();
        let peticiones = hilo.join().unwrap();
        assert!(peticiones[0].linea.starts_with(
            "GET /org/proyecto/_apis/git/repositories/repo/pullRequests/12?api-version=7.1"
        ));
        assert!(peticiones[1].linea.starts_with(
            "PATCH /org/proyecto/_apis/git/repositories/repo/pullRequests/12?api-version=7.1"
        ));
        let cuerpo: Value = serde_json::from_str(&peticiones[1].cuerpo).unwrap();
        assert_eq!(cuerpo, json!({ "isDraft": false }));
    }

    #[test]
    fn azure_no_publica_un_pr_cerrado_ni_repite_uno_publicado() {
        let (c, hilo) = servidor(
            Tipo::Azure,
            vec![
                Respuesta::json(
                    json!({ "pullRequestId": 12, "status": "completed", "isDraft": true }),
                ),
                Respuesta::json(
                    json!({ "pullRequestId": 12, "status": "active", "isDraft": false }),
                ),
            ],
        );
        let e = crate::tauri::async_runtime::block_on(publicar(&c, &remoto(), 12)).unwrap_err();
        assert!(e.to_string().contains("ya no está abierto"));
        crate::tauri::async_runtime::block_on(publicar(&c, &remoto(), 12)).unwrap();
        let peticiones = hilo.join().unwrap();
        assert_eq!(peticiones.len(), 2);
        assert!(peticiones.iter().all(|p| p.linea.starts_with("GET ")));
    }

    #[test]
    fn github_publica_con_la_mutacion_de_graphql() {
        let (c, hilo) = servidor(
            Tipo::Github,
            vec![
                Respuesta::json(
                    json!({ "number": 7, "state": "open", "draft": true, "node_id": "PR_kwDOAbc" }),
                ),
                Respuesta::json(json!({ "data": { "markPullRequestReadyForReview": {
                    "pullRequest": { "isDraft": false } } } })),
            ],
        );
        crate::tauri::async_runtime::block_on(publicar(&c, &remoto(), 7)).unwrap();
        let peticiones = hilo.join().unwrap();
        assert!(
            peticiones[0]
                .linea
                .starts_with("GET /repos/org/repo/pulls/7 ")
        );
        assert!(peticiones[1].linea.starts_with("POST /graphql "));
        let cuerpo: Value = serde_json::from_str(&peticiones[1].cuerpo).unwrap();
        assert!(texto(&cuerpo, "query").contains("markPullRequestReadyForReview"));
        assert_eq!(cuerpo["variables"]["id"], "PR_kwDOAbc");
        assert!(!peticiones[1].cuerpo.contains("merge"));
    }

    #[test]
    fn github_un_error_de_graphql_no_muestra_el_token() {
        let token = ["valor", "sintetico", "para", "pruebas"].join("-");
        let (c, hilo) = servidor(
            Tipo::Github,
            vec![
                Respuesta::json(
                    json!({ "number": 7, "state": "open", "draft": true, "node_id": "PR_kwDOAbc" }),
                ),
                Respuesta::json(json!({ "data": null, "errors": [
                    { "message": format!("Resource not accessible by integration {token}") } ] })),
            ],
        );
        let e = crate::tauri::async_runtime::block_on(publicar(&c, &remoto(), 7)).unwrap_err();
        let mensaje = e.to_string();
        assert!(mensaje.contains("GitHub no publicó"));
        assert!(!mensaje.contains(&token));
        assert!(!mensaje.contains("Resource not accessible"));
        assert_eq!(hilo.join().unwrap().len(), 2);
    }

    #[test]
    fn revisa_gitflow_y_conflictos_en_repo_temporal() {
        let (_tmp, git) = repo_temporal();
        let base = git
            .ejecutar(&["rev-parse", "HEAD"])
            .unwrap()
            .stdout
            .trim()
            .to_owned();
        let commit = |contenido: &str, rama: &str| {
            let blob = git
                .ejecutar_con_entrada(&["hash-object", "-w", "--stdin"], contenido.as_bytes())
                .unwrap();
            let entrada = format!("100644 blob {}\tREADME.md\n", blob.stdout.trim());
            let arbol = git
                .ejecutar_con_entrada(&["mktree"], entrada.as_bytes())
                .unwrap();
            let commit = git
                .ejecutar(&[
                    "commit-tree",
                    arbol.stdout.trim(),
                    "-p",
                    &base,
                    "-m",
                    "cambio",
                ])
                .unwrap();
            git.ejecutar(&["update-ref", &ref_rama(rama), commit.stdout.trim()])
                .unwrap();
            git.ejecutar(&[
                "update-ref",
                &format!("refs/remotes/origin/{rama}"),
                commit.stdout.trim(),
            ])
            .unwrap();
        };
        commit("origen", "feature/prueba");
        git.ejecutar(&["update-ref", "refs/heads/develop", &base])
            .unwrap();
        git.ejecutar(&["update-ref", "refs/remotes/origin/develop", &base])
            .unwrap();
        git.ejecutar(&["update-ref", "refs/heads/release/v2", &base])
            .unwrap();
        let revision = revisar(&git, "feature/prueba", "develop").unwrap();
        assert_eq!(revision.cantidad, 1);
        assert_eq!(revision.cantidad_archivos, 1);
        assert_eq!(
            (
                revision.archivos[0].estado.as_str(),
                revision.archivos[0].ruta.as_str()
            ),
            ("M", "README.md")
        );
        assert!(revision.verificar_publicacion().is_ok());
        assert!(validar_ramas(&git, "develop", "release/v2").is_ok());
        assert!(validar_ramas(&git, "release/v2", "main").is_ok());
        assert_eq!(
            validar_ramas(&git, "feature/prueba", "main")
                .unwrap_err()
                .codigo(),
            "sin_destino"
        );
        commit("destino", "develop");
        let revision = revisar(&git, "feature/prueba", "develop").unwrap();
        assert!(revision.conflictos);
        assert!(revision.verificar_publicacion().is_err());
    }

    #[test]
    fn construir_formulario_codifica_las_ramas() {
        let remoto = remoto();
        let url = url_web(
            Tipo::Azure,
            &remoto,
            None,
            Some(("feature/ajuste+1", "develop")),
        )
        .unwrap();
        assert!(
            url.as_str()
                .starts_with("https://dev.azure.com/org/proyecto/_git/repo/pullrequestcreate?")
        );
        assert!(
            url.query_pairs()
                .any(|(k, v)| k == "sourceRef" && v == "refs/heads/feature/ajuste+1")
        );
        let url = url_web(
            Tipo::Github,
            &remoto,
            None,
            Some(("feature/ajuste", "develop")),
        )
        .unwrap();
        assert!(
            url.as_str()
                .contains("/org/repo/compare/develop...feature%2Fajuste?expand=1")
        );
    }
}
