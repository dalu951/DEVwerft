/**
 * Übergibt eine vorbereitete Aufgabe (z. B. Konfliktlösung aus Git) an eine
 * freie Sitzung im selben Projekt (ADR-0033).
 */
class PendingTaskStore {
  current = $state<{ repo: string; prompt: string } | null>(null);

  set(repo: string, prompt: string) {
    this.current = { repo, prompt };
  }

  take(repo: string): string | null {
    if (!this.current || this.current.repo !== repo) return null;
    const prompt = this.current.prompt;
    this.current = null;
    return prompt;
  }
}

export const pendingTask = new PendingTaskStore();
