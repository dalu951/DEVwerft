//! Azure DevOps (Services unter dev.azure.com und Azure DevOps Server),
//! REST-API 7.1. Anmeldung mit persönlichem Zugangstoken (PAT) über HTTP Basic
//! mit leerem Benutzernamen. Repositories heißen hier `Projekt/Repository`.
//!
//! Issues sind bei Azure DevOps Work Items des Projekts (Boards). Die Triage
//! zeigt offene Work Items und aktive Pull Requests; Labels heißen hier Tags.
//! Release-Seiten für Git-Repositories gibt es nicht, ein Release ist der Tag.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::ci::{CiCheck, checked_sha, log_id, number_after};
use super::client::{Forge, encode_segment};
use super::error::ForgeError;
use super::http::HttpClient;
use super::rest::Rest;
use super::types::{
    ForgeRepo, ForgeUser, Issue, Listing, MergeMethod, NewIssue, NewPullRequest, NewRelease,
    PrComment, PrState, PullRequest, PullRequestDetail,
};

pub(super) const API_VERSION: &str = "api-version=7.1";
const PAGE_SIZE: usize = 100;
const BRANCH_PREFIX: &str = "refs/heads/";
const JSON_PATCH: &str = "application/json-patch+json";
/// Mehr Work Items liefert Azure in einem Aufruf nicht.
const WORK_ITEM_BATCH: usize = 200;
const WORK_ITEM_FIELDS: &str = "System.Title,System.Description,System.Tags,System.CreatedBy,System.ChangedDate,System.CommentCount,System.WorkItemType";

pub(crate) struct AzureDevOps<'a, H: HttpClient> {
    pub(super) rest: Rest<'a, H>,
    org_url: String,
}

impl<'a, H: HttpClient> AzureDevOps<'a, H> {
    /// `org_url` ist z. B. `https://dev.azure.com/organisation` oder bei
    /// Azure DevOps Server `https://tfs.firma.de/tfs/DefaultCollection`.
    pub(crate) fn new(org_url: String, token: &str, http: &'a H) -> Self {
        let basic = STANDARD.encode(format!(":{token}"));
        Self {
            rest: Rest::new(org_url.clone(), format!("Basic {basic}"), http),
            org_url,
        }
    }
}

/// Teilt `Projekt/Repository` und kodiert beide Teile für die URL. Azure
/// erlaubt Leerzeichen und Sonderzeichen in Namen, deshalb wird kodiert statt
/// streng gefiltert; Pfad- und Steuerzeichen werden abgelehnt.
pub(super) fn project_and_repo(full: &str) -> Result<(String, String), ForgeError> {
    let ok = |p: &str| {
        !p.trim().is_empty()
            && p != "."
            && p != ".."
            && !p
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\' | '?' | '#' | '%'))
    };
    match full.split_once('/') {
        Some((project, repo)) if ok(project) && ok(repo) => {
            Ok((encode_segment(project), encode_segment(repo)))
        }
        _ => Err(ForgeError::InvalidConfig(format!(
            "Ungültiger Repository-Name: {full}"
        ))),
    }
}

fn branch_name(reference: &str) -> String {
    reference
        .strip_prefix(BRANCH_PREFIX)
        .unwrap_or(reference)
        .to_string()
}

