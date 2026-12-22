import type { LinkedIssue } from "$lib/flow";

/**
 * Hält ein aus der Repo-Pflege (Triage) übergebenes Issue fest, bis
 * `Sitzungen → Feature bauen` es übernimmt (ADR-0032).
 */
class PendingIssueStore {
  current = $state<{ repo: string; issue: LinkedIssue } | null>(null);

  set(repo: string, issue: LinkedIssue) {
    this.current = { repo, issue };
  }

  take(repo: string): LinkedIssue | null {
    if (!this.current || this.current.repo !== repo) return null;
    const issue = this.current.issue;
    this.current = null;
    return issue;
  }
}

export const pendingIssue = new PendingIssueStore();
