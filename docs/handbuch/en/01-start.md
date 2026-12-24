# Install and get going

DEVwerft is a program for your computer. It works with AI helpers that build software, called agents. You say what you would like to have. DEVwerft plans it, has it built, checks the result and looks after it from then on.

## What you need

- A computer with Windows 10 or 11, macOS (Apple silicon or Intel) or Linux. On Linux you need Ubuntu 22.04, Debian 12, Fedora or something newer.
- **Node.js** version 18 or newer, free from `nodejs.org`. DEVwerft uses it to set up the agents.
- **Git**, free from `git-scm.com`. It saves every finished step.
- **At least one agent**, for example Claude Code or Codex. You usually need an account with the provider, often a paid one.

## Install DEVwerft

Download the file for your system from the release page: `github.com/dalu951/devwerft/releases`.

- **Windows:** Open the file ending in `-setup.exe` and follow the steps.
- **macOS:** Open the `.dmg` and drag DEVwerft into the Applications folder.
- **Ubuntu and Debian:** Open the `.deb` with your software manager, or type `sudo apt install ./` followed by the file name in a terminal.
- **Fedora and openSUSE:** Install the `.rpm`.
- **Other Linux systems:** Make the `.AppImage` executable in the file properties and open it.

### If your computer warns you

As long as a version is not signed with a publisher certificate, Windows and macOS warn you on first start. The release page says for each version whether that is the case. Only download DEVwerft from there.

- **Windows:** Click “More info”, then “Run anyway”.
- **macOS:** Try to open DEVwerft once. Then open System Settings, “Privacy & Security”, scroll down and click “Open Anyway”.

### Is the file genuine?

From version 0.1.3 on, the release page offers proofs next to the packages. They let you check whether your file is undamaged, whether it was really built from DEVwerft's source code and which third-party components it contains. You don't have to do this. If you want to, the link “guide” on the release page takes you through the steps.

## Install an agent

DEVwerft does not come with an agent of its own. Claude Code is the easiest way to start:

1. Open a terminal. On Windows it is called “PowerShell”, on a Mac “Terminal”.
2. Paste the command for your system and press Enter.
3. Then type `claude`, press Enter and sign in in your browser.

macOS and Linux:

```
curl -fsSL https://claude.ai/install.sh | bash
```

Windows (PowerShell):

```
irm https://claude.ai/install.ps1 | iex
```

Claude Code needs a paid Claude account or a Console account. DEVwerft also understands Codex, Kimi Code, OpenCode, Gemini CLI, Antigravity CLI and Qwen Code. Each provider explains how to install theirs. With a personal Google account, use [Antigravity CLI](04-agenten.md): Gemini CLI no longer works with it. You can also use [a model on your computer or your own server](08-anpassen.md), without an account with the provider.

## The first start

On first start DEVwerft takes you through four short steps:

1. **Language:** German or English.
2. **Your agents:** DEVwerft looks for what is installed. Click “Set up everything”.
3. **Your first project:** Choose “I have an idea” if you want something new, or add an existing folder.
4. **All set:** Here you can also connect a Git service, your own models or your phone. You can do that later too.

You can skip any step. You can run the first-run setup again at any time under **Setup**.

## Simple view or all tools

If you start with an idea, you only see the areas you need for it: **Waiting for you**, **My product**, **Overview**, **Design**, **Backup**, **Setup** and this handbook. At the bottom left, “Show all tools” switches over and “Simple view” switches back.

Continue with [My product](02-mein-produkt.md).