impl<H: HttpClient> AzureDevOps<'_, H> {
    pub(super) fn pull_path(&self, project: &str, repo: &str, number: u64) -> String {
        format!("/{project}/_apis/git/repositories/{repo}/pullrequests/{number}")
    }

    fn pulls(
        &self,
        project: &str,
        repo: &str,
        status: &str,
        limit: usize,
    ) -> Result<Listing<RawPull>, ForgeError> {
        let path = format!(
            "/{project}/_apis/git/repositories/{repo}/pullrequests?searchCriteria.status={status}&$top={PAGE_SIZE}&{API_VERSION}"
        );
        self.rest
            .skipped(&path, PAGE_SIZE, limit, |p: &RawPull| p.pull_request_id)
    }

    fn work_item(&self, project: &str, id: u64, fields: &str) -> Result<Value, ForgeError> {
        self.rest.get(&format!(
            "/{project}/_apis/wit/workitems/{id}?fields={fields}&{API_VERSION}"
        ))
    }

    /// `order` ist ein Feld mit Richtung, z. B. `[System.Id] DESC`.
    fn open_work_items(
        &self,
        project: &str,
        order: &str,
        limit: usize,
    ) -> Result<Listing<RawWorkItem>, ForgeError> {
        // Erledigte Zustände der mitgelieferten Prozesse (Basic, Agile, Scrum, CMMI).
        let query = format!(
            "SELECT [System.Id] FROM WorkItems WHERE [System.TeamProject] = @project \
            AND [System.State] NOT IN ('Done', 'Closed', 'Removed', 'Resolved', 'Completed') \
            ORDER BY {order}"
        );
        let found: Value = self.rest.post(
            &format!("/{project}/_apis/wit/wiql?$top={}&{API_VERSION}", limit + 1),
            &json!({ "query": query }),
        )?;
        let ids: Vec<String> = found
            .get("workItems")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|w| w.get("id").and_then(Value::as_u64))
            .map(|id| id.to_string())
            .collect();
        let mut items = Vec::new();
        for batch in ids[..ids.len().min(limit)].chunks(WORK_ITEM_BATCH) {
            let list: ValueList<RawWorkItem> = self.rest.get(&format!(
                "/{project}/_apis/wit/workitems?ids={}&fields={WORK_ITEM_FIELDS}&{API_VERSION}",
                batch.join(",")
            ))?;
            items.extend(list.value);
        }
        Ok(Listing {
            items,
            truncated: ids.len() > limit,
        })
    }
}

