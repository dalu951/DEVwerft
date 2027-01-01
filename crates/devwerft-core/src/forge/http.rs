use std::time::Duration;

use super::error::ForgeError;

/// Große Dateien dauern über eine langsame Leitung länger als eine Abfrage.
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Patch,
    Put,
    Delete,
}

#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

/// Der Authorization-Header wird nie ausgegeben.
impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl HttpResponse {
    pub fn new(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Wert eines Headers, Groß- und Kleinschreibung egal.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub trait HttpClient {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError>;

    /// Überträgt eine Datei als Inhalt einer PUT-Anfrage (`body` bleibt ungenutzt).
    fn upload(&self, request: HttpRequest, _content: &[u8]) -> Result<HttpResponse, ForgeError> {
        let _ = request;
        Err(ForgeError::Unsupported("Dateien hochladen"))
    }
}

/// npm liefert zu großen Paketen fast 40 MB, mehr als die Vorgabe von ureq.
const MAX_BODY: u64 = 256 * 1024 * 1024;

/// Echter HTTP-Client (rustls mit den Zertifikaten des Betriebssystems, damit
/// auch selbst gehostete Dienste mit eigener CA funktionieren; 30 s Timeout). HTTP-Fehlerstatus werden nicht
/// als Fehler behandelt, damit der Adapter sie auswerten kann.
pub struct UreqClient {
    agent: ureq::Agent,
}

impl UreqClient {
    /// Wie [`Default`], folgt aber keinen Weiterleitungen, damit Zugangsdaten
    /// (etwa `Authorization` oder `x-api-key`) nie an andere Ziele gehen.
    pub fn no_redirects() -> Self {
        Self::build(0)
    }

    fn build(max_redirects: u32) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .max_redirects(max_redirects)
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build();
        Self {
            agent: config.into(),
        }
    }
}

impl Default for UreqClient {
    fn default() -> Self {
        Self::build(10)
    }
}

impl HttpClient for UreqClient {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        let result = match request.method {
            Method::Get | Method::Delete => {
                let mut call = match request.method {
                    Method::Delete => self.agent.delete(&request.url),
                    _ => self.agent.get(&request.url),
                };
                for (key, value) in &request.headers {
                    call = call.header(key, value);
                }
                call.call()
            }
            Method::Post | Method::Patch | Method::Put => {
                let mut call = match request.method {
                    Method::Patch => self.agent.patch(&request.url),
                    Method::Put => self.agent.put(&request.url),
                    _ => self.agent.post(&request.url),
                };
                for (key, value) in &request.headers {
                    call = call.header(key, value);
                }
                call.send(request.body.unwrap_or_default())
            }
        };
        read(result)
    }

    fn upload(&self, request: HttpRequest, content: &[u8]) -> Result<HttpResponse, ForgeError> {
        let mut call = self
            .agent
            .put(&request.url)
            .config()
            .timeout_global(Some(UPLOAD_TIMEOUT))
            .build();
        for (key, value) in &request.headers {
            call = call.header(key, value);
        }
        read(call.send(content))
    }
}

fn read(
    result: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<HttpResponse, ForgeError> {
    let network = |err: ureq::Error| ForgeError::Network(err.to_string());
    let mut response = result.map_err(network)?;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(key, value)| Some((key.to_string(), value.to_str().ok()?.to_string())))
        .collect();
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_string()
        .map_err(network)?;
    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}
