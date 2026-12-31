//! Git-Dienste (GitHub, Gitea/Forgejo, GitLab, Bitbucket, Azure DevOps) hinter einer
//! gemeinsamen Schnittstelle. HTTP ist austauschbar, damit Tests ohne Netz laufen.

mod accounts;
mod azure;
mod bitbucket;
mod bitbucket_server;
mod ci;
mod client;
mod error;
mod github;
mod gitlab;
mod http;
mod landing;
pub(crate) mod limits;
mod paging;
mod polite;
mod rest;
mod talks;
mod types;

pub use accounts::{
    AccountStore, AddedAccount, SecretStore, account_host, account_login, auth_for_url,
    url_matches_account,
};
pub use ci::{CiCheck, CiState, CiStatus};
pub use client::{Forge, client_for, default_host};
pub use error::ForgeError;
pub use http::{HttpClient, HttpRequest, HttpResponse, Method, UreqClient};
pub use landing::{Gate, Landing, PullState, Standing};
pub use paging::{LIST_LIMIT, MAX_LIST_LIMIT};
pub use polite::{ForgeMemory, PoliteClient};
pub use talks::{LineComment, RerunScope, Spot, Talk, TalkComment, Talks};
pub use types::{
    Account, ForgeKind, ForgeRepo, ForgeUser, InlineComment, Issue, Listing, MergeMethod, NewIssue,
    NewPullRequest, NewRelease, PrComment, PrState, PullRequest, PullRequestDetail, RepoComment,
    Since,
};