impl<H: HttpClient> Forge for AzureDevOps<'_, H> {
    fn comment_on_pull_request(
        &self,
        repo: &str,
        number: u64,
        body: &str,
    ) -> Result<(), ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        // Ein neuer Diskussions-Thread mit einem Textkommentar (commentType 1),
        // Status „aktiv“, damit er in der Übersicht des Pull Requests auffällt.
        let _: serde_json::Value = self.rest.post(
            &format!(
                "/{project}/_apis/git/repositories/{repo}/pullRequests/{number}/threads?{API_VERSION}"
            ),
            &serde_json::json!({
                "comments": [{ "parentCommentId": 0, "content": body, "commentType": 1 }],
                "status": 1
            }),
        )?;
        Ok(())
    }

    fn current_user(&self) -> Result<ForgeUser, ForgeError> {
        let raw: ConnectionData = self.rest.get("/_apis/connectionData")?;
        let user = raw.authenticated_user;
        let login = user
            .properties
            .account
            .map(|a| a.value)
            .filter(|a| !a.is_empty());
        // Ohne gültige Anmeldung meldet Azure einen anonymen Nutzer ohne Konto.
        let Some(login) = login else {
            return Err(ForgeError::Unauthorized);
        };
        Ok(ForgeUser {
            login,
            name: user.provider_display_name.filter(|n| !n.is_empty()),
        })
    }

    fn load_repos(&self, limit: usize) -> Result<Listing<ForgeRepo>, ForgeError> {
        // Azure liefert alle Repositories auf einmal.
        let mut list: ValueList<RawRepo> = self
            .rest
            .get(&format!("/_apis/git/repositories?{API_VERSION}"))?;
        let truncated = list.value.len() > limit;
        list.value.truncate(limit);
        Ok(Listing {
            items: list.value.into_iter().map(RawRepo::into_repo).collect(),
            truncated,
        })
    }

    fn load_pull_requests(
        &self,
        repo: &str,
        state: PrState,
        limit: usize,
    ) -> Result<Listing<PullRequest>, ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let status = match state {
            PrState::Open => "active",
            PrState::Closed | PrState::All => "all",
        };
        let mut list = self
            .pulls(&project, &repo, status, limit)?
            .map(RawPull::into_pull);
        list.items
            .retain(|pr| state != PrState::Closed || pr.state != "open");
        Ok(list)
    }

    fn create_pull_request(
        &self,
        repo: &str,
        pr: &NewPullRequest,
    ) -> Result<PullRequest, ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let body = NewPull {
            source_ref_name: format!("{BRANCH_PREFIX}{}", pr.head),
            target_ref_name: format!("{BRANCH_PREFIX}{}", pr.base),
            title: &pr.title,
            description: &pr.body,
        };
        let raw: RawPull = self.rest.post(
            &format!("/{project}/_apis/git/repositories/{repo}/pullrequests?{API_VERSION}"),
            &body,
        )?;
        Ok(raw.into_pull())
    }

    fn ci_checks(&self, repo: &str, sha: &str) -> Result<Vec<CiCheck>, ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let sha = checked_sha(sha)?;
        let list: ValueList<serde_json::Value> = self.rest.get(&format!(
            "/{project}/_apis/git/repositories/{repo}/commits/{sha}/statuses?latestOnly=true&{API_VERSION}"
        ))?;
        Ok(list
            .value
            .iter()
            .filter_map(|s| {
                let url = s["targetUrl"].as_str();
                // Azure Pipelines verlinken auf …/_build/results?buildId=<id>.
                let log = url
                    .and_then(|u| number_after(u, "buildId="))
                    .map(|id| format!("build:{id}"));
                let name = s
                    .pointer("/context/name")
                    .and_then(serde_json::Value::as_str)
                    .or(s["description"].as_str())
                    .unwrap_or_default();
                CiCheck::new(name, s["state"].as_str().unwrap_or(""), url, log)
            })
            .collect())
    }

    /// Protokolle aller fehlgeschlagenen Aufgaben eines Builds.
    fn ci_log(&self, repo: &str, log: &str) -> Result<String, ForgeError> {
        let (project, _) = project_and_repo(repo)?;
        let build = log_id(log, "build")?;
        let timeline: serde_json::Value = self.rest.get(&format!(
            "/{project}/_apis/build/builds/{build}/timeline?{API_VERSION}"
        ))?;
        let mut text = String::new();
        for record in timeline["records"].as_array().into_iter().flatten() {
            if record["result"].as_str() != Some("failed") {
                continue;
            }
            // Nur Aufgaben haben eigene Protokolle; Phase, Job und Stage
            // fassen sie nur zusammen.
            if record["type"].as_str().is_some_and(|t| t != "Task") {
                continue;
            }
            let Some(id) = record
                .pointer("/log/id")
                .and_then(serde_json::Value::as_u64)
            else {
                continue;
            };
            let log = self.rest.get_text(&format!(
                "/{project}/_apis/build/builds/{build}/logs/{id}?{API_VERSION}"
            ))?;
            text.push_str(&format!(
                "## {}\n{log}\n",
                record["name"].as_str().unwrap_or("Aufgabe")
            ));
        }
        Ok(text)
    }

    fn load_open_issues(&self, repo: &str, limit: usize) -> Result<Listing<Issue>, ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let pulls = self
            .pulls(&project, &repo, "active", limit)?
            .map(RawPull::into_issue);
        let mut list = self
            .open_work_items(&project, "[System.ChangedDate] ASC", limit)?
            .map(|w| w.into_issue(&self.org_url, &project));
        list.items.extend(pulls.items);
        list.truncated |= pulls.truncated;
        Ok(list.oldest_first())
    }

    fn newest_issues(&self, repo: &str, limit: usize) -> Result<Listing<Issue>, ForgeError> {
        let (project, _) = project_and_repo(repo)?;
        let raw = self.open_work_items(&project, "[System.Id] DESC", limit)?;
        Ok(raw.map(|w| {
            // Den Anzeigenamen kann jeder frei wählen, das Konto nicht.
            let account = w
                .fields
                .get("System.CreatedBy")
                .and_then(|c| c.get("uniqueName")?.as_str())
                .map(str::to_string);
            let mut issue = w.into_issue(&self.org_url, &project);
            issue.author = account.unwrap_or_default();
            issue
        }))
    }

    fn add_labels(
        &self,
        repo: &str,
        number: u64,
        is_pull_request: bool,
        labels: &[String],
    ) -> Result<(), ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        if is_pull_request {
            let path = self.pull_path(&project, &repo, number);
            for label in labels {
                let _: Value = self.rest.post(
                    &format!("{path}/labels?{API_VERSION}"),
                    &json!({ "name": label }),
                )?;
            }
            return Ok(());
        }
        let item = self.work_item(&project, number, "System.Tags")?;
        let mut tags: Vec<String> = item
            .pointer("/fields/System.Tags")
            .and_then(Value::as_str)
            .map(split_tags)
            .unwrap_or_default();
        for label in labels {
            if !tags.iter().any(|t| t.eq_ignore_ascii_case(label)) {
                tags.push(label.clone());
            }
        }
        let _: Value = self.rest.patch_as(
            &format!("/{project}/_apis/wit/workitems/{number}?{API_VERSION}"),
            &json!([{ "op": "add", "path": "/fields/System.Tags", "value": tags.join("; ") }]),
            JSON_PATCH,
        )?;
        Ok(())
    }

    fn close_with_comment(
        &self,
        repo: &str,
        number: u64,
        is_pull_request: bool,
        comment: &str,
    ) -> Result<(), ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let has_comment = !comment.trim().is_empty();
        if is_pull_request {
            let path = self.pull_path(&project, &repo, number);
            if has_comment {
                let _: Value = self.rest.post(
                    &format!("{path}/threads?{API_VERSION}"),
                    &json!({
                        "comments": [{ "parentCommentId": 0, "content": comment, "commentType": 1 }],
                        "status": "closed"
                    }),
                )?;
            }
            let _: Value = self.rest.patch(
                &format!("{path}?{API_VERSION}"),
                &json!({ "status": "abandoned" }),
            )?;
            return Ok(());
        }
        if has_comment {
            let _: Value = self.rest.post(
                &format!(
                    "/{project}/_apis/wit/workItems/{number}/comments?api-version=7.1-preview.4"
                ),
                &json!({ "text": comment }),
            )?;
        }
        // Der Zielzustand hängt vom Prozess ab („Done“, „Closed“ …): der erste
        // Zustand der Kategorie „Completed“ des Work-Item-Typs.
        let item = self.work_item(&project, number, "System.WorkItemType")?;
        let kind = item
            .pointer("/fields/System.WorkItemType")
            .and_then(Value::as_str)
            .ok_or_else(|| ForgeError::InvalidResponse("Work Item ohne Typ".into()))?;
        let states: ValueList<RawState> = self.rest.get(&format!(
            "/{project}/_apis/wit/workitemtypes/{}/states?{API_VERSION}",
            encode_segment(kind)
        ))?;
        let done = states
            .value
            .into_iter()
            .find(|s| s.category == "Completed")
            .ok_or_else(|| {
                ForgeError::InvalidResponse(format!("{kind} hat keinen Abschluss-Zustand"))
            })?;
        let _: Value = self.rest.patch_as(
            &format!("/{project}/_apis/wit/workitems/{number}?{API_VERSION}"),
            &json!([{ "op": "add", "path": "/fields/System.State", "value": done.name }]),
            JSON_PATCH,
        )?;
        Ok(())
    }

    fn create_release(&self, repo: &str, release: &NewRelease) -> Result<String, ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let refs: ValueList<RawRef> = self.rest.get(&format!(
            "/{project}/_apis/git/repositories/{repo}/refs?filter=tags/{}&{API_VERSION}",
            encode_segment(&release.tag)
        ))?;
        let wanted = format!("refs/tags/{}", release.tag);
        if !refs.value.iter().any(|r| r.name == wanted) {
            return Err(ForgeError::NotFound);
        }
        Ok(format!(
            "{}/{project}/_git/{repo}?version=GT{}",
            self.org_url,
            encode_segment(&release.tag)
        ))
    }

    fn get_pull_request_detail(
        &self,
        repo: &str,
        number: u64,
    ) -> Result<PullRequestDetail, ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let path = self.pull_path(&project, &repo, number);
        let raw: RawPull = self.rest.get(&format!("{path}?{API_VERSION}"))?;
        let threads: ValueList<Value> = self.rest.get(&format!("{path}/threads?{API_VERSION}"))?;
        let mut comments = Vec::new();
        for thread in threads.value {
            for c in thread["comments"].as_array().into_iter().flatten() {
                if c["commentType"].as_str() == Some("system")
                    || c["commentType"].as_u64() == Some(3)
                {
                    continue;
                }
                comments.push(PrComment {
                    id: c["id"].as_u64().map(|v| v.to_string()).unwrap_or_default(),
                    author: c
                        .pointer("/author/displayName")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    body: c["content"].as_str().unwrap_or_default().to_string(),
                    created_at: c["publishedDate"].as_str().unwrap_or_default().to_string(),
                });
            }
        }
        let body = raw.description.clone().unwrap_or_default();
        let mergeable = raw.merge_status.as_deref().and_then(|s| match s {
            "succeeded" => Some(true),
            "conflicts" | "rejectedByPolicy" | "failure" => Some(false),
            _ => None,
        });
        Ok(PullRequestDetail {
            pr: raw.into_pull(),
            body,
            mergeable,
            comments,
            // Azure liefert die Diskussionen vollständig.
            comments_truncated: false,
        })
    }

    fn pull_text(&self, repo: &str, number: u64) -> Result<(String, String), ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let path = self.pull_path(&project, &repo, number);
        let raw: RawPull = self.rest.get(&format!("{path}?{API_VERSION}"))?;
        let body = raw.description.clone().unwrap_or_default();
        Ok((raw.into_pull().title, body))
    }

    fn rewrite_pull(
        &self,
        repo: &str,
        number: u64,
        title: &str,
        body: &str,
    ) -> Result<(), ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let path = self.pull_path(&project, &repo, number);
        let _: Value = self.rest.patch(
            &format!("{path}?{API_VERSION}"),
            &json!({ "title": title, "description": body }),
        )?;
        Ok(())
    }

    fn merge_pull_request(
        &self,
        repo: &str,
        number: u64,
        method: MergeMethod,
    ) -> Result<(), ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let path = self.pull_path(&project, &repo, number);
        let current: Value = self.rest.get(&format!("{path}?{API_VERSION}"))?;
        let commit_id = current
            .pointer("/lastMergeSourceCommit/commitId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let strategy = match method {
            MergeMethod::Merge => "noFastForward",
            MergeMethod::Squash => "squash",
            MergeMethod::Rebase => "rebase",
        };
        let _: Value = self.rest.patch(
            &format!("{path}?{API_VERSION}"),
            &json!({
                "status": "completed",
                "lastMergeSourceCommit": { "commitId": commit_id },
                "completionOptions": { "mergeStrategy": strategy }
            }),
        )?;
        Ok(())
    }

    fn create_issue(&self, repo: &str, issue: &NewIssue) -> Result<Issue, ForgeError> {
        let (project, _) = project_and_repo(repo)?;
        let mut ops = vec![json!({
            "op": "add",
            "path": "/fields/System.Title",
            "value": issue.title,
        })];
        if !issue.body.is_empty() {
            ops.push(json!({
                "op": "add",
                "path": "/fields/System.Description",
                "value": issue.body,
            }));
        }
        if !issue.labels.is_empty() {
            ops.push(json!({
                "op": "add",
                "path": "/fields/System.Tags",
                "value": issue.labels.join("; "),
            }));
        }
        let created: RawWorkItem = self.rest.post_as(
            &format!("/{project}/_apis/wit/workitems/$Issue?{API_VERSION}"),
            &ops,
            JSON_PATCH,
        )?;
        Ok(created.into_issue(&self.org_url, &project))
    }
}

