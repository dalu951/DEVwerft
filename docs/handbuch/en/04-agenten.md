# Working with agents

Under **Sessions** you give tasks directly to agents. There are three ways of working.

## Build a feature

The guided way for everything that is meant to stay. Describe what you want, and DEVwerft takes the same steps every time:

1. **Prepare:** A separate branch, so your main state stays clean.
2. **Plan:** The agent reads the code and plans without changing anything.
3. **Tests first:** It writes tests that still fail.
4. **Implement:** It builds until all checks are green.
5. **Review:** It reads its own changes critically and fixes mistakes.
6. **Final check:** DEVwerft checks once more itself, including for passwords in the code.
7. **Deliver:** Commit and, if you want, push and pull request.

The task can also come from the roadmap or from an open issue. For larger plans, turn on research: DEVwerft then first finds out what is needed and schedules big things into the roadmap.

If the agent deletes or skips tests along the way, DEVwerft asks it about that once. If it stays that way, you see the hint in the flow and in the pull request. With “At the end, use small faults to check whether the tests are any good”, small faults go into a copy during the final check. If no test notices them, the agent improves the tests once. This takes up to 10 minutes longer.

### Stopping and time limit

“Stop” ends the agent and everything it started, including running tests. This takes a few seconds at most. Whatever has been changed so far stays on the branch.

If a test run or build does not finish, DEVwerft ends it after 30 minutes, shows “did not finish” and has the agent fix it. If your checks always take longer, raise the “Time limit for checks” under **Setup**.

### Your computer stays awake

While agents are working or a build is scheduled in “My product”, your computer does not go to sleep on its own. The screen still turns off. Once they have all finished or are waiting for you, your usual setting applies again.

- **On battery** the computer may go to sleep, so the battery does not run empty. Plug it in for long work.
- **If you close the lid** or put the computer to sleep yourself, it usually sleeps anyway. Work then rests until it is awake again. If the agent breaks off, go on with “Continue”.
- **During a pause at a usage limit** it may sleep, too. Work goes on once it is awake again.
- **If you start an agent in the terminal yourself,** the computer does not stay awake for it.

You can turn this off under **Setup** with “Keep the computer awake while working”. It also shows whether it applies right now.

### When something is hidden in the issue

Issues can contain text that the Git service does not show. Strangers use this to secretly give agents instructions. DEVwerft removes such passages before the agent receives the issue. “1 hidden passage removed” shows you what was there. It is often harmless, such as a note from a template. DEVwerft does not judge visible text: read an issue from a stranger before you have it built.

## Free session

For questions, experiments and small changes. You write, the agent answers and works. Follow-ups go into the same session.

“Freedom” sets what it may do:

- **Read only:** It looks around and changes nothing.
- **Careful:** It edits files but runs no commands.
- **Autonomous:** It also runs commands. Codex already does so at “Careful”, but only inside the project. With “Ask me questions” it asks first.

In “Autonomous”, Claude Code has Anthropic check every command. That does not work with your own model, so DEVwerft's protection contains the commands instead. This needs a special form of protection, which so far exists only on Linux, and not on every system there: Ubuntu 24.04, for example, blocks it by default. If it is missing or turned off, a note appears under “Freedom” before you start. Claude Code then only edits files, or asks you before each command.

Gemini CLI asks before every change to build files such as `package.json`. Without “Ask me questions”, DEVwerft allows this for files in your project; otherwise you decide.

In “Read only” and “Careful”, OpenCode changes nothing outside your project, whether you use version 1 or 2. In “Careful” it also leaves its own settings in the project alone. Plugins and MCP servers are the exception: they do not follow the autonomy level.

With “Ask me questions”, every agent asks instead of silently giving up when something goes beyond that level. You answer in the session or on your [phone](09-handy.md). Gemini CLI and OpenCode 1 only ask for approvals and have no questions of their own. For OpenCode you need version 2 for that. When OpenCode 1 may ask, it also works without helper agents.

If a question means nothing to you, click the circled ? next to it. Your agent then explains without technical terms what it is about, what each option means and what might suit you. This is a short task of its own and counts towards your usage. Nothing gets selected, and you can reread the explanation until you quit DEVwerft. It works on the phone too if you allowed remote control. Approvals don't have the ?.

If asking fails for an agent, it carries on without questions and leaves out what it may not do. A note in the session tells you.

With “Ask me questions”, Codex also reports how much of your quota is left. After the first task you see the percentage left below the agent selection, and the time from which the provider counts afresh. With your own model this is not shown.

Kimi Code needs at least version 2.11 for “Read only”. With it, you can also choose it for “Build a feature” and “My product”. If you allow it more in the middle of a conversation, it starts a new one and is told what was said so far. It then reads files again.

### Gemini CLI with a personal Google account

