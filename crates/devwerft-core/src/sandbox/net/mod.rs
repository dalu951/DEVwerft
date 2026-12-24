//! Netzregeln (ADR-0090): Ein Agent erreicht nur, was für das Projekt erlaubt
//! ist. Das System sperrt ihn vom Netz aus, der einzige Weg hinaus ist ein
//! Filter in der App. So hält die Regel auch Programme auf, die sich um keine
//! Einstellung für Proxys kümmern.

#[cfg(target_os = "linux")]
pub(super) mod namespace;
mod proxy;
mod rules;

#[cfg(any(windows, test))]
pub(super) use proxy::read_head;
pub(super) use proxy::{Filter, blocked};
pub use rules::NetRules;
pub(super) use rules::{Target, endpoint, own_endpoints};

/// Umgebung, mit der Programme den Filter auf `port` von selbst benutzen.
pub(super) fn environment(port: u16) -> Vec<(&'static str, String)> {
    let filter = format!("http://127.0.0.1:{port}");
    let local = "localhost,127.0.0.1,::1".to_string();
    let mut env: Vec<(&str, String)> = [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ]
    .map(|name| (name, filter.clone()))
    .to_vec();
    env.push(("NO_PROXY", local.clone()));
    env.push(("no_proxy", local));
    // Node beachtet die Angaben sonst nicht.
    env.push(("NODE_USE_ENV_PROXY", "1".into()));
    env
}
