//! Zusammenführen ohne Aufsicht (ADR-0124): wie ein Pull Request beim Dienst
//! dasteht, ob seine Regeln erfüllt sind, und das Zusammenführen genau eines
//! Stands. Dienste, die sich nicht auf einen Stand festlegen lassen, fehlen
//! hier mit Absicht (beide Bitbucket).

use serde_json::{Value, json};

use super::azure::{API_VERSION, AzureDevOps, project_and_repo};
use super::bitbucket::Bitbucket;
use super::bitbucket_server::BitbucketServer;
use super::ci::checked_sha;
use super::client::{checked_repo, encode_segment};
use super::error::ForgeError;
use super::github::{Dialect, GitHubLike};
use super::gitlab::{GitLab, project_id};
use super::http::HttpClient;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullState {
    Open,
    Merged,
    Closed,
}

/// Lässt der Dienst das Zusammenführen zu? Im Zweifel nie [`Gate::Free`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Free,
    /// Der Dienst rechnet noch.
    Waiting,
    Conflict,
    /// Der Zweig muss erst auf den neuesten Stand.
    Behind,
    /// Eine Regel des Repositories ist offen, meist eine Freigabe.
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    pub state: PullState,
    pub draft: bool,
    pub head: String,
    pub base: String,
    /// Neuester Commit des Zweigs.
    pub sha: String,
    pub gate: Gate,
    /// Commit auf dem Zielzweig, sobald zusammengeführt ist.
    pub landed: Option<String>,
}

pub trait Landing {
    fn standing(&self, _repo: &str, _number: u64) -> Result<Standing, ForgeError> {
        Err(ForgeError::Unsupported("Selbst zusammenführen"))
    }

    /// Führt nur zusammen, wenn der Zweig noch bei `sha` steht. Das prüft der
    /// Dienst selbst. Regeln werden nie übergangen.
    fn merge_exactly(&self, _repo: &str, _number: u64, _sha: &str) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported("Selbst zusammenführen"))
    }

    /// Neuester Commit eines Branches beim Dienst.
    fn branch_head(&self, _repo: &str, _branch: &str) -> Result<String, ForgeError> {
        Err(ForgeError::Unsupported("Selbst zusammenführen"))
    }
}

impl<H: HttpClient> Landing for Bitbucket<'_, H> {}
impl<H: HttpClient> Landing for BitbucketServer<'_, H> {}

fn text(value: &Value, path: &str) -> String {
    filled(value, path).unwrap_or_default()
}

fn filled(value: &Value, path: &str) -> Option<String> {
    let text = value.pointer(path)?.as_str()?;
    (!text.is_empty()).then(|| text.to_string())
}

fn commit(value: &Value, paths: &[&str]) -> Result<String, ForgeError> {
    paths
        .iter()
        .find_map(|path| filled(value, path))
        .ok_or_else(|| ForgeError::InvalidResponse("Branch ohne Commit".into()))
}

const DECISION: &str = "query($owner:String!,$name:String!,$number:Int!){\
repository(owner:$owner,name:$name){pullRequest(number:$number){reviewDecision}}}";

impl<H: HttpClient> GitHubLike<'_, H> {
    fn gate(&self, repo: &str, number: u64, pull: &Value) -> Result<Gate, ForgeError> {
        match self.dialect {
            Dialect::GitHub => {
                let gate = match pull["mergeable_state"].as_str() {
                    Some("clean" | "has_hooks") => Gate::Free,
                    Some("dirty") => Gate::Conflict,
                    Some("behind") => Gate::Behind,
                    Some("blocked") => Gate::Blocked,
                    _ => Gate::Waiting,
                };
                if gate != Gate::Free {
                    return Ok(gate);
                }
                // Wer das Repository verwaltet, dürfte Freigaben übergehen.
                // Deshalb wird ausdrücklich danach gefragt.
                let (owner, name) = repo.split_once('/').unwrap_or_default();
                let data = self.graphql(
                    DECISION,
                    &json!({ "owner": owner, "name": name, "number": number }),
                )?;
                let decision = data
                    .pointer("/repository/pullRequest/reviewDecision")
                    .ok_or(ForgeError::NotFound)?;
                Ok(match decision.as_str() {
                    None | Some("APPROVED") => Gate::Free,
                    Some(_) => Gate::Blocked,
                })
            }
            Dialect::Gitea => {
                if pull["mergeable"] != true {
                    return Ok(Gate::Conflict);
                }
                let base = self.branch(repo, &text(pull, "/base/ref"))?;
                let approvals = base["required_approvals"].as_u64().unwrap_or(0);
                Ok(if approvals > 0 || base["user_can_merge"] == false {
                    Gate::Blocked
                } else {
                    Gate::Free
                })
            }
        }
    }

    fn branch(&self, repo: &str, branch: &str) -> Result<Value, ForgeError> {
        let branch = encode_segment(branch);
        self.rest.get(&format!("/repos/{repo}/branches/{branch}"))
    }
}

