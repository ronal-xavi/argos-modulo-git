//! Ejecuciones, árbol de tareas y vista previa del log.

use super::config_workspace::Proveedor as Tipo;
use super::proveedor::{Cliente, Remoto, error, lista, rama, texto, web};
use super::pull_requests::{etiqueta, github_repo, ref_rama};
use crate::adapters::git::Git;
use crate::error::Resultado;
use reqwest::{Method, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

const MAX_EJECUCIONES: usize = 30;
const MAX_LINEAS: usize = 500;

#[derive(Deserialize)]
pub struct Filtros {
    pub rama: Option<String>,
    pub commit: Option<String>,
}

#[derive(Serialize)]
pub struct Ejecuciones {
    proveedor: &'static str,
    ejecuciones: Vec<Ejecucion>,
    limitada: bool,
}

#[derive(Serialize)]
pub struct Ejecucion {
    id: u64,
    nombre: String,
    numero: String,
    rama: String,
    commit: String,
    fecha: String,
    disparador: String,
    solicitante: String,
    estado: Estado,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum Estado {
    Correcta,
    Fallida,
    EnCurso,
    Pendiente,
    Omitida,
    Cancelada,
    Parcial,
    Desconocida,
}

#[derive(Serialize)]
pub struct Detalle {
    ejecucion: Ejecucion,
    nodos: Vec<Nodo>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Nodo {
    id: String,
    padre: Option<String>,
    nombre: String,
    tipo: &'static str,
    estado: Estado,
    inicio: Option<String>,
    fin: Option<String>,
    tiene_log: bool,
    #[serde(skip)]
    log_azure: Option<u64>,
    #[serde(skip)]
    log_github: Option<(u64, u64)>,
}

#[derive(Serialize)]
pub struct Log {
    texto: String,
    truncado: bool,
}

pub fn normalizar(git: &Git, filtros: Filtros) -> Resultado<Filtros> {
    let rama = filtros
        .rama
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    if let Some(r) = rama {
        let salida = git.ejecutar_sin_fallar(&["check-ref-format", &ref_rama(r)], None)?;
        if r.starts_with('-') || salida.codigo != 0 {
            return Err(error("Escribe un nombre de rama válido."));
        }
    }
    let mut commit = None;
    if let Some(valor) = filtros
        .commit
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        if !(4..=64).contains(&valor.len()) || !valor.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(error("Escribe el SHA de un commit."));
        }
        if matches!(valor.len(), 40 | 64) {
            commit = Some(valor.to_ascii_lowercase());
        } else {
            let objeto = format!("{valor}^{{commit}}");
            let salida = git.ejecutar_sin_fallar(
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    "--end-of-options",
                    &objeto,
                ],
                None,
            )?;
            if salida.codigo != 0 {
                return Err(error(
                    "El SHA abreviado debe identificar un único commit local.",
                ));
            }
            commit = Some(salida.stdout.trim().to_owned());
        }
    }
    Ok(Filtros {
        rama: rama.map(str::to_owned),
        commit,
    })
}

fn azure_builds(r: &Remoto) -> [&str; 5] {
    [&r.organizacion, &r.proyecto, "_apis", "build", "builds"]
}