/// Azure trennt Tags mit „; “.
fn split_tags(tags: &str) -> Vec<String> {
    tags.split(';')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}

/// Sehr einfache Umwandlung der HTML-Beschreibung in Text, für die Label-Vorschläge.
fn plain_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Deserialize)]
struct RawRef {
    name: String,
}

#[derive(Deserialize)]
struct RawState {
    name: String,
    #[serde(default)]
    category: String,
}

#[derive(Deserialize)]
struct RawWorkItem {
    id: u64,
    #[serde(default)]
    fields: serde_json::Map<String, Value>,
}

impl RawWorkItem {
    fn into_issue(self, org_url: &str, project: &str) -> Issue {
        let text = |key: &str| {
            self.fields
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        Issue {
            number: self.id,
            title: text("System.Title"),
            body: plain_text(&text("System.Description")),
            labels: split_tags(&text("System.Tags")),
            author: self
                .fields
                .get("System.CreatedBy")
                .and_then(|c| c.get("displayName").and_then(Value::as_str).or(c.as_str()))
                .unwrap_or_default()
                .to_string(),
            updated_at: text("System.ChangedDate"),
            comments: self
                .fields
                .get("System.CommentCount")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            is_pull_request: false,
            draft: false,
            html_url: format!("{org_url}/{project}/_workitems/edit/{}", self.id),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NewPull<'a> {
    source_ref_name: String,
    target_ref_name: String,
    title: &'a str,
    description: &'a str,
}

#[derive(Deserialize)]
pub(super) struct ValueList<T> {
    #[serde(default = "Vec::new")]
    pub(super) value: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionData {
    authenticated_user: RawIdentity,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawIdentity {
    #[serde(default)]
    provider_display_name: Option<String>,
    #[serde(default)]
    properties: IdentityProperties,
}

#[derive(Deserialize, Default)]
struct IdentityProperties {
    #[serde(rename = "Account", default)]
    account: Option<TypedValue>,
}

#[derive(Deserialize)]
struct TypedValue {
    #[serde(rename = "$value", default)]
    value: String,
}

#[derive(Deserialize, Default)]
struct RawProject {
    #[serde(default)]
    name: String,
    #[serde(default)]
    visibility: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRepo {
    name: String,
    #[serde(default)]
    project: RawProject,
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    remote_url: String,
    #[serde(default)]
    web_url: String,
}

impl RawRepo {
    fn into_repo(self) -> ForgeRepo {
        ForgeRepo {
            full_name: format!("{}/{}", self.project.name, self.name),
            private: self.project.visibility.as_deref() != Some("public"),
            default_branch: self
                .default_branch
                .map(|b| branch_name(&b))
                .unwrap_or_default(),
            clone_url: self.remote_url,
            html_url: self.web_url,
            description: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCreator {
    #[serde(default)]
    display_name: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RawPullRepo {
    #[serde(default)]
    web_url: String,
}

#[derive(Deserialize)]
struct RawLabel {
    #[serde(default)]
    name: String,
    #[serde(default = "yes")]
    active: bool,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCommitRef {
    commit_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPull {
    pull_request_id: u64,
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    merge_status: Option<String>,
    #[serde(default)]
    creation_date: String,
    #[serde(default)]
    labels: Vec<RawLabel>,
    status: String,
    #[serde(default)]
    is_draft: bool,
    created_by: RawCreator,
    source_ref_name: String,
    target_ref_name: String,
    #[serde(default)]
    last_merge_source_commit: Option<RawCommitRef>,
    #[serde(default)]
    repository: RawPullRepo,
}

impl RawPull {
    /// Azure liefert kein Änderungsdatum im Pull Request, daher zählt die Erstellung.
    fn into_issue(self) -> Issue {
        let body = self.description.clone().unwrap_or_default();
        let updated_at = self.creation_date.clone();
        let labels = self
            .labels
            .iter()
            .filter(|l| l.active && !l.name.is_empty())
            .map(|l| l.name.clone())
            .collect();
        let pull = self.into_pull();
        Issue {
            number: pull.number,
            title: pull.title,
            body,
            labels,
            author: pull.author,
            updated_at,
            comments: 0,
            is_pull_request: true,
            draft: pull.draft,
            html_url: pull.html_url,
        }
    }

    fn into_pull(self) -> PullRequest {
        let state = match self.status.as_str() {
            "active" => "open",
            "completed" => "merged",
            _ => "closed",
        };
        let html_url = if self.repository.web_url.is_empty() {
            String::new()
        } else {
            format!(
                "{}/pullrequest/{}",
                self.repository.web_url, self.pull_request_id
            )
        };
        PullRequest {
            number: self.pull_request_id,
            title: self.title,
            state: state.to_string(),
            draft: self.is_draft,
            author: self.created_by.display_name,
            head: branch_name(&self.source_ref_name),
            sha: self.last_merge_source_commit.map(|c| c.commit_id),
            base: branch_name(&self.target_ref_name),
            html_url,
        }
    }
}
