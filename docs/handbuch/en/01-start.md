# Install and get going

DEVwerft is a program for your computer. It works with AI helpers that build software, called agents. You say what you would like to have. DEVwerft plans it, has it built, checks the result and looks after it from then on.

## What you need

- A computer with Windows 10 or 11, macOS (Apple silicon or Intel) or Linux. On Linux you need Ubuntu 22.04, Debian 12, Fedora or something newer.
- An internet connection and about 2 GB of free space.
- **An account with an AI provider**, for example Claude or ChatGPT, usually a paid one. With a powerful computer it also works [without an account, using your own model](08-anpassen.md).

That is all you need to prepare. DEVwerft installs Git, Node.js and the agent for you.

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

## What is still missing

DEVwerft checks what your computer already has. If something is missing, the card “What is still missing” appears, in the first-run setup, in **My product** and under **Setup**. It gets you ready in a few minutes:

1. Choose which AI should work for you. It says which account you need.
2. Click “Install for me”. DEVwerft downloads what is missing directly from the makers. You don't need administrator rights, and what is already there stays unchanged.
3. Click the button to sign in and confirm in your browser. If the browser shows a code, paste it into the card.

The three options:

- **Claude Code** needs a paid Claude account (Pro or higher) or an account billed by usage.
- **Codex** needs a paid ChatGPT account (Plus or higher) or an account billed by usage.
- **Your own model, no account** runs on your computer or your own server. You then pick the right one under [Models](08-anpassen.md).

### Does this stay up to date?

Yes. DEVwerft updates Git, Node.js, Claude Code and Codex by itself if it installed them and a new version of the app brings newer ones. This happens in the background, as soon as no agent, terminal or product is running. If a new version does not run on your computer, the old one stays. Under **Setup**, “Installed by DEVwerft” shows the state. DEVwerft never touches what you installed yourself, you update that as usual.

### Prefer to install it yourself

The links are in the card under “Maker’s page”. Then click “Check again”, no restart needed. DEVwerft also understands Kimi Code, OpenCode, Gemini CLI, Antigravity CLI and Qwen Code. Each provider explains how to install theirs. With a personal Google account, use [Antigravity CLI](04-agenten.md): Gemini CLI no longer works with it.

## The first start

On first start DEVwerft takes you through four short steps:

1. **Language:** German or English.
2. **Your agents:** DEVwerft looks for what is installed and fetches what is missing with one click. If you already have agents, click “Set up everything”.
3. **Your first project:** Choose “I have an idea” if you want something new, or add an existing folder.
4. **All set:** Here you can also connect a Git service, your own models or your phone. You can do that later too.

You can skip any step. You can run the first-run setup again at any time under **Setup**.

## Simple view or all tools

If you start with an idea, you only see the areas you need for it: **Waiting for you**, **My product**, **Overview**, **Design**, **Backup**, **Setup** and this handbook. At the bottom left, “Show all tools” switches over and “Simple view” switches back.

All tools fit into 14 entries at most. These hold several areas, and you switch between them with the tabs at the top:

| Entry | Tabs |
|---|---|
| **Sessions** | **Sessions**, **History** |
| **Plan** | **Roadmap**, **Ideas** |
| **Code** | **Files**, **Review**, **Git**, **Terminal** |
| **Care** | **Repo care**, **Automations** |
| **Agents** | **Models**, **Skills**, **MCP servers**, **Learned** |
| **Connections** | **Services**, **Phone** |

In this handbook, **Code → Git** means the entry “Code”, tab “Git”. An entry opens the tab you last used there. The command palette (Ctrl+K, on a Mac ⌘K) takes you straight to any area. **New project** is in the project menu at the top left.

Continue with [My product](02-mein-produkt.md).