Since June 18, 2026, Google no longer lets Gemini CLI work with personal accounts, not even with Google AI Pro or Ultra. Company accounts with Gemini Code Assist Standard or Enterprise are not affected. You have two options, both also shown under **Setup** next to Gemini CLI:

- **Antigravity CLI** is Google's successor and takes your Google account. [Install it](https://antigravity.google/docs/install/?tab=cli) and sign in once in the terminal with `agy login`, on Linux with `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true agy login` and on Windows in PowerShell with `$env:AGY_CLI_FORCE_FILE_TOKEN_STORAGE='true'; agy login`. Otherwise the sign-in is kept in the keychain there, and a protected agent cannot reach it. `agy plugin import gemini` brings your Gemini CLI settings along.
- **API key:** Start `gemini` in the terminal, enter `/auth` and choose “Use Gemini API Key”. Google then bills by usage.

Google expressly allows starting Antigravity CLI from programs like DEVwerft, also unattended. Even so, someone in Google's forum reports a suspension after such runs, and the cause is open. According to Google, a suspension only affects Antigravity, not the rest of your Google account. To be on the safe side, use an API key.

If you have set Antigravity CLI to run commands without asking, DEVwerft cannot change that for “Ask me questions”. The agent then works without asking and leaves out what it may not do.

### Steering the agent while it works

Did you think of something while the agent is still busy? Just keep writing, there is no need to stop it.

- **Queue:** The message waits under “Up next” and goes out as soon as the agent has finished the current task. Up to 20 messages can wait, with images and files too. The arrows change the order, “Edit” brings a message back into the text field, ✕ removes it.
- **Tell it now:** The agent reads it after its next step and takes it into account right away. Use this to change course when it is heading the wrong way. So far only Claude Code can do this, and only without attachments.

If a task fails or you stop it, nothing continues on its own. The messages are then listed under “Still waiting”, even after restarting DEVwerft. “Send now” continues with the first one.

Each queued message counts as its own task. When your budget is used up, it waits until you choose “Send now” and agree.

### Going back and branching off

If a task went wrong, simply go back. Before every task DEVwerft records all files of your project, including new ones and ones you have not saved in Git yet. “Back to here” then appears below the task. You first see which files change, and you have two options:

- **Reset files:** The files are exactly as they were before this task. The session continues, and the agent is told with your next message.
- **New session from here:** The agent only knows what came before this task. The text field holds a summary, ending with your task from back then. Change it and start. With “Reset the files, too” you try again differently from the same starting point.

Anything you changed yourself since the task goes back as well. It is not lost: DEVwerft records the current state first, and “Undo” in the session brings it back.

This stays as it is:

- **Commits and branch.** If the agent has already committed, what was taken back shows up as a change under **Code → Git**.
- **Files that Git ignores,** such as `.env` or installed packages, plus submodules and single files over 100 MB.
- **Your product's data.** If it has its own database, go back in [My product](02-mein-produkt.md) instead, where code, data and plan match.

You cannot go back while an agent is working in the project. When you permanently delete a session from the trash, its recorded states disappear too. “Build a feature”, “Parallel” and tasks from your phone do not have them. Attach images and files from back then again in the new session.

## Attaching images and files

A picture often shows faster what you mean: a screenshot of the error, a sketch or a list as a file. In “Build a feature”, in the free session and in [My product](02-mein-produkt.md) you attach them like this:

- **Paste:** Copy a screenshot or file and paste it into the text field with Ctrl+V, on a Mac with Cmd+V.
- **Drag:** Drag files from your file manager onto the text field.
- **Choose:** Click “Attach file”.

You can attach up to 10 files of 25 MB each. Agents understand text, PDF and images best. Save a Word or Excel file as PDF first.

**Not every model can see images.** DEVwerft then tells you before the start. You can still go ahead, but the agent only gets the file name. In that case, describe what the picture shows. For your own model, DEVwerft finds out with a sample image.

Attachments are kept as copies in the app folder and are not added to your project by themselves. If an image should become part of the project, say so in the task. When you remove the entry, they stay with it in the trash. Only when you delete it there for good are its attachments gone too.

## Dictating tasks

Below the fields for tasks, wishes and notes you find the button “Dictate”. The first time, you download a speech model for it:

- **Fast** (264 MB) is good enough for most tasks and quick on any recent computer.
- **Accurate** (574 MB) makes fewer mistakes, but takes about five times as long to turn speech into text.

After that it works without internet:

1. Click “Dictate” and speak. The first time, your system may ask whether DEVwerft may use the microphone.
2. Click “Done speaking”. Shortly after, the text appears where the cursor was.
3. Read it, improve it and send it yourself. Nothing starts on its own.

DEVwerft understands German and English. You choose the language next to the recording. A recording lasts five minutes at most. It stays in memory and is gone once it has been turned into text. Under **Agents → Models** you change or delete the speech model. On your phone, you dictate with your device's keyboard.

