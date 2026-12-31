# Troubleshooting

## No agent found

- Open **Setup**. The card “What is still missing” shows what your computer needs and installs it with one click.
- If you have just installed something yourself, click “Check again”. If that doesn't help, restart DEVwerft.

## The installation does not work

- **No internet:** Check the connection and click “Install for me” again. What has been downloaded is kept.
- **The download arrives damaged or the folder is blocked:** Usually a virus scanner or a company network is behind it. Then install what is missing from the maker's page, the links are in the card.
- **The sign-in is stuck:** Click “The browser did not open?”. If the browser shows a code, paste it into the card.

## The agent shows “Needs you”

The reason is shown below the agent. Usually Node.js is missing or older than version 18. Under **Setup**, “Install for me” fetches a suitable version.

## “Installed by DEVwerft” says a version does not run

DEVwerft tried a newer version and it does not start on your computer. The previous one keeps working, you don't need to do anything. If you changed something, for example in your virus scanner, click “Try again”.

## The agent stops right away

- Check under **Setup** whether the sign-in is missing. For agents other than Claude Code and Codex, open the agent once in a terminal and sign in there.
- Your quota with the provider may be used up. “My product” then continues by itself, sessions you start again later.
- If the version under **Setup** is marked “untested”, look for a DEVwerft update. The agent may be newer than DEVwerft knows.

## The model on my computer does not download or start

- **The download stops:** Click “Download and set up” again. What is already there is not downloaded again.
- **Ollama does not start:** Another program may be using port 21434, or a virus scanner blocks it. Details are in `ollama.log` in DEVwerft's folder `lokale-modelle`.
- **Your graphics card is missing:** Update its driver and click “Look again”.

## My own model forgets everything or produces nonsense

Usually the server's context is too small. Click “Check model” under **Agents → Models**. DEVwerft tells you the right setting.

## Dictation does not understand me

- **No sound:** Check whether the microphone is muted and selected in your system's sound settings. On macOS and Windows you have to allow DEVwerft to use the microphone, in the system settings under privacy.
- **Many mistakes:** Check the chosen language and speak closer to the microphone. The speech model “Accurate” understands more.
- **Takes too long:** Use the speech model “Fast” or dictate in shorter pieces.
- **Processor too old:** Recognition needs a processor with AVX2, which almost all have had since about 2015.

## “My product” is stuck

- Pick one of the two suggestions and click “Try it this way”.
- If neither fits, pick “I have a tip of my own” and write a simple hint, for example what is enough or what may be dropped.
- “Leave it out and continue” goes on without that part. You can wish for it again later.

## I don't like the result any more

Open **My product** and choose an earlier one under “Saved states”. Code, data and plan go back together. In other projects, **Code → Git** shows the history of all commits and **Backup** shows earlier versions.

## Without a mouse or with a screen reader

You can use DEVwerft with the keyboard alone: Tab moves on, Shift+Tab moves back, Enter activates. The command palette is the fastest way, with Ctrl+K, or Cmd+K on a Mac. On Linux, Orca often takes typed letters for its own commands, so they never reach the text field. Insert+Z turns that off and on again in Orca. If something gets in the way of your screen reader, please report it.

## Credentials can't be saved on Linux

DEVwerft needs a keychain service, for example GNOME Keyring or KWallet. Install and unlock it, then try again.

## The Git service limits requests

Git services allow only a certain number per hour. Wait until the time given; until then DEVwerft does not ask that service again, not even in the background. If you see this often, another program may be using the same account.

## DEVwerft is still there after closing

That is intended while it is building or looking after a product, or while the autopilot is on. You can quit it from its icon in the system tray.

## Updates

DEVwerft announces new versions at the bottom left. “Install” downloads the new version and restarts. If that display is missing, your version has no automatic updates. In that case, download new versions from the release page.

Your projects, products and settings survive every update. A half-finished product carries on building afterwards.

## Some of my data was damaged

After a power cut or with a full disk, one of DEVwerft's files can become unreadable. Only that one area then starts over, everything else stays. The top of the window tells you what is affected. Nothing is deleted: “Where is it?” shows the folder with the old content.

- **Getting it back:** Under **Backup** you load an earlier state of the app data. DEVwerft stores one every day.
- **No agent starts:** If the file held your budget, your models or the protection, DEVwerft waits. Check the settings and click “Got it”.

## Report an AI response

If an agent writes something offensive or dangerous, click “Report AI response” under **Setup**. An empty form on GitHub opens in your browser. Describe there what happened. DEVwerft sends nothing along, and what you submit is visible to everyone.

## Report a problem

If DEVwerft crashed, it shows you an error report the next time it starts. Otherwise you find it under **Setup** with “View error report”.

1. Read the report and delete anything you don't want to share. Keys, tasks and folders have already been removed.
2. “Report on GitHub” copies the report and opens a form in your browser. With “Copy report” you can also pass it on in other ways.
3. Paste the report there and describe what you did, what happened and what you expected.

DEVwerft itself sends nothing. What you submit on GitHub is visible to everyone. Don't include passwords, tokens or private code. Please report security vulnerabilities confidentially, as described in the file SECURITY.md.

## Small glossary

- **Agent:** An AI program that can read and change files and run commands.
- **Branch:** A separate working state next to the main one. Finished work is merged into the main state.
- **CI:** Automatic checks on your Git service.
- **Commit:** A saved state with a short description.
- **Issue:** An entry for a bug or a wish on your Git service.
- **Model:** The language model an agent thinks with.
- **Pull request:** The proposal to merge a branch into the main state.
- **Repository:** A project folder including its Git history.
- **Token:** Two meanings: an access key for a service, or the unit in which models bill text.
