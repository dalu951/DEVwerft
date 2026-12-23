import { t } from "#lib/i18n/index.svelte";
import { invoke } from "@tauri-apps/api/core";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/forge/types.rs
export type ForgeKind = "git-hub" | "gitea" | "gitlab" | "bitbucket" | "bitbucket-server" | "azure-devops";
export type PrState = "open" | "closed" | "all";

export interface Account {
  id: string;
  kind: ForgeKind;
  base_url: string | null;
  username?: string | null;
}

export interface ForgeUser {
  login: string;
  name: string | null;
}

export interface ForgeRepo {
  full_name: string;
  private: boolean;
  default_branch: string;
  clone_url: string;
  html_url: string;
  description: string | null;
}

export interface PullRequest {
  number: number;
  title: string;
  state: string;
  draft: boolean;
  author: string;
  head: string;
  base: string;
  html_url: string;
}

export interface NewPullRequest {
  title: string;
  head: string;
  base: string;
  body: string;
}

export type MergeMethod = "merge" | "squash" | "rebase";

export interface PrComment {
  id: string;
  author: string;
  body: string;
  created_at: string;
}

export interface PullRequestDetail {
  pr: PullRequest;
  body: string;
  mergeable: boolean | null;
  comments: PrComment[];
  /** Es gibt mehr Kommentare, als geladen wurden. */
  comments_truncated: boolean;
}

/** Eine Liste vom Dienst. `truncated`: Dort gibt es noch mehr Einträge. */
export interface Listing<T> {
  items: T[];
  truncated: boolean;
}

/** So viele Einträge kommen auf einmal dazu (LIST_LIMIT im Kern). */
export const LIST_STEP = 1000;
/** Mehr lädt der Kern nie (MAX_LIST_LIMIT). */
export const MAX_LIST_LIMIT = 10_000;

export interface Issue {
  number: number;
  title: string;
  body: string;
  labels: string[];
  author: string;
  updated_at: string;
  comments: number;
  is_pull_request: boolean;
  draft: boolean;
  html_url: string;
}

export type RepoVisibility = "all" | "private" | "public";

export function filterRepos(repos: ForgeRepo[], query: string, visibility: RepoVisibility): ForgeRepo[] {
  const q = query.trim().toLowerCase();
  return repos.filter((r) => {
    if (visibility === "private" && !r.private) return false;
    if (visibility === "public" && r.private) return false;
    if (!q) return true;
    return r.full_name.toLowerCase().includes(q) || (r.description ?? "").toLowerCase().includes(q);
  });
}