## When DEVwerft asks whether you trust a project

Some projects come with files that agents load or run on their own: settings with automatic commands, MCP servers, plugins and skills. In someone else's project they can contain something harmful. That is why no agent starts before you have seen them.

- DEVwerft shows you each file and what it starts. “View content” opens the text. If you know where the project comes from, choose “Approve”, otherwise “Do not approve”.
- If any of it changes later, for example through a pull or merge, DEVwerft asks again. “View change” shows you what is different.
- Work in the background waits as well. The project overview then shows a note with “View”.
- What you set up in DEVwerft yourself, such as an MCP server, does not need another approval.

Approving does not replace reading: DEVwerft tells you that something is new, not whether it is harmless. It does not ask about instructions such as `AGENTS.md`.

## Parallel

Several agents work on different tasks at the same time. Each gets its own copy of the project, your folder stays untouched. You take over finished work with one click. If two of them changed the same place, decide yourself with “Choose a resolution” or let an agent do it with “Let the agent resolve it”. Your project stays unchanged until you merge the work afterwards.

Sometimes an agent considers a conflict resolved although conflict markers such as `<<<<<<<` are still in a file. DEVwerft then merges nothing and shows you the places. With “Let the agent clean up” the agent fixes them. If the markers belong there, for example in a sample, choose “It is intended, continue”.

If your project folder still has unsaved changes, for example because you went back in a session, DEVwerft asks before merging. “Save and merge” turns them into their own commit and then brings in the agent's work.

In the project folder itself, “Build a feature” needs the space to itself, and so does “My product”. If an agent is already working there, DEVwerft tells you which one. If you want more to happen at once, use “Parallel”.

### So everyone can start right away

A new copy contains only what is in Git. Packages and files such as `.env` are missing. Set this once per project under “Prepare new working copies”. “Use suggestion” takes what DEVwerft found in the project, “Customize” lets you decide:

- **Setup command:** runs once in every new copy before the agent starts, for example `npm ci`. It runs with the same protection as your agents.
- **Files to copy:** for example `.env`. The agent can read them, but they do not end up in commits. If an agent committed them anyway, DEVwerft merges nothing and offers “Take out and merge”.
- **Location:** where the copies are stored.

Every copy gets its own port, so two agents can run the same web app at the same time. If the port is fixed in the code, the agent has to change it when starting the app.

Under “Starting from” you choose the branch an agent builds on. You can merge the work when your project is on that branch.

### Disk space

Installed packages take up a lot of space. DEVwerft shows how much the copies use and deletes packages and build output with one click. The work stays, and setup runs again before the next task.

## Project lead

Under **Project lead** you write in your own words what should be built or changed. The lead looks at your project, answers you and gives the work to pins. A pin is an agent of its own with a clear order. You can keep writing at any time, even while work is going on.

Each pin works in its own copy of the project. DEVwerft checks the result, has failures fixed and then takes it over into your project. When all are finished, the lead reads the reports and tells you what is done. If something is still missing, it starts further pins by itself up to three times.

### No file twice

Up to ten pins work at once. Each one owns certain files and folders. DEVwerft starts a pin only when nobody else is working on them. If it needs some of them, it waits, and you see for whom. If a pin changes someone else's file anyway, DEVwerft puts it back. If the other pin has already finished, the pin also gets its work and can build on it. If you work on the same files yourself at the same time, there can be a conflict as usual. The pin then resolves it.

### What pins may do

Under “Agent and permissions” you choose the agent and decide:

- **What pins may do:** only edit files, or also run commands.
- **Take over checked work without asking:** If this is off, finished work waits for “Take over”.
- **Then push to the Git service:** The branch goes to your Git service after every takeover.
- **Continue by itself after a usage limit:** This is on at first.

“Allow everything” switches on commands, taking over and pushing at once. Your budget, the isolation and the checks still apply.

### When a pin gets stuck

The card says why. A message to the pin gives it a hint, and it tries again. “Try again” also works without one. “Drop” deletes its work. If there are unsaved changes in your project folder, “Save changes and take over” helps.

When your agent reaches its usage limit, the pins take a break. Each one shows when it continues by itself. If the agent names no time, that is in an hour. This happens once per pin, and only while your budget lasts. DEVwerft has to be running then; a restart in between does no harm. “Never mind” takes it back for one pin, “Stop everything” for all. “Continue” carries on right away. Some subscriptions only allow work while you are present. Then the pins wait for you.

If you close DEVwerft while pins are working, they rest afterwards. Their work is kept, and “Continue all” carries on from there. The conversation and the pins are not part of the backup.

## When work is interrupted

Below the work you then see why it stopped and how it can continue. This applies to “Build a feature”, free sessions and parallel agents.

