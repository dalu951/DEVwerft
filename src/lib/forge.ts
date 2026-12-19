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
    addressLabel: "Adresse (nur GitHub Enterprise)",
    addressPlaceholder: "leer lassen für github.com",
    addressRequired: false,
    needsEmail: false,
    tokenHint: "Persönliches Zugangstoken mit Zugriff auf Repositories und Pull Requests.",
    prName: "Pull Requests",
    prShort: "PR",
  },
  gitea: {
    addressLabel: "Adresse der Instanz",
    addressPlaceholder: "https://git.example.org",
    addressRequired: true,
    needsEmail: false,
    tokenHint: "Zugangstoken aus den Einstellungen deiner Instanz (Repository und Benutzer lesen/schreiben).",
    prName: "Pull Requests",
    prShort: "PR",
  },
  gitlab: {
    addressLabel: "Adresse (nur eigene GitLab-Instanz)",
    addressPlaceholder: "leer lassen für gitlab.com",
    addressRequired: false,
    needsEmail: false,
    tokenHint: "Persönliches Zugangstoken mit dem Bereich „api“.",
    prName: "Merge Requests",
    prShort: "MR",
  },
  bitbucket: {
    addressLabel: null,
    addressPlaceholder: "",
    addressRequired: false,
    needsEmail: true,
    tokenHint: "API-Token deines Atlassian-Kontos mit Lese- und Schreibrechten für Repositories und Pull Requests.",
    prName: "Pull Requests",
    prShort: "PR",
  },
  "bitbucket-server": {
    addressLabel: "Adresse der Instanz",
    addressPlaceholder: "https://bitbucket.firma.de",
    addressRequired: true,
    needsEmail: false,
    needsUsername: true,
    tokenHint: "HTTP-Zugangstoken aus deinem Profil (Projekte und Repositories: Schreiben).",
    prName: "Pull Requests",
    prShort: "PR",
  },
  "azure-devops": {
    addressLabel: "Adresse der Organisation",
    addressPlaceholder: "https://dev.azure.com/deine-organisation",
    addressRequired: true,
    needsEmail: false,
    tokenHint: "Persönliches Zugangstoken (PAT) mit den Bereichen „Code: Lesen und Schreiben“ und „Work Items: Lesen und Schreiben“.",
    prName: "Pull Requests",
    prShort: "PR",
  },
};

export const forge = {
  accounts: () => invoke<Account[]>("forge_accounts"),
  addAccount: (kind: ForgeKind, baseUrl: string | null, username: string | null, token: string) =>
    invoke<{ account: Account; user: ForgeUser }>("forge_add_account", { kind, baseUrl, username, token }),
  removeAccount: (id: string) => invoke<void>("forge_remove_account", { id }),
  repos: (accountId: string) => invoke<ForgeRepo[]>("forge_repos", { accountId }),
  pullRequests: (accountId: string, repo: string, state: PrState = "open") =>
    invoke<PullRequest[]>("forge_pull_requests", { accountId, repo, state }),
  createPullRequest: (accountId: string, repo: string, pr: NewPullRequest) =>
    invoke<PullRequest>("forge_create_pull_request", { accountId, repo, pr }),
};
