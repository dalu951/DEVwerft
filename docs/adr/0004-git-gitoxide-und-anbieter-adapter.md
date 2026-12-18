# ADR-0004: Lokales Git über eine eigene Schnittstelle, vorerst mit libgit2

- **Status:** angenommen (2026-12-18), ersetzt die erste Fassung vom selben Tag
- **Kontext:** Devwerft braucht Status, Diff, Bereitstellen, Commit und Branch-Wechsel. gitoxide (gix 0.91) kann lesen und Status sehr gut, das Bereitstellen und Schreiben des Index ist aber noch Low-Level-Arbeit.
- **Optionen:** gitoxide für alles · libgit2 (git2) für alles · gemischt · Git-Kommandozeile aufrufen
- **Entscheidung:** Der Kern bietet eine eigene Schnittstelle (`devwerft_core::git::Repo`). Umgesetzt wird sie vorerst vollständig mit git2 0.21 (libgit2 statisch eingebunden, ohne OpenSSL). Sobald gitoxide Index und Commit komfortabel unterstützt, wird umgestellt, ohne dass Aufrufer sich ändern.
- **Folgen:** Ausgereifte, vollständige Funktionen ab sofort. libgit2 ist C-Code, daher etwas längere Builds. Netzwerkoperationen (fetch, push) kommen getrennt mit den Anbieter-Adaptern. Jeder Git-Dienst (GitHub, GitLab, Gitea/Forgejo, Bitbucket, Azure DevOps, selbstgehostet) ist ein Adapter hinter einem gemeinsamen Rust-Trait.
