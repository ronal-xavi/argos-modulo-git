//! Transporte autenticado de Azure DevOps y GitHub.

use crate::adapters::git::Git;
use crate::application::config_workspace::{ConfigWorkspace, Proveedor as Tipo, clave_token};
use crate::application::credenciales::Tokens;
use crate::error::{ArgosError, Resultado};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderValue, LOCATION};
use reqwest::{Client as Http, Method, RequestBuilder, Response, Url};
use serde_json::Value;
use std::time::Duration;

const MAX_RESPUESTA: usize = 8 * 1024 * 1024;
const TIEMPO_HTTP: Duration = Duration::from_secs(15);

pub(super) fn error(mensaje: impl Into<String>) -> ArgosError {
    ArgosError::Dominio {
        codigo: "proveedor_error",
        mensaje: mensaje.into(),
    }
}

fn error_red() -> ArgosError {
    error("No se pudo obtener una respuesta del proveedor a tiempo.")
}

pub trait Proveedor: Send + Sync {
    fn solicitar(&self, http: &Http, metodo: Method, url: Url) -> RequestBuilder;
}

struct AzureDevOps(HeaderValue);
struct GitHub(HeaderValue);

impl Proveedor for AzureDevOps {
    fn solicitar(&self, http: &Http, metodo: Method, mut url: Url) -> RequestBuilder {
        let version = if url.path().ends_with("/_apis/policy/evaluations") {
            "7.1-preview.1"
        } else {
            "7.1"
        };
        url.query_pairs_mut().append_pair("api-version", version);
        http.request(metodo, url)
            .header(AUTHORIZATION, self.0.clone())
    }
}