/** Alle Wörter der Suche müssen vorkommen. „#12“ sucht genau diese Nummer. */
function matches(query: string, number: number, fields: string[]): boolean {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const text = fields.join("\n").toLowerCase();
  return words.every((w) => (/^#\d+$/.test(w) ? w === `#${number}` : text.includes(w) || String(number) === w));
}

export function filterPulls(pulls: PullRequest[], query: string): PullRequest[] {
  return pulls.filter((p) => matches(query, p.number, [p.title, p.author, p.head, p.base]));
}

export function filterIssues(issues: Issue[], query: string): Issue[] {
  return issues.filter((i) => matches(query, i.number, [i.title, i.author, ...i.labels]));
}

export function repoDirName(fullName: string): string {
  const parts = fullName.split("/").filter(Boolean);
  return parts[parts.length - 1] ?? fullName;
}

export const kindName: Record<ForgeKind, string> = {
  "git-hub": "GitHub",
  gitea: "Gitea / Forgejo",
  gitlab: "GitLab",
  bitbucket: "Bitbucket",
  "bitbucket-server": "Bitbucket Data Center",
  "azure-devops": "Azure DevOps",
};

/** Was das Verbinden-Formular je Dienst abfragt. */
export interface KindForm {
  /** null = keine Adresse abfragen */
  addressLabel: string | null;
  addressPlaceholder: string;
  addressRequired: boolean;
  /** Bitbucket braucht zusätzlich die E-Mail des Atlassian-Kontos. */
  needsEmail: boolean;
  /** Bitbucket Data Center braucht zusätzlich den Benutzernamen. */
  needsUsername?: boolean;
  tokenHint: string;
  /** So heißen Pull Requests bei diesem Dienst. */
  prName: string;
  prShort: string;
}

export const kindForm: Record<ForgeKind, KindForm> = {
  "git-hub": {
    get addressLabel() {
      return t("forge.git-hub.addressLabel");
    },
    get addressPlaceholder() {
      return t("forge.git-hub.addressPlaceholder");
    },
    addressRequired: false,
    needsEmail: false,
    get tokenHint() {
      return t("forge.git-hub.tokenHint");
    },
    prName: "Pull Requests",
    prShort: "PR",
  },
  gitea: {
    get addressLabel() {
      return t("forge.gitea.addressLabel");
    },
    addressPlaceholder: "https://git.example.org",
    addressRequired: true,
    needsEmail: false,
    get tokenHint() {
      return t("forge.gitea.tokenHint");
    },
    prName: "Pull Requests",
    prShort: "PR",
  },
  gitlab: {
    get addressLabel() {
      return t("forge.gitlab.addressLabel");
    },
    get addressPlaceholder() {
      return t("forge.gitlab.addressPlaceholder");
    },
    addressRequired: false,
    needsEmail: false,
    get tokenHint() {
      return t("forge.gitlab.tokenHint");
    },
    prName: "Merge Requests",
    prShort: "MR",
  },
  bitbucket: {
    addressLabel: null,
    addressPlaceholder: "",
    addressRequired: false,
    needsEmail: true,
    get tokenHint() {
      return t("forge.bitbucket.tokenHint");
    },
    prName: "Pull Requests",
    prShort: "PR",
  },
  "bitbucket-server": {
    get addressLabel() {
      return t("forge.bitbucket-server.addressLabel");
    },
    get addressPlaceholder() {
      return t("forge.bitbucket-server.addressPlaceholder");
    },
    addressRequired: true,
    needsEmail: false,
    needsUsername: true,
    get tokenHint() {
      return t("forge.bitbucket-server.tokenHint");
    },
    prName: "Pull Requests",
    prShort: "PR",
  },
  "azure-devops": {
    get addressLabel() {
      return t("forge.azure-devops.addressLabel");
    },
    get addressPlaceholder() {
      return t("forge.azure-devops.addressPlaceholder");
    },
    addressRequired: true,
    needsEmail: false,
    get tokenHint() {
      return t("forge.azure-devops.tokenHint");
    },
    prName: "Pull Requests",
    prShort: "PR",
  },
};

export const forge = {
  accounts: () => invoke<Account[]>("forge_accounts"),
  addAccount: (kind: ForgeKind, baseUrl: string | null, username: string | null, token: string) =>
    invoke<{ account: Account; user: ForgeUser }>("forge_add_account", { kind, baseUrl, username, token }),
  removeAccount: (id: string) => invoke<void>("forge_remove_account", { id }),
  repos: (accountId: string, limit = LIST_STEP) => invoke<Listing<ForgeRepo>>("forge_repos", { accountId, limit }),
  pullRequests: (accountId: string, repo: string, state: PrState = "open", limit = LIST_STEP) =>
    invoke<Listing<PullRequest>>("forge_pull_requests", { accountId, repo, state, limit }),
  createPullRequest: (accountId: string, repo: string, pr: NewPullRequest) =>
    invoke<PullRequest>("forge_create_pull_request", { accountId, repo, pr }),
  prDetail: (accountId: string, repo: string, number: number) =>
    invoke<PullRequestDetail>("forge_pr_detail", { accountId, repo, number }),
  prComment: (accountId: string, repo: string, number: number, body: string) =>
    invoke<void>("forge_pr_comment", { accountId, repo, number, body }),
  prMerge: (accountId: string, repo: string, number: number, method: MergeMethod) =>
    invoke<void>("forge_pr_merge", { accountId, repo, number, method }),
  issues: (accountId: string, repo: string, limit = LIST_STEP) =>
    invoke<Listing<Issue>>("forge_issues", { accountId, repo, limit }),
  createIssue: (accountId: string, repo: string, title: string, body: string, labels: string[]) =>
    invoke<Issue>("forge_create_issue", { accountId, repo, title, body, labels }),
  cloneRepo: (accountId: string, cloneUrl: string, destination: string, registerProject: boolean) =>
    invoke<{ id: string; path: string; name: string } | null>("forge_clone_repo", {
      accountId,
      cloneUrl,
      destination,
      registerProject,
    }),
};
