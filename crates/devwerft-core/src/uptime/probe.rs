//! Sieht im Netz nach. Alles nur lesend.

use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme};
use x509_cert::der::Decode;

use super::domain::{Registration, registration};
use super::faults::{Fault, parse_faults};
use super::reports::{Report, parse_reports};
use super::{Answer, Certificate};
use crate::forge::UreqClient;
use crate::publish::title;
use crate::url::{is_local_host, is_loopback_host, url_host_strict};

const PAGE_LIMIT: Duration = Duration::from_secs(20);
const TLS_LIMIT: Duration = Duration::from_secs(10);
/// Der Titel steht am Anfang. Mehr lädt der Wächter nicht.
const MAX_PAGE: u64 = 1024 * 1024;
const AGENT: &str = concat!("DEVwerft/", env!("CARGO_PKG_VERSION"));

/// Ob sich der Name einer Adresse auflösen lässt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Naming {
    /// Er führt irgendwohin, oder das lässt sich hier nicht beurteilen.
    Known,
    /// Andere Namen gehen, dieser nicht.
    Unknown,
    /// Gar kein Name geht: Dieser Rechner hat kein Netz.
    Nothing,
}

/// Dieser Name ist für Beispiele reserviert und immer eingetragen.
const ALWAYS_THERE: &str = "example.com";

/// Was der Wächter sehen kann. Austauschbar für Tests.
pub trait Eyes {
    /// Hat dieser Rechner überhaupt ein Netz?
    fn connected(&self, url: &str) -> bool;
    fn page(&self, url: &str, title: Option<&str>) -> Answer;
    fn naming(&self, url: &str) -> Naming;
    /// `None`, wenn es sich nicht lesen ließ.
    fn certificate(&self, url: &str) -> Option<Certificate>;
    fn domain(&self, url: &str) -> Option<Registration>;
    /// `None`, wenn das Produkt keine Liste herausgibt.
    fn faults(&self, url: &str, key: &str) -> Option<Vec<Fault>>;
    /// Was Menschen im Produkt melden. `None` wie bei den Fehlern.
    fn reports(&self, url: &str, key: &str) -> Option<Vec<Report>>;
}

/// Beurteilt den Namen einer Adresse. `resolves` fragt nach einem Namen.
fn naming(host: &str, proxied: bool, resolves: impl Fn(&str) -> bool) -> Naming {
    let plain = is_local_host(host) || host.parse::<std::net::IpAddr>().is_ok();
    // Hinter einem Proxy löst dieser Rechner womöglich nie selbst auf.
    if host.is_empty() || plain || proxied || resolves(host) {
        Naming::Known
    } else if resolves(ALWAYS_THERE) {
        Naming::Unknown
    } else {
        Naming::Nothing
    }
}

/// Hostname einer Adresse, wie der Mensch ihn kennt.
pub fn host(url: &str) -> String {
    url_host_strict(url).unwrap_or_default()
}

pub struct Web {
    agent: ureq::Agent,
}

impl Default for Web {
    fn default() -> Self {
        Self {
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(PAGE_LIMIT))
                .http_status_as_error(false)
                .user_agent(AGENT)
                .tls_config(
                    ureq::tls::TlsConfig::builder()
                        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                        .build(),
                )
                .build()
                .into(),
        }
    }
}

/// Lag es am Zertifikat? Der Grund steckt je nach Stelle in einem anderen Fehler.
fn untrusted(err: &ureq::Error) -> bool {
    let rejected = |e: &rustls::Error| matches!(e, rustls::Error::InvalidCertificate(_));
    match err {
        ureq::Error::Rustls(e) => rejected(e),
        ureq::Error::Io(e) => e
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<rustls::Error>())
            .is_some_and(rejected),
        _ => false,
    }
}

fn root(url: &str) -> String {
    format!("{}/", url.trim_end_matches('/'))
}

impl Eyes for Web {
    fn connected(&self, url: &str) -> bool {
        // `connect` schickt bei UDP nichts, es sucht nur einen Weg. Die Ziele sind
        // für Beispiele reserviert.
        let way = |from: &str, to: &str| UdpSocket::bind(from).is_ok_and(|s| s.connect(to).is_ok());
        is_loopback_host(&host(url))
            || way("0.0.0.0:0", "192.0.2.1:9")
            || way("[::]:0", "[2001:db8::1]:9")
    }

    fn page(&self, url: &str, expected: Option<&str>) -> Answer {
        let sent = self
            .agent
            .get(root(url))
            .header("Cache-Control", "no-cache")
            .call();
        let mut response = match sent {
            Ok(response) => response,
            Err(err) if untrusted(&err) => return Answer::Untrusted,
            Err(_) => return Answer::Silent,
        };
        let code = response.status().as_u16();
        if !(200..300).contains(&code) {
            return Answer::Status { code };
        }
        let Some(expected) = expected else {
            return Answer::Fine;
        };
        use std::io::Read;
        let mut start = Vec::new();
        let read = response
            .body_mut()
            .as_reader()
            .take(MAX_PAGE)
            .read_to_end(&mut start);
        if read.is_err() {
            return Answer::Silent;
        }
        if title(&String::from_utf8_lossy(&start)) == Some(expected) {
            Answer::Fine
        } else {
            Answer::Elsewhere
        }
    }