async fn repo_azure(c: &Cliente, r: &Remoto) -> Resultado<String> {
    let dato = c
        .get(
            &[
                &r.organizacion,
                &r.proyecto,
                "_apis",
                "git",
                "repositories",
                &r.repositorio,
            ],
            &[],
        )
        .await?;
    dato["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| error("Azure DevOps no devolvió el identificador del repositorio."))
}

pub async fn listar(c: &Cliente, r: &Remoto, filtros: &Filtros) -> Resultado<Ejecuciones> {
    let (ejecuciones, limitada) = match c.tipo {
        Tipo::Azure => listar_azure(c, r, filtros).await?,
        Tipo::Github => listar_github(c, r, filtros).await?,
    };
    Ok(Ejecuciones {
        proveedor: etiqueta(c.tipo),
        ejecuciones,
        limitada,
    })
}

async fn listar_azure(
    c: &Cliente,
    r: &Remoto,
    filtros: &Filtros,
) -> Resultado<(Vec<Ejecucion>, bool)> {
    let repo = repo_azure(c, r).await?;
    let mut consulta = vec![
        ("repositoryId", repo.as_str()),
        ("repositoryType", "TfsGit"),
        ("queryOrder", "queueTimeDescending"),
        (
            "$top",
            if filtros.commit.is_some() {
                "100"
            } else {
                "30"
            },
        ),
    ];
    let rama = filtros.rama.as_deref().map(ref_rama);
    if let Some(rama) = &rama {
        consulta.push(("branchName", rama));
    }
    let mut continuacion = None::<String>;
    let mut ejecuciones = Vec::new();
    for _ in 0..10 {
        let mut pagina = consulta.clone();
        if let Some(token) = &continuacion {
            pagina.push(("continuationToken", token));
        }
        let (datos, cabeceras) = c
            .json_con_cabeceras(c.solicitar_con_consulta(&azure_builds(r), &pagina)?)
            .await?;
        for dato in lista(&datos["value"]) {
            if filtros
                .commit
                .as_ref()
                .is_none_or(|sha| texto(dato, "sourceVersion").eq_ignore_ascii_case(sha))
            {
                if ejecuciones.len() == MAX_EJECUCIONES {
                    return Ok((ejecuciones, true));
                }
                ejecuciones.push(ejecucion(Tipo::Azure, dato)?);
            }
        }
        continuacion = cabeceras
            .get("x-ms-continuationtoken")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        if continuacion.is_none() {
            return Ok((ejecuciones, false));
        }
        if filtros.commit.is_none() || ejecuciones.len() == MAX_EJECUCIONES {
            break;
        }
    }
    Ok((ejecuciones, true))
}

async fn listar_github(
    c: &Cliente,
    r: &Remoto,
    filtros: &Filtros,
) -> Resultado<(Vec<Ejecucion>, bool)> {
    let mut consulta = vec![("per_page", "30")];
    if let Some(rama) = &filtros.rama {
        consulta.push(("branch", rama));
    }
    if let Some(sha) = &filtros.commit {
        consulta.push(("head_sha", sha));
    }
    let datos = c
        .get(
            &[github_repo(r).as_slice(), &["actions", "runs"]].concat(),
            &consulta,
        )
        .await?;
    let ejecuciones: Vec<_> = lista(&datos["workflow_runs"])
        .iter()
        .map(|v| ejecucion(Tipo::Github, v))
        .collect::<Resultado<_>>()?;
    let limitada = datos["total_count"]
        .as_u64()
        .is_some_and(|n| n > ejecuciones.len() as u64);
    Ok((ejecuciones, limitada))
}

fn ejecucion(tipo: Tipo, v: &Value) -> Resultado<Ejecucion> {
    let id = v["id"]
        .as_u64()
        .filter(|id| *id > 0)
        .ok_or_else(|| error("La ejecución no tiene un identificador válido."))?;
    let (nombre, numero, rama, commit, fecha, disparador, solicitante, resultado) = match tipo {
        Tipo::Azure => (
            texto(&v["definition"], "name"),
            texto(v, "buildNumber").to_owned(),
            rama(texto(v, "sourceBranch")),
            texto(v, "sourceVersion"),
            texto(v, "queueTime"),
            texto(v, "reason"),
            texto(&v["requestedFor"], "displayName"),
            texto(v, "result"),
        ),
        Tipo::Github => (
            texto(v, "name"),
            v["run_number"]
                .as_u64()
                .map_or_else(String::new, |n| n.to_string()),
            texto(v, "head_branch"),
            texto(v, "head_sha"),
            texto(v, "created_at"),
            texto(v, "event"),
            texto(&v["actor"], "login"),
            texto(v, "conclusion"),
        ),
    };
    Ok(Ejecucion {
        id,
        nombre: nombre.into(),
        numero,
        rama: rama.into(),
        commit: commit.into(),
        fecha: fecha.into(),
        disparador: disparador.into(),
        solicitante: solicitante.into(),
        estado: estado(texto(v, "status"), resultado),
    })
}

fn estado(fase: &str, resultado: &str) -> Estado {
    match resultado {
        "succeeded" | "success" => Estado::Correcta,
        "failed" | "failure" | "timed_out" | "action_required" | "startup_failure" => {
            Estado::Fallida
        }
        "skipped" | "notApplicable" => Estado::Omitida,
        "canceled" | "cancelled" | "abandoned" => Estado::Cancelada,
        "succeededWithIssues" | "partiallySucceeded" | "neutral" => Estado::Parcial,
        _ => match fase {
            "inProgress" | "in_progress" | "cancelling" => Estado::EnCurso,
            "pending" | "notStarted" | "queued" | "requested" | "waiting" | "postponed" => {
                Estado::Pendiente
            }
            _ => Estado::Desconocida,
        },
    }
}

pub async fn detalle(c: &Cliente, r: &Remoto, id: u64) -> Resultado<Detalle> {
    let ejecucion = obtener_ejecucion(c, r, id).await?;
    let id = id.to_string();
    let nodos = match c.tipo {
        Tipo::Azure => {
            let datos = c
                .get(
                    &[azure_builds(r).as_slice(), &[&id, "timeline"]].concat(),
                    &[],
                )
                .await?;
            nodos_azure(&datos)
        }
        Tipo::Github => {
            let ruta = [github_repo(r).as_slice(), &["actions", "runs", &id, "jobs"]].concat();
            let mut nodos = Vec::new();
            for pagina in 1..=10 {
                let datos = c
                    .get(&ruta, &[("per_page", "100"), ("page", &pagina.to_string())])
                    .await?;
                let trabajos = lista(&datos["jobs"]);
                nodos.extend(nodos_github(trabajos));
                if trabajos.len() < 100
                    || datos["total_count"]
                        .as_u64()
                        .is_some_and(|total| total <= pagina * 100)
                {
                    return Ok(Detalle { ejecucion, nodos });
                }
            }
            return Err(error(
                "La ejecución supera el máximo de trabajos que Argos puede mostrar. Ábrela en GitHub.",
            ));
        }
    };
    Ok(Detalle { ejecucion, nodos })
}

async fn obtener_ejecucion(c: &Cliente, r: &Remoto, id: u64) -> Resultado<Ejecucion> {
    let id_str = id.to_string();
    let dato = match c.tipo {
        Tipo::Azure => {
            let dato = c
                .get(&[azure_builds(r).as_slice(), &[&id_str]].concat(), &[])
                .await?;
            let repo = repo_azure(c, r).await?;
            if !texto(&dato["repository"], "id").eq_ignore_ascii_case(&repo) {
                return Err(error(
                    "La ejecución no pertenece al repositorio seleccionado.",
                ));
            }
            dato
        }
        Tipo::Github => {
            c.get(
                &[github_repo(r).as_slice(), &["actions", "runs", &id_str]].concat(),
                &[],
            )
            .await?
        }
    };
    let dato = ejecucion(c.tipo, &dato)?;
    if dato.id != id {
        return Err(error(
            "El proveedor devolvió una ejecución distinta a la solicitada.",
        ));
    }
    Ok(dato)
}

fn campo(v: &Value, k: &str) -> Option<String> {
    v[k].as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

fn nodos_azure(datos: &Value) -> Vec<Nodo> {
    let mut registros: Vec<_> = lista(&datos["records"]).iter().collect();
    registros.sort_by_key(|v| v["order"].as_u64().unwrap_or_default());
    let mut vistos = HashSet::new();
    registros
        .into_iter()
        .filter_map(|v| {
            let id = campo(v, "id")?;
            if !vistos.insert(id.clone()) {
                return None;
            }
            let log_azure = v["log"]["id"].as_u64();
            let tipo = match texto(v, "type") {
                "Stage" => "Etapa",
                "Phase" => "Fase",
                "Job" => "Trabajo",
                "Task" => "Tarea",
                _ => "Paso",
            };
            Some(Nodo {
                id,
                padre: campo(v, "parentId"),
                nombre: texto(v, "name").into(),
                tipo,
                estado: estado(texto(v, "state"), texto(v, "result")),
                inicio: campo(v, "startTime"),
                fin: campo(v, "finishTime"),
                tiene_log: log_azure.is_some(),
                log_azure,
                log_github: None,
            })
        })
        .collect()
}

fn nodos_github(trabajos: &[Value]) -> Vec<Nodo> {
    let mut nodos = Vec::new();
    for v in trabajos {
        let Some(job) = v["id"].as_u64() else {
            continue;
        };
        let id = job.to_string();
        nodos.push(Nodo {
            id: id.clone(),
            padre: None,
            nombre: texto(v, "name").into(),
            tipo: "Trabajo",
            estado: estado(texto(v, "status"), texto(v, "conclusion")),
            inicio: campo(v, "started_at"),
            fin: campo(v, "completed_at"),
            tiene_log: false,
            log_azure: None,
            log_github: None,
        });
        for s in lista(&v["steps"]) {
            let Some(paso) = s["number"].as_u64() else {
                continue;
            };
            let inicio = campo(s, "started_at");
            nodos.push(Nodo {
                id: format!("{job}:{paso}"),
                padre: Some(id.clone()),
                nombre: texto(s, "name").into(),
                tipo: "Tarea",
                estado: estado(texto(s, "status"), texto(s, "conclusion")),
                tiene_log: inicio.is_some() && texto(s, "conclusion") != "skipped",
                inicio,
                fin: campo(s, "completed_at"),
                log_azure: None,
                log_github: Some((job, paso)),
            });
        }
    }
    nodos
}

pub async fn log(c: &Cliente, r: &Remoto, id: u64, nodo: &str) -> Resultado<Log> {
    let detalle = detalle(c, r, id).await?;
    let tarea = buscar_tarea(&detalle, nodo)?;
    let id = id.to_string();
    let salida = if let Some(log) = tarea.log_azure {
        let log = log.to_string();
        let ruta = [azure_builds(r).as_slice(), &[&id, "logs", &log]].concat();
        c.texto(
            c.solicitar_con_consulta(
                &ruta,
                &[("startLine", "0"), ("endLine", &MAX_LINEAS.to_string())],
            )?,
            false,
        )
        .await?
    } else if let Some((job, _)) = tarea.log_github {
        let job = job.to_string();
        let ruta = [
            github_repo(r).as_slice(),
            &["actions", "jobs", &job, "logs"],
        ]
        .concat();
        let completo = c.texto(c.solicitar(Method::GET, &ruta)?, true).await?;
        lineas_github(&completo, tarea)
    } else {
        return Err(error("La tarea todavía no tiene log."));
    };
    let mut lineas = salida.lines();
    let texto = lineas
        .by_ref()
        .take(MAX_LINEAS)
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Log {
        texto,
        truncado: lineas.next().is_some(),
    })
}

fn buscar_tarea<'a>(detalle: &'a Detalle, id: &str) -> Resultado<&'a Nodo> {
    detalle
        .nodos
        .iter()
        .find(|n| n.id == id && n.tiene_log)
        .ok_or_else(|| error("La tarea seleccionada no tiene un log disponible."))
}

