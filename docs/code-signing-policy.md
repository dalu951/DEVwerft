# Code signing policy

**Status (December 2026):** Windows builds of DEVwerft are not signed with a publisher certificate
yet, so Windows warns you when you install them. We intend to apply to the
[SignPath Foundation](https://signpath.org), which signs open source projects free of charge. Until a
release says otherwise on its download page, treat it as unsigned.

Once the project is accepted, this applies to signed Windows releases:

> Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
> [SignPath Foundation](https://signpath.org)

## What is signed

- Only the DEVwerft program and its Windows installers (`.exe`, `.msi`), built from the source code in
  this repository.
- Only builds made by the public workflow
  [`release.yml`](../.github/workflows/release.yml) on GitHub-hosted runners, from a version tag.
- Never builds from someone's own computer and never programs from other projects. The coding agents
  DEVwerft works with are not part of the installer.

## Roles

| Role | Who |
|---|---|
| Authors and reviewers | [@dalu951](https://github.com/dalu951) |
| Approver of every signing request | [@dalu951](https://github.com/dalu951) |

- Changes from anyone else come in as a pull request and are reviewed before they are merged.
- Every release needs a manual approval before it is signed.
- Everyone in these roles must use multi-factor authentication for GitHub and SignPath.

## Privacy

DEVwerft has no telemetry and no server of its own. It does connect to other services, for example to
look for updates. The [privacy page](handbuch/en/10-datenschutz.md) lists every connection and how to
turn it off.

## Uninstalling

Uninstall DEVwerft in the Windows settings under “Apps”. What stays on your computer is described on
the [privacy page](handbuch/en/10-datenschutz.md).

## Reporting a problem

If you think a signed file is not what it claims to be, report it as described in
[SECURITY.md](../SECURITY.md).

---

*Auf Deutsch: DEVwerft ist unter Windows noch nicht mit einem Herstellerzertifikat signiert. Diese
Richtlinie beschreibt, was signiert wird, wer es freigibt und was dabei gilt, sobald das Projekt bei
SignPath aufgenommen ist.*