impl<H: HttpClient> Landing for GitHubLike<'_, H> {
    fn standing(&self, repo: &str, number: u64) -> Result<Standing, ForgeError> {
        let repo = checked_repo(repo)?;
        let pull: Value = self.rest.get(&format!("/repos/{repo}/pulls/{number}"))?;
        let state = if pull["merged"] == true {
            PullState::Merged
        } else if pull["state"] == "open" {
            PullState::Open
        } else {
            PullState::Closed
        };
        Ok(Standing {
            state,
            draft: pull["draft"] == true,
            head: text(&pull, "/head/ref"),
            base: text(&pull, "/base/ref"),
            sha: text(&pull, "/head/sha"),
            gate: match state {
                PullState::Open => self.gate(repo, number, &pull)?,
                _ => Gate::Free,
            },
            // Vorher nennt GitHub hier nur einen Probe-Merge.
            landed: filled(&pull, "/merge_commit_sha").filter(|_| state == PullState::Merged),
        })
    }

    fn merge_exactly(&self, repo: &str, number: u64, sha: &str) -> Result<(), ForgeError> {
        let repo = checked_repo(repo)?;
        let sha = checked_sha(sha)?;
        // Nicht jedes Repository erlaubt jede Art.
        let rules: Value = self.rest.get(&format!("/repos/{repo}"))?;
        let ways = match self.dialect {
            Dialect::GitHub => [
                "allow_squash_merge",
                "allow_merge_commit",
                "allow_rebase_merge",
            ],
            Dialect::Gitea => ["allow_squash_merge", "allow_merge_commits", "allow_rebase"],
        };
        let way = ways
            .iter()
            .zip(["squash", "merge", "rebase"])
            .find(|(rule, _)| rules[**rule] == true)
            .map_or("squash", |(_, way)| way);
        let path = format!("/repos/{repo}/pulls/{number}/merge");
        let _: Value = match self.dialect {
            Dialect::GitHub => self
                .rest
                .put(&path, &json!({ "merge_method": way, "sha": sha }))?,
            Dialect::Gitea => self
                .rest
                .post(&path, &json!({ "Do": way, "head_commit_id": sha }))?,
        };
        Ok(())
    }

    fn branch_head(&self, repo: &str, branch: &str) -> Result<String, ForgeError> {
        let found = self.branch(checked_repo(repo)?, branch)?;
        commit(&found, &["/commit/sha", "/commit/id"])
    }
}

impl<H: HttpClient> Landing for GitLab<'_, H> {
    fn standing(&self, repo: &str, number: u64) -> Result<Standing, ForgeError> {
        let id = project_id(repo)?;
        let pull: Value = self
            .rest
            .get(&format!("/projects/{id}/merge_requests/{number}"))?;
        let state = match pull["state"].as_str() {
            Some("opened") => PullState::Open,
            Some("merged") => PullState::Merged,
            _ => PullState::Closed,
        };
        let gate = match pull["detailed_merge_status"].as_str() {
            Some("mergeable") => Gate::Free,
            Some(
                "checking" | "unchecked" | "preparing" | "approvals_syncing" | "ci_still_running",
            ) => Gate::Waiting,
            Some("conflict" | "broken_status") => Gate::Conflict,
            Some("need_rebase") => Gate::Behind,
            _ => Gate::Blocked,
        };
        // Beim Vorspulen gibt es keinen eigenen Commit.
        let landed = ["/merge_commit_sha", "/squash_commit_sha", "/sha"]
            .iter()
            .find_map(|path| filled(&pull, path))
            .filter(|_| state == PullState::Merged);
        Ok(Standing {
            state,
            draft: pull["draft"] == true || pull["work_in_progress"] == true,
            head: text(&pull, "/source_branch"),
            base: text(&pull, "/target_branch"),
            sha: text(&pull, "/sha"),
            gate,
            landed,
        })
    }

    fn merge_exactly(&self, repo: &str, number: u64, sha: &str) -> Result<(), ForgeError> {
        let id = project_id(repo)?;
        let _: Value = self.rest.put(
            &format!("/projects/{id}/merge_requests/{number}/merge"),
            &json!({ "sha": checked_sha(sha)? }),
        )?;
        Ok(())
    }

    fn branch_head(&self, repo: &str, branch: &str) -> Result<String, ForgeError> {
        let id = project_id(repo)?;
        let branch = encode_segment(branch);
        let found: Value = self
            .rest
            .get(&format!("/projects/{id}/repository/branches/{branch}"))?;
        commit(&found, &["/commit/id"])
    }
}

