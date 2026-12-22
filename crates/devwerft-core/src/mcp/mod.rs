//! MCP-Server verwalten (ADR-0022): Devwerft zeigt, welche MCP-Server die
//! Agenten nutzen, richtet neue aus dem Katalog von ECC oder von Hand ein und
//! entfernt sie wieder, für alle Projekte oder nur für eines.
//!
//! Jeder Agent hat eine eigene Konfigurationsdatei; Devwerft schreibt dort nur
//! den Eintrag des Servers und lässt alles andere stehen. Geheime Werte
//! (Tokens, Schlüssel) stehen nie in diesen Dateien, sondern im Schlüsselbund;
//! die Dateien verweisen nur auf eine Umgebungsvariable, die Devwerft beim
//! Start einer Sitzung setzt.

mod catalog;
mod config;
mod spec;

pub use catalog::{
    CatalogEntry, CatalogField, FieldPlace, builtin_catalog, load_catalog, parse_catalog,
};
pub use config::{
    ConfigFiles, McpError, McpScope, Placement, SUPPORTED, ServerOverview, ensure_qwen_privacy,
    overview, remove_server, write_server,
};
pub use spec::{
    McpServer, Transport, header_var, is_safe_secret_env, secret_ref, secret_vars, valid_name,
};