    fn naming(&self, url: &str) -> Naming {
        naming(&host(url), self.agent.config().proxy().is_some(), |name| {
            (name, 443)
                .to_socket_addrs()
                .is_ok_and(|mut a| a.next().is_some())
        })
    }

    fn certificate(&self, url: &str) -> Option<Certificate> {
        read_certificate(url)
    }

    fn domain(&self, url: &str) -> Option<Registration> {
        registration(&UreqClient::default(), &host(url))
    }

    fn faults(&self, url: &str, key: &str) -> Option<Vec<Fault>> {
        parse_faults(&self.collect(url, "faults", key)?)
    }

    fn reports(&self, url: &str, key: &str) -> Option<Vec<Report>> {
        parse_reports(&self.collect(url, "reports", key)?)
    }
}

impl Web {
    /// Holt eine Liste, die das Produkt nur mit seinem Schlüssel herausgibt.
    fn collect(&self, url: &str, list: &str, key: &str) -> Option<String> {
        // Der Schlüssel geht nie unverschlüsselt über ein Netz.
        if !url.starts_with("https://") && !is_loopback_host(&host(url)) {
            return None;
        }
        let mut response = self
            .agent
            .get(format!("{}/api/{list}", url.trim_end_matches('/')))
            .config()
            .max_redirects(0)
            .build()
            .header("Authorization", format!("Bearer {key}"))
            .call()
            .ok()?;
        if response.status().as_u16() != 200 {
            return None;
        }
        response
            .body_mut()
            .with_config()
            .limit(MAX_PAGE)
            .read_to_string()
            .ok()
    }
}

/// Hat die Adresse eine Domain, die ablaufen kann und dem Menschen gehört?
pub(super) fn has_own_domain(url: &str) -> bool {
    let host = host(url);
    host.contains('.')
        && !is_local_host(&host)
        && host.parse::<std::net::IpAddr>().is_err()
        && !host.ends_with(".netlify.app")
}

/// Merkt sich das Zertifikat und lässt jedes gelten. Vertretbar, weil über diese
/// Verbindung nichts gesendet wird: Nach dem Handschlag ist Schluss.
#[derive(Debug)]
struct Reader {
    provider: Arc<CryptoProvider>,
    seen: Mutex<Option<Certificate>>,
}

impl ServerCertVerifier for Reader {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        *self.seen.lock().unwrap_or_else(|e| e.into_inner()) = lifetime(end_entity);
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn lifetime(der: &[u8]) -> Option<Certificate> {
    let certificate = x509_cert::Certificate::from_der(der).ok()?;
    let validity = certificate.tbs_certificate().validity();
    let seconds = |time: x509_cert::time::Time| i64::try_from(time.to_unix_duration().as_secs());
    Some(Certificate {
        from: seconds(validity.not_before).ok()?,
        until: seconds(validity.not_after).ok()?,
    })
}

fn read_certificate(url: &str) -> Option<Certificate> {
    let rest = url.strip_prefix("https://")?;
    let host = url_host_strict(url)?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let port = authority
        .rsplit_once(':')
        .and_then(|(_, port)| port.parse().ok())
        .unwrap_or(443);
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let reader = Arc::new(Reader {
        provider: Arc::clone(&provider),
        seen: Mutex::new(None),
    });
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::clone(&reader) as Arc<dyn ServerCertVerifier>)
        .with_no_client_auth();
    let name = ServerName::try_from(host.clone()).ok()?;
    let mut session = ClientConnection::new(Arc::new(config), name).ok()?;
    let mut stream = (host.as_str(), port)
        .to_socket_addrs()
        .ok()?
        .find_map(|to| TcpStream::connect_timeout(&to, TLS_LIMIT).ok())?;
    stream.set_read_timeout(Some(TLS_LIMIT)).ok()?;
    stream.set_write_timeout(Some(TLS_LIMIT)).ok()?;
    while session.is_handshaking() {
        // Auch wenn der Server danach abbricht, ist das Zertifikat schon gelesen.
        if session.complete_io(&mut stream).is_err() {
            break;
        }
    }
    *reader.seen.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unterscheidet_fehlenden_namen_von_fehlendem_netz() {
        let only = |known: &'static str| move |name: &str| name == known;
        assert_eq!(naming("a.example", false, only("a.example")), Naming::Known);
        assert_eq!(
            naming("a.example", false, only(ALWAYS_THERE)),
            Naming::Unknown
        );
        assert_eq!(naming("a.example", false, |_| false), Naming::Nothing);
        // Hier lässt sich nichts beurteilen.
        assert_eq!(naming("a.example", true, |_| false), Naming::Known);
        for host in ["", "localhost", "10.0.0.1"] {
            assert_eq!(naming(host, false, |_| false), Naming::Known, "{host}");
        }
    }
}