### Usage limit reached

Subscriptions allow only a certain amount of work within a few hours. When it is used up, DEVwerft shows from when your agent accepts tasks again, provided the agent says so. The choice is yours:

- **Continue by itself:** DEVwerft continues at the time shown, or in an hour if the agent names none. This happens once, and only while your budget lasts. DEVwerft has to be running then. If another agent is working in the project at that moment, it continues right afterwards. If it does not work out, the reason is listed under **Waiting for you**. “Never mind” takes it back.
- **Continue now:** for example after you have raised your allowance.

Some subscriptions only allow work while you are present, for example Kimi's. Then there is no continuing by itself, and DEVwerft gives the reason. See [Accounts](08-anpassen.md) for more.

### DEVwerft was closed

The next time you start DEVwerft, **Waiting for you** lists what was interrupted, even if the agent was waiting for your answer. “Open” takes you there, then choose “Continue now”. The old approval no longer counts; the agent asks again if it needs to. “My product” continues by itself. You find a feature under “Recent runs”. Finished steps stay finished, only the one in progress starts over. If you have changed files in the meantime, DEVwerft checks them again first. Research before a feature starts from the beginning.

## Everything that is waiting for you

At the very top of the sidebar you find **Waiting for you**, with a number as soon as there is something. It lists, from all projects:

- **Questions and approvals:** Work stands still here until you do something. Answer questions from a session with “Answer here”. For everything else, “Open” takes you there.
- **Red CI and reviewed pull requests** whose result you have not sent yet.
- **Interrupted work**, for example because DEVwerft was closed or a usage limit was reached.
- **Finished work**, including a local model that has been downloaded and checked. It disappears once you have opened it, or with “Done with it”.
- **Suggestions** for automations when you keep asking for the same thing. They never notify you. More under [Your own automations](07-pflege.md).

If now is not a good time, choose “In an hour” or “Tomorrow morning”. What you postponed is at the bottom of the list.

### Your last week

From Monday on, the top of this page shows an overview of the week before, across all projects: what got finished, which sessions, automations and maintenance checks ran, what failed and what it cost. Click a number to get to where it comes from. Not every agent reports costs; the overview then says how many runs they cover.

The overview stays the same all week until you choose “Got it”. After a quiet week it is just one sentence. It is made without an agent, so it costs nothing, and it never notifies you. Under “Notifications” you turn it off with “Show the weekly overview”.

### Notifications

While DEVwerft is not in the foreground, it notifies you on your computer. Under “Notifications” you can turn that off or also send a hint [to your phone](09-handy.md).

## Find earlier work again

**Sessions → History** lists all sessions and runs. Enter a word or sentence you remember and choose “This project” or “All projects”. DEVwerft searches your tasks, the answers and the edited files. It shows entries that contain all words. Text in quotation marks has to appear exactly like that.

A click opens the entry at the match. With “Continue” you carry on in the same session.

### Take over from the terminal

If you worked with an agent directly in the terminal, you find the conversations for this project under “From the terminal”. “Take over” puts a copy into the history. The original stays as it is. If you continue in the terminal afterwards, the new part does not appear in DEVwerft.

### Hand over to another agent

If an agent is stuck or its allowance is used up, choose “Hand over to another agent”. DEVwerft writes a summary: your tasks, the last answer and the state according to Git. Read it and add what is missing, such as a decision from the middle of the conversation. The new agent begins only when you start it.

### Tidy up

- “Remove” puts an entry into the trash. “Restore” brings it back from there.
- Under “Tidy up” you decide whether old entries move to the trash on their own after 30, 90, 180 or 365 days. Without your choice this does not happen. You see beforehand how many there are.
- Only what you delete in the trash yourself is deleted for good. The figures on cost and usage are kept.

## History, usage and budget

- Sessions and runs keep going when you switch to another area. The latest are under “Recent sessions” and “Recent runs”, all of them under **Sessions → History**.
- Under **Agents → Models**, section “Usage”, you see cost and tokens by model, project and day. Only some agents report cost. These are the agent's estimates, not a bill. With a subscription they only show how much of your allowance you use. For your own models you only see tokens.
- With “Edit budget” you set a monthly budget there, for all projects and for the open one, in dollars, in tokens or both. With a subscription or your own models, the token limit fits better.
- Once a budget is used up, no agent starts by itself: no CI repair, no pull request review, no idea search and no further step in “My product”. A run in progress stops before its next step. Its changes so far stay on its branch.
- When you start an agent yourself, DEVwerft asks first. “Start anyway” only covers that one task. It is not available from the phone.
- A step that is already running is not interrupted, so the budget can be exceeded slightly. Codex, Gemini CLI and Antigravity CLI only report tokens, so only the token limit applies to them. Kimi Code reports neither cost nor tokens, so the budget cannot count it.