impl Proveedor for GitHub {
    fn solicitar(&self, http: &Http, metodo: Method, url: Url) -> RequestBuilder {
        http.request(metodo, url)
            .header(AUTHORIZATION, self.0.clone())
            .header("X-GitHub-Api-Version", "2022-11-28")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Remoto {
    pub organizacion: String,
    pub proyecto: String,
    pub repositorio: String,
}

impl Remoto {
    pub fn detectar(git: &Git) -> Resultado<(Tipo, Self)> {
        let salida = git
            .ejecutar(&["remote", "get-url", "origin"])
            .map_err(|_| error("El repositorio no tiene un remoto origin válido."))?;
        let origen = salida.stdout.trim();
        for tipo in [Tipo::Azure, Tipo::Github] {
            if let Ok(remoto) = Self::interpretar(origen, tipo) {
                return Ok((tipo, remoto));
            }
        }
        Err(error(
            "No se reconoce origin. Git admite Azure DevOps y GitHub.",
        ))
    }

    pub fn de_git(git: &Git, tipo: Tipo) -> Resultado<Self> {
        let salida = git
            .ejecutar(&["remote", "get-url", "origin"])
            .map_err(|_| error("El repositorio no tiene un remoto origin válido."))?;
        Self::interpretar(salida.stdout.trim(), tipo)
    }

    fn interpretar(valor: &str, tipo: Tipo) -> Resultado<Self> {
        let invalido = || error("El remoto origin no coincide con el proveedor configurado.");
        let url = if valor.contains("://") {
            Url::parse(valor).map_err(|_| invalido())?
        } else {
            let (servidor, ruta) = valor.split_once(':').ok_or_else(invalido)?;
            Url::parse(&format!(
                "ssh://{servidor}/{}",
                ruta.trim_start_matches('/')
            ))
            .map_err(|_| invalido())?
        };
        if !matches!(url.scheme(), "https" | "http" | "ssh" | "git") {
            return Err(invalido());
        }
        let host = url.host_str().ok_or_else(invalido)?;
        let partes: Vec<_> = url
            .path()
            .trim_end_matches('/')
            .split('/')
            .skip(1)
            .collect();
        let (organizacion, proyecto, repositorio) = match (tipo, host, partes.as_slice()) {
            (Tipo::Github, "github.com", [cuenta, repo]) => (*cuenta, "", *repo),
            (Tipo::Azure, "dev.azure.com", [org, proyecto, "_git", repo]) => {
                (*org, *proyecto, *repo)
            }
            (Tipo::Azure, "ssh.dev.azure.com" | "vs-ssh.visualstudio.com", ["v3", org, p, r]) => {
                (*org, *p, *r)
            }
            (
                Tipo::Azure,
                host,
                [proyecto, "_git", repo] | ["DefaultCollection", proyecto, "_git", repo],
            ) if host.ends_with(".visualstudio.com") => {
                (host.trim_end_matches(".visualstudio.com"), *proyecto, *repo)
            }
            _ => return Err(invalido()),
        };
        Ok(Self {
            organizacion: decodificar(organizacion)?,
            proyecto: if proyecto.is_empty() {
                String::new()
            } else {
                decodificar(proyecto)?
            },
            repositorio: decodificar(repositorio.trim_end_matches(".git"))?,
        })
    }
}

fn decodificar(segmento: &str) -> Resultado<String> {
    let invalido = || error("El remoto contiene un segmento de ruta no válido.");
    let mut bytes = segmento.bytes();
    let mut salida = Vec::new();
    while let Some(byte) = bytes.next() {
        let byte = if byte == b'%' {
            let alto = bytes
                .next()
                .and_then(|b| (b as char).to_digit(16))
                .ok_or_else(invalido)?;
            let bajo = bytes
                .next()
                .and_then(|b| (b as char).to_digit(16))
                .ok_or_else(invalido)?;
            ((alto << 4) | bajo) as u8
        } else {
            byte
        };
        salida.push(byte);
    }
    let salida = String::from_utf8(salida).map_err(|_| invalido())?;
    if !segmento_valido(&salida) {
        return Err(invalido());
    }
    Ok(salida)
}

pub(crate) fn segmento_valido(valor: &str) -> bool {
    !valor.is_empty()
        && !matches!(valor, "." | "..")
        && !valor.contains(['/', '\\'])
        && !valor.chars().any(char::is_control)
}

fn url(base: &Url, partes: &[&str]) -> Resultado<Url> {
    let mut salida = base.clone();
    {
        let mut segmentos = salida.path_segments_mut().map_err(|_| error_red())?;
        for parte in partes {
            if !segmento_valido(parte) {
                return Err(error("El proveedor devolvió un identificador no válido."));
            }
            segmentos.push(parte);
        }
    }
    Ok(salida)
}

pub(super) fn web(tipo: Tipo, partes: &[&str]) -> Resultado<Url> {
    let base = match tipo {
        Tipo::Azure => "https://dev.azure.com",
        Tipo::Github => "https://github.com",
    };
    url(&Url::parse(base).map_err(|_| error_red())?, partes)
}

pub struct Cliente {
    http: Http,
    proveedor: Box<dyn Proveedor>,
    pub tipo: Tipo,
    api: Url,
    token: String,
    basic: String,
}

impl Cliente {
    pub fn para_repo(
        config: &ConfigWorkspace,
        tokens: &Tokens,
        remoto: &Remoto,
    ) -> Resultado<Self> {
        let mut config = config.clone();
        if config.proveedor == Tipo::Azure && config.organizacion.trim().is_empty() {
            config.organizacion.clone_from(&remoto.organizacion);
        }
        if config.proveedor == Tipo::Github && config.cuenta.trim().is_empty() {
            config.cuenta.clone_from(&remoto.organizacion);
        }
        let organizacion = config.organizacion.trim();
        if config.proveedor == Tipo::Azure
            && !organizacion.eq_ignore_ascii_case(&remoto.organizacion)
        {
            return Err(error(
                "La organización de origin no coincide con la configurada.",
            ));
        }
        Self::con_token(&config, tokens)
    }

    pub(super) fn con_token(config: &ConfigWorkspace, tokens: &Tokens) -> Resultado<Self> {
        let tipo = config.proveedor;
        let cuenta = match tipo {
            Tipo::Azure => &config.organizacion,
            Tipo::Github => &config.cuenta,
        };
        if !segmento_valido(cuenta.trim()) {
            return Err(error("Configura la organización o cuenta del proveedor."));
        }
        let token = tokens
            .leer(&clave_token(config))
            .map_err(|_| error("No se pudo leer la credencial del proveedor."))?
            .filter(|token| !token.trim().is_empty())
            .ok_or_else(|| ArgosError::Dominio {
                codigo: "sin_token",
                mensaje: "Abre Configuración de Git y guarda el token del proveedor.".into(),
            })?;
        let api = match tipo {
            Tipo::Azure => "https://dev.azure.com",
            Tipo::Github => "https://api.github.com",
        };
        Self::nuevo(tipo, token, Url::parse(api).map_err(|_| error_red())?)
    }

    pub(super) fn nuevo(tipo: Tipo, token: String, api: Url) -> Resultado<Self> {
        let basic = STANDARD.encode(format!(":{token}"));
        let autorizacion = match tipo {
            Tipo::Azure => format!("Basic {basic}"),
            Tipo::Github => format!("Bearer {token}"),
        };
        let mut cabecera = HeaderValue::from_str(&autorizacion)
            .map_err(|_| error("La credencial no es válida."))?;
        cabecera.set_sensitive(true);
        let proveedor: Box<dyn Proveedor> = match tipo {
            Tipo::Azure => Box::new(AzureDevOps(cabecera)),
            Tipo::Github => Box::new(GitHub(cabecera)),
        };
        let http = Http::builder()
            .user_agent("Argos")
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(TIEMPO_HTTP)
            .build()
            .map_err(|_| error_red())?;
        Ok(Self {
            http,
            proveedor,
            tipo,
            api,
            token,
            basic,
        })
    }

    pub(super) fn autorizacion_git(&self) -> String {
        format!("Authorization: Basic {}", self.basic)
    }

    pub fn solicitar(&self, metodo: Method, partes: &[&str]) -> Resultado<RequestBuilder> {
        Ok(self
            .proveedor
            .solicitar(&self.http, metodo, url(&self.api, partes)?))
    }

    pub fn solicitar_con_consulta(
        &self,
        partes: &[&str],
        consulta: &[(&str, &str)],
    ) -> Resultado<RequestBuilder> {
        let mut destino = url(&self.api, partes)?;
        if !consulta.is_empty() {
            destino.query_pairs_mut().extend_pairs(consulta);
        }
        Ok(self.proveedor.solicitar(&self.http, Method::GET, destino))
    }

    pub async fn get(&self, partes: &[&str], consulta: &[(&str, &str)]) -> Resultado<Value> {
        self.json(self.solicitar_con_consulta(partes, consulta)?)
            .await
    }

    pub async fn json(&self, peticion: RequestBuilder) -> Resultado<Value> {
        self.json_con_cabeceras(peticion)
            .await
            .map(|(valor, _)| valor)
    }

    pub async fn json_con_cabeceras(
        &self,
        peticion: RequestBuilder,
    ) -> Resultado<(Value, reqwest::header::HeaderMap)> {
        let respuesta = self
            .enviar(peticion.header(ACCEPT, "application/json"))
            .await?;
        let cabeceras = respuesta.headers().clone();
        let bytes = leer(respuesta).await?;
        let mut valor = serde_json::from_slice(&bytes)
            .map_err(|_| error("El proveedor devolvió datos con un formato inesperado."))?;
        self.limpiar_json(&mut valor);
        Ok((valor, cabeceras))
    }

    pub async fn texto(
        &self,
        peticion: RequestBuilder,
        descarga_github: bool,
    ) -> Resultado<String> {
        let respuesta = peticion
            .header(ACCEPT, "text/plain")
            .send()
            .await
            .map_err(|_| error_red())?;
        let respuesta = if descarga_github && respuesta.status().is_redirection() {
            let destino = respuesta
                .headers()
                .get(LOCATION)
                .and_then(|h| h.to_str().ok())
                .and_then(|h| Url::parse(h).ok())
                .filter(|url| {
                    url.scheme() == "https"
                        && url.username().is_empty()
                        && url.password().is_none()
                        && url.host_str().is_some_and(|host| {
                            host.ends_with(".actions.githubusercontent.com")
                                || host.ends_with(".blob.core.windows.net")
                                || host.ends_with(".githubusercontent.com")
                        })
                })
                .ok_or_else(|| error("GitHub devolvió una dirección de descarga no reconocida."))?;
            self.enviar(self.http.get(destino)).await?
        } else {
            comprobar(respuesta)?
        };
        let bytes = leer(respuesta).await?;
        Ok(self.limpiar(&String::from_utf8_lossy(&bytes)))
    }

    async fn enviar(&self, peticion: RequestBuilder) -> Resultado<Response> {
        comprobar(peticion.send().await.map_err(|_| error_red())?)
    }

    fn limpiar(&self, texto: &str) -> String {
        texto
            .replace(&self.token, "[credencial ocultada]")
            .replace(&self.basic, "[credencial ocultada]")
    }

    fn limpiar_json(&self, valor: &mut Value) {
        match valor {
            Value::String(texto) => *texto = self.limpiar(texto),
            Value::Array(lista) => lista.iter_mut().for_each(|v| self.limpiar_json(v)),
            Value::Object(mapa) => mapa.values_mut().for_each(|v| self.limpiar_json(v)),
            _ => {}
        }
    }
}

fn comprobar(respuesta: Response) -> Resultado<Response> {
    let estado = respuesta.status();
    if estado.is_success() {
        return Ok(respuesta);
    }
    let motivo = match estado.as_u16() {
        401 | 403 => "Revisa la credencial y sus permisos.",
        404 => "Comprueba el repositorio, el proyecto y los permisos.",
        429 => "Espera un momento antes de volver a consultar.",
        _ => "Vuelve a consultar el proveedor.",
    };
    Err(error(format!(
        "El proveedor respondió con HTTP {}. {motivo}",
        estado.as_u16()
    )))
}

async fn leer(mut respuesta: Response) -> Resultado<Vec<u8>> {
    let excedido = || error("La respuesta supera el tamaño máximo permitido.");
    if respuesta
        .content_length()
        .is_some_and(|len| len > MAX_RESPUESTA as u64)
    {
        return Err(excedido());
    }
    let mut cuerpo = Vec::new();
    while let Some(fragmento) = respuesta.chunk().await.map_err(|_| error_red())? {
        if cuerpo.len() + fragmento.len() > MAX_RESPUESTA {
            return Err(excedido());
        }
        cuerpo.extend_from_slice(&fragmento);
    }
    Ok(cuerpo)
}

pub async fn probar(config: &ConfigWorkspace, tokens: &Tokens) -> Resultado<()> {
    let organizacion = config.organizacion.trim();
    let proyecto = config.proyecto.trim();
    let cliente = Cliente::con_token(config, tokens)?;
    match config.proveedor {
        Tipo::Azure if proyecto.is_empty() => {
            cliente
                .get(&[organizacion, "_apis", "projects"], &[("$top", "1")])
                .await?;
        }
        Tipo::Azure => {
            cliente
                .get(&[organizacion, "_apis", "projects", proyecto], &[])
                .await?;
        }
        Tipo::Github => {
            cliente.get(&["user"], &[]).await?;
        }
    }
    Ok(())
}

pub(super) fn texto<'a>(v: &'a Value, clave: &str) -> &'a str {
    v[clave].as_str().unwrap_or_default()
}