fn marca_tiempo(s: &str) -> Option<(&str, u32)> {
    let valor = s.strip_suffix('Z')?;
    let base = valor.get(..19)?;
    let fraccion = valor.get(19..)?;
    let ns = if fraccion.is_empty() {
        0
    } else {
        let f = fraccion.strip_prefix('.')?;
        if f.len() > 9 || f.is_empty() {
            return None;
        }
        f.parse::<u32>().ok()? * 10_u32.pow(9 - f.len() as u32)
    };
    Some((base, ns))
}

fn lineas_github(log: &str, tarea: &Nodo) -> String {
    let inicio = tarea.inicio.as_deref().and_then(marca_tiempo);
    let fin = tarea.fin.as_deref().and_then(marca_tiempo);
    log.lines()
        .filter(|linea| {
            let t = linea.split_ascii_whitespace().next().and_then(marca_tiempo);
            match (inicio, t) {
                (Some(inicio), Some(t)) => {
                    t >= inicio
                        && fin.is_none_or(|fin| {
                            // Actions redondea la hora de fin de los pasos a segundos.
                            if fin.1 == 0 { t.0 <= fin.0 } else { t <= fin }
                        })
                }
                _ => false,
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub async fn url_ejecucion(c: &Cliente, r: &Remoto, id: u64, nodo: Option<&str>) -> Resultado<Url> {
    let id_str = id.to_string();
    let mut url = match c.tipo {
        Tipo::Azure => web(c.tipo, &[&r.organizacion, &r.proyecto, "_build", "results"])?,
        Tipo::Github => web(
            c.tipo,
            &[&r.organizacion, &r.repositorio, "actions", "runs", &id_str],
        )?,
    };
    if c.tipo == Tipo::Azure {
        url.query_pairs_mut().append_pair("buildId", &id_str);
    }
    let Some(nodo) = nodo else {
        obtener_ejecucion(c, r, id).await?;
        return Ok(url);
    };
    let detalle = detalle(c, r, id).await?;
    let tarea = buscar_tarea(&detalle, nodo)?;
    if let Some((job, paso)) = tarea.log_github {
        url = web(
            c.tipo,
            &[
                &r.organizacion,
                &r.repositorio,
                "actions",
                "runs",
                &id_str,
                "job",
                &job.to_string(),
            ],
        )?;
        url.set_fragment(Some(&format!("step:{paso}:1")));
    } else {
        let mut padre = tarea.padre.as_deref();
        for _ in 0..detalle.nodos.len() {
            let Some(n) = detalle.nodos.iter().find(|n| Some(n.id.as_str()) == padre) else {
                break;
            };
            if n.tipo == "Trabajo" {
                url.query_pairs_mut().append_pair("j", &n.id);
                break;
            }
            padre = n.padre.as_deref();
        }
        url.query_pairs_mut()
            .append_pair("view", "logs")
            .append_pair("t", &tarea.id);
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::proveedor::pruebas_http::{Respuesta, servidor};
    use serde_json::json;

    fn remoto() -> Remoto {
        Remoto {
            organizacion: "org".into(),
            proyecto: "proyecto".into(),
            repositorio: "repo".into(),
        }
    }

    #[test]
    fn azure_filtra_por_repo_rama_y_commit() {
        let (c, hilo) = servidor(
            Tipo::Azure,
            vec![
                Respuesta::json(json!({"id": "repo-id"})),
                Respuesta::json(json!({"value": [
                    {"id": 13, "status": "completed", "result": "failed", "sourceVersion": "aaaa", "sourceBranch": "refs/heads/develop"},
                    {"id": 14, "sourceVersion": "bbbb"}
                ]})),
            ],
        );
        let datos = crate::tauri::async_runtime::block_on(listar(
            &c,
            &remoto(),
            &Filtros {
                rama: Some("develop".into()),
                commit: Some("aaaa".into()),
            },
        ))
        .unwrap();
        assert_eq!(datos.ejecuciones.len(), 1);
        assert!(matches!(datos.ejecuciones[0].estado, Estado::Fallida));
        assert_eq!(datos.ejecuciones[0].rama, "develop");
        let peticiones = hilo.join().unwrap();
        assert!(peticiones[1].linea.contains("repositoryId=repo-id"));
        assert!(
            peticiones[1]
                .linea
                .contains("branchName=refs%2Fheads%2Fdevelop")
        );
    }

    #[test]
    fn github_muestra_el_log_del_paso_y_abre_su_ancla() {
        let ejecucion =
            Respuesta::json(json!({ "id": 17, "status": "completed", "conclusion": "failure" }));
        let jobs = Respuesta::json(json!({ "jobs": [{
            "id": 20, "name": "Build", "steps": [{
                "number": 2, "name": "Pruebas", "conclusion": "failure",
                "started_at": "2026-01-01T12:00:01Z", "completed_at": "2026-01-01T12:00:02Z"
            }]
        }]}));
        let (c, hilo) = servidor(
            Tipo::Github,
            vec![
                ejecucion,
                jobs,
                Respuesta::texto(
                    "2026-01-01T12:00:00.1Z preparando\n2026-01-01T12:00:01.1Z error de prueba\n2026-01-01T12:00:03Z limpiando",
                ),
                Respuesta::json(json!({"id":17})),
                Respuesta::json(
                    json!({"jobs":[{"id":20,"steps":[{"number":2,"started_at":"2026-01-01T12:00:01Z"}]}]}),
                ),
            ],
        );
        crate::tauri::async_runtime::block_on(async {
            let log = log(&c, &remoto(), 17, "20:2").await.unwrap();
            assert_eq!(log.texto, "2026-01-01T12:00:01.1Z error de prueba");
            let url = url_ejecucion(&c, &remoto(), 17, Some("20:2"))
                .await
                .unwrap();
            assert_eq!(
                url.as_str(),
                "https://github.com/org/repo/actions/runs/17/job/20#step:2:1"
            );
        });
        let peticiones = hilo.join().unwrap();
        assert!(
            peticiones[2]
                .linea
                .starts_with("GET /repos/org/repo/actions/jobs/20/logs ")
        );
    }
}
