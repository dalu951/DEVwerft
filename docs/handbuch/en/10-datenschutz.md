# Privacy

DEVwerft has no server of its own, no account and no telemetry. Your projects and data stay on your computer.

## Where things are kept

- **Your projects** are in the folders you chose.
- **Credentials** such as tokens and keys are kept only in your operating system's keychain.
- **Settings, history and usage** are in the app folder `dev.devwerft.app`.
- **What you remove from the history** stays there in the trash until you delete it for good under **History**. For the search, DEVwerft keeps an index in the cache folder that only your user account can read.
- **Attachments** to tasks are kept there in the folder `anhaenge` until you delete the entry in the trash for good.
- **The error log** is there in the folder `diagnose`, limited to about 250 KB. It holds the time and kind of errors, but no keys, tasks or folders. DEVwerft never sends it.
- **Copies of the entries** in products with a database are there in the folder `produktdaten`, unencrypted and readable only by your user. At most 30 per product are kept, even after you stop looking after it.
- **Files such as `.env`** that you give to parallel agents are kept as a copy in their working copy until you merge or discard it.
- **Backups** of your projects are kept there too, until you choose another folder under **Backup**.

You find the app folder here:

- Windows: `%APPDATA%\dev.devwerft.app`, working copies of parallel agents and the error log under `%LOCALAPPDATA%\dev.devwerft.app`
- macOS: `~/Library/Application Support/dev.devwerft.app`
- Linux: `~/.config/dev.devwerft.app` and `~/.local/share/dev.devwerft.app`

## What DEVwerft connects to

- **Your agent and its model:** The agent sends your tasks with their attachments and the parts of the project it reads to its provider. The provider's rules apply. With your own model, everything stays on the server you enter. “Check model” only sends fixed sample text and a sample image there.
- **Setup and building blocks:** Setting up agents and building loads packages from public registries, for example npm.
- **Ollama and GitHub:** Only if you set up a model on your computer. The model comes from Ollama's library, the program for it from GitHub. What you write to the model stays on your computer.
- **Hugging Face:** Only if you download a speech model for dictation. Your recordings never leave the computer and are not saved either.
- **Git services:** Only the ones you connect. Mirrors send your commits there once you turn them on.
- **Netlify or your web space:** Only when you publish your product. The finished files of the page are sent, and anyone with the address can see them afterwards.
- **Your database on the internet:** Only when you click “It is mine, have a look” before publishing. DEVwerft then asks what a stranger could see and keeps only the names of the fields.
- **Your published product:** DEVwerft opens it regularly to notice outages. In “My product” you switch this off under “What I watch”.
- **Your domain's registry:** Only when you have the expiry date watched. Once a day it learns the name of the domain. Which registry is responsible is listed in a directory run by IANA.
- **osv.dev:** To look for vulnerabilities, the names and versions of the packages used are sent there, never your code. “My product” does this during the check and daily afterwards. Otherwise it only happens when you start the check or turn it on.
- **Google:** Only if you have a browser for trying things out downloaded in “My product”. During the trial itself, the browser loads whatever your product includes from the web.
- **GitHub:** Looking for DEVwerft updates. You can turn this off at the bottom left.
- **Relay servers for your phone:** Only if you pair a phone, and only encrypted.
- **Google, on the phone:** On Android, a Google component reads the QR code for pairing. The picture stays on the phone, but Google receives technical details about the device and the scanner. Pairing by text works without it.
- **ntfy:** Only if you turn on hints for your phone. It always receives the same sentence, no project and no task. The service does see when a hint arrives and from which internet address.
- **MCP servers and Ludmanager:** Only if you set them up.

## What DEVwerft does with the agents

Where an agent allows it, DEVwerft turns off its usage statistics: always for Kimi Code, Gemini CLI and Qwen Code, and for Claude Code when you use your own model. For Antigravity CLI this only works with “Ask me questions”. To turn them off completely, do it yourself: enter `/config` in Antigravity CLI and switch off `Enable Telemetry`.

## What agents see on your computer

Agents work in isolation. They see your project, the tools for building and their own login. Passwords, keys and other folders stay invisible to them. There is nothing to set up.

- **Setup** shows under “Protection for your computer” whether the protection is active. You can also allow more folders there or turn it off for a project.
- On Windows it says “Partly protected”: agents do not get credentials from the environment, but they could read your folders.
- The protection covers files, not the internet. An agent can read and send whatever is in the project, including an `.env` file with passwords.
- Commands you start yourself in the terminal run without this protection.

## Remove everything

Uninstall DEVwerft like any other program and delete the app folder. This also removes backups that are still in it. It is best to remove credentials first, in DEVwerft under **Services**, **Models** and **MCP servers**. Your projects stay. On Windows, local models and speech models are in the second folder named above. The easiest way is to delete them first under **Models**.