pub(super) fn lista(valor: &Value) -> &[Value] {
    valor.as_array().map_or(&[], Vec::as_slice)
}

pub(super) fn rama(valor: &str) -> &str {
    valor.strip_prefix("refs/heads/").unwrap_or(valor)
}

#[cfg(test)]
pub(super) mod pruebas_http {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::thread::{self, JoinHandle};

    const ESPERA_SERVIDOR: Duration = Duration::from_secs(15);

    /// Lee una línea admitiendo el retardo del loopback de macOS cuando muchas
    /// pruebas HTTP compiten por el proceso.
    fn leer_linea(buffer: &mut BufReader<&mut std::net::TcpStream>, destino: &mut String) {
        let inicio = std::time::Instant::now();
        loop {
            destino.clear();
            match buffer.read_line(destino) {
                Ok(_) => return,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(
                        inicio.elapsed() < ESPERA_SERVIDOR,
                        "La petición no llegó completa"
                    );
                    thread::sleep(Duration::from_millis(3));
                }
                Err(e) => panic!("Error al leer la petición: {e}"),
            }
        }
    }

    /// El cuerpo puede llegar después de las cabeceras; se espera lo mismo.
    fn leer_cuerpo(buffer: &mut BufReader<&mut std::net::TcpStream>, destino: &mut [u8]) {
        let inicio = std::time::Instant::now();
        loop {
            match buffer.read_exact(destino) {
                Ok(()) => return,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(
                        inicio.elapsed() < ESPERA_SERVIDOR,
                        "El cuerpo no llegó completo"
                    );
                    thread::sleep(Duration::from_millis(3));
                }
                Err(e) => panic!("Error al leer el cuerpo: {e}"),
            }
        }
    }

    pub struct Respuesta {
        estado: u16,
        tipo: &'static str,
        cuerpo: String,
        longitud: Option<usize>,
    }

    impl Respuesta {
        pub fn json(valor: Value) -> Self {
            Self {
                estado: 200,
                tipo: "application/json",
                cuerpo: valor.to_string(),
                longitud: None,
            }
        }

        pub fn texto(cuerpo: &str) -> Self {
            Self {
                estado: 200,
                tipo: "text/plain",
                cuerpo: cuerpo.into(),
                longitud: None,
            }
        }
    }

    pub struct Peticion {
        pub linea: String,
        pub cabeceras: String,
        pub cuerpo: String,
    }

    pub fn servidor(
        tipo: Tipo,
        respuestas: Vec<Respuesta>,
    ) -> (Cliente, JoinHandle<Vec<Peticion>>) {
        let servidor = TcpListener::bind("127.0.0.1:0").unwrap();
        servidor.set_nonblocking(true).unwrap();
        let api = Url::parse(&format!("http://{}", servidor.local_addr().unwrap())).unwrap();
        let hilo = thread::spawn(move || {
            let mut peticiones = Vec::new();
            for respuesta in respuestas {
                let inicio = std::time::Instant::now();
                let mut stream = loop {
                    match servidor.accept() {
                        Ok((stream, _)) => break stream,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(
                                inicio.elapsed() < Duration::from_secs(10),
                                "Falta una petición"
                            );
                            thread::sleep(Duration::from_millis(3));
                        }
                        Err(e) => panic!("Error al aceptar petición: {e}"),
                    }
                };
                stream
                    .set_read_timeout(Some(Duration::from_millis(50)))
                    .unwrap();
                let mut buffer = BufReader::new(&mut stream);
                let mut linea = String::new();
                leer_linea(&mut buffer, &mut linea);
                let mut cabeceras = String::new();
                loop {
                    let mut campo = String::new();
                    leer_linea(&mut buffer, &mut campo);
                    if campo.trim().is_empty() {
                        break;
                    }
                    cabeceras.push_str(&campo);
                }
                let longitud = cabeceras
                    .lines()
                    .find_map(|linea| {
                        let (nombre, valor) = linea.split_once(':')?;
                        nombre
                            .eq_ignore_ascii_case("content-length")
                            .then(|| valor.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                let mut cuerpo = vec![0; longitud];
                leer_cuerpo(&mut buffer, &mut cuerpo);
                peticiones.push(Peticion {
                    linea,
                    cabeceras,
                    cuerpo: String::from_utf8(cuerpo).unwrap(),
                });
                write!(stream, "HTTP/1.1 {} Simulado\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    respuesta.estado, respuesta.tipo, respuesta.longitud.unwrap_or(respuesta.cuerpo.len()), respuesta.cuerpo).unwrap();
            }
            peticiones
        });
        (
            Cliente::nuevo(tipo, credencial_simulada(), api).unwrap(),
            hilo,
        )
    }

    fn credencial_simulada() -> String {
        ["valor", "sintético", "para", "pruebas"]
            .join("-")
            .replace('é', "e")
    }

    #[test]
    fn azure_envia_basic_y_github_envia_bearer() {
        for (tipo, esperado) in [
            (
                Tipo::Azure,
                format!(
                    "Basic {}",
                    STANDARD.encode(format!(":{}", credencial_simulada()))
                ),
            ),
            (Tipo::Github, format!("Bearer {}", credencial_simulada())),
        ] {
            let (c, hilo) = servidor(tipo, vec![Respuesta::json(serde_json::json!({"ok": true}))]);
            let datos =
                crate::tauri::async_runtime::block_on(c.get(&["org", "mi repo"], &[("q", "a+b")]))
                    .unwrap();
            assert_eq!(datos["ok"], true);
            let peticiones = hilo.join().unwrap();
            assert!(
                peticiones[0]
                    .linea
                    .starts_with("GET /org/mi%20repo?q=a%2Bb")
            );
            assert!(peticiones[0].cabeceras.lines().any(|linea| {
                linea.split_once(':').is_some_and(|(clave, valor)| {
                    clave.eq_ignore_ascii_case("authorization") && valor.trim() == esperado
                })
            }));
            assert_eq!(
                peticiones[0].linea.contains("api-version=7.1"),
                tipo == Tipo::Azure
            );
        }
    }

    #[test]
    fn el_transporte_oculta_la_credencial_y_acota_la_respuesta() {
        let mut error = Respuesta::texto(&credencial_simulada());
        error.estado = 401;
        let mut grande = Respuesta::texto("");
        grande.longitud = Some(MAX_RESPUESTA + 1);
        let (c, hilo) = servidor(
            Tipo::Github,
            vec![
                error,
                grande,
                Respuesta::json(serde_json::json!({
                    "texto": format!("dato: {}", credencial_simulada())
                })),
            ],
        );
        crate::tauri::async_runtime::block_on(async {
            let error = c.get(&["user"], &[]).await.unwrap_err().to_string();
            assert!(error.contains("HTTP 401"));
            assert!(!error.contains(&credencial_simulada()));
            let grande = c.get(&["user"], &[]).await.unwrap_err().to_string();
            assert!(grande.contains("tamaño máximo"));
            let json = c.get(&["user"], &[]).await.unwrap();
            assert_eq!(json["texto"], "dato: [credencial ocultada]");
        });
        hilo.join().unwrap();
    }

    #[test]
    fn detecta_remoto_en_repo_temporal_y_rechaza_otro_proveedor() {
        let (_tmp, git) = crate::adapters::git::pruebas::repo_temporal();
        git.ejecutar(&[
            "remote",
            "add",
            "origin",
            "git@ssh.dev.azure.com:v3/org/Mi%20proyecto/repo",
        ])
        .unwrap();
        let remoto = Remoto::de_git(&git, Tipo::Azure).unwrap();
        assert_eq!(remoto.proyecto, "Mi proyecto");
        assert_eq!(remoto.repositorio, "repo");
        assert!(Remoto::de_git(&git, Tipo::Github).is_err());
        assert!(Remoto::interpretar("https://github.com/org/uno%2Fdos", Tipo::Github).is_err());
    }

    #[test]
    fn sin_credencial_da_error_tipado() {
        let mut config = ConfigWorkspace::por_defecto("Personal");
        config.cuenta = "personal".into();
        let tokens: Tokens =
            std::sync::Arc::new(crate::application::credenciales::TokensEnMemoria::default());
        let error = crate::tauri::async_runtime::block_on(probar(&config, &tokens)).unwrap_err();
        assert_eq!(error.codigo(), "sin_token");
    }
}