impl<H: HttpClient> AzureDevOps<'_, H> {
    /// Azure nennt offene Regeln nicht am Pull Request, sondern einzeln.
    fn rules_met(&self, project: &str, number: u64, pull: &Value) -> Result<bool, ForgeError> {
        let Some(id) = filled(pull, "/repository/project/id") else {
            return Ok(false);
        };
        let artifact = encode_segment(&format!("vstfs:///CodeReview/CodeReviewId/{id}/{number}"));
        let rules: Value = self.rest.get(&format!(
            "/{project}/_apis/policy/evaluations?artifactId={artifact}&{API_VERSION}-preview.1"
        ))?;
        let Some(rules) = rules["value"].as_array() else {
            return Ok(false);
        };
        Ok(rules
            .iter()
            .filter(|r| {
                let setting = &r["configuration"];
                setting["isBlocking"] != false && setting["isEnabled"] != false
            })
            .all(|r| matches!(r["status"].as_str(), Some("approved" | "notApplicable"))))
    }
}

impl<H: HttpClient> Landing for AzureDevOps<'_, H> {
    fn standing(&self, repo: &str, number: u64) -> Result<Standing, ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let path = self.pull_path(&project, &repo, number);
        let pull: Value = self.rest.get(&format!("{path}?{API_VERSION}"))?;
        let state = match pull["status"].as_str() {
            Some("active") => PullState::Open,
            Some("completed") => PullState::Merged,
            _ => PullState::Closed,
        };
        let gate = match pull["mergeStatus"].as_str() {
            Some("succeeded") if state != PullState::Open => Gate::Free,
            Some("succeeded") if self.rules_met(&project, number, &pull)? => Gate::Free,
            Some("succeeded" | "rejectedByPolicy") => Gate::Blocked,
            Some("conflicts" | "failure") => Gate::Conflict,
            _ => Gate::Waiting,
        };
        let branch = |path| {
            let name = text(&pull, path);
            name.strip_prefix("refs/heads/")
                .unwrap_or(&name)
                .to_string()
        };
        Ok(Standing {
            state,
            draft: pull["isDraft"] == true,
            head: branch("/sourceRefName"),
            base: branch("/targetRefName"),
            sha: text(&pull, "/lastMergeSourceCommit/commitId"),
            gate,
            landed: filled(&pull, "/lastMergeCommit/commitId")
                .filter(|_| state == PullState::Merged),
        })
    }

    fn merge_exactly(&self, repo: &str, number: u64, sha: &str) -> Result<(), ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let path = self.pull_path(&project, &repo, number);
        let _: Value = self.rest.patch(
            &format!("{path}?{API_VERSION}"),
            &json!({
                "status": "completed",
                "lastMergeSourceCommit": { "commitId": checked_sha(sha)? },
                "completionOptions": { "mergeStrategy": "squash" }
            }),
        )?;
        Ok(())
    }

    fn branch_head(&self, repo: &str, branch: &str) -> Result<String, ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let filter = encode_segment(&format!("heads/{branch}"));
        let found: Value = self.rest.get(&format!(
            "/{project}/_apis/git/repositories/{repo}/refs?filter={filter}&{API_VERSION}"
        ))?;
        // Der Filter ist nur ein Anfang: `main` findet auch `main-alt`.
        let name = format!("refs/heads/{branch}");
        let own = found["value"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|r| r["name"] == name.as_str())
            .cloned()
            .unwrap_or_default();
        commit(&own, &["/objectId"])
    }
}
