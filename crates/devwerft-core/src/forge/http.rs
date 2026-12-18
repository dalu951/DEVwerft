use std::time::Duration;

use super::error::ForgeError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Patch,
    Put,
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
    pub body: String,
}

pub trait HttpClient {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError>;
}

/// Echter HTTP-Client (rustls mit den Zertifikaten des Betriebssystems, damit
/// auch selbst gehostete Dienste mit eigener CA funktionieren; 30 s Timeout). HTTP-Fehlerstatus werden nicht
/// als Fehler behandelt, damit der Adapter sie auswerten kann.
pub struct UreqClient {
    agent: ureq::Agent,
}

impl Default for UreqClient {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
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

impl HttpClient for UreqClient {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        let result = match request.method {
            Method::Get => {
                let mut call = self.agent.get(&request.url);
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
        let mut response = result.map_err(|err| ForgeError::Network(err.to_string()))?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|err| ForgeError::Network(err.to_string()))?;
        Ok(HttpResponse { status, body })
    }
}
