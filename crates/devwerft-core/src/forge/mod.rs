//! Git-Dienste (GitHub, Gitea/Forgejo, später GitLab und Bitbucket) hinter einer
//! gemeinsamen Schnittstelle. HTTP ist austauschbar, damit Tests ohne Netz laufen.

mod accounts;
mod client;
mod error;
mod http;
mod types;

pub use accounts::{AccountStore, AddedAccount, SecretStore};
pub use client::{Forge, client_for};
pub use error::ForgeError;
pub use http::{HttpClient, HttpRequest, HttpResponse, Method, UreqClient};
pub use types::{Account, ForgeKind, ForgeRepo, ForgeUser, NewPullRequest, PrState, PullRequest};
