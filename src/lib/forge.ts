import { invoke } from "@tauri-apps/api/core";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/forge/types.rs
export type ForgeKind = "git-hub" | "gitea";
export type PrState = "open" | "closed" | "all";

export interface Account {
  id: string;
  kind: ForgeKind;
  base_url: string | null;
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
};

export const forge = {
  accounts: () => invoke<Account[]>("forge_accounts"),
  addAccount: (kind: ForgeKind, baseUrl: string | null, token: string) =>
    invoke<{ account: Account; user: ForgeUser }>("forge_add_account", { kind, baseUrl, token }),
  removeAccount: (id: string) => invoke<void>("forge_remove_account", { id }),
  repos: (accountId: string) => invoke<ForgeRepo[]>("forge_repos", { accountId }),
  pullRequests: (accountId: string, repo: string, state: PrState = "open") =>
    invoke<PullRequest[]>("forge_pull_requests", { accountId, repo, state }),
  createPullRequest: (accountId: string, repo: string, pr: NewPullRequest) =>
    invoke<PullRequest>("forge_create_pull_request", { accountId, repo, pr }),
};
