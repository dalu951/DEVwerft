# Repo care: stay up to date and safe

Software ages even if nobody touches it. Under **Care → Repo care** DEVwerft keeps your project in shape.

## What gets looked after

- **Branches:** Finds finished and abandoned ones. You can bring deleted ones back.
- **Dependencies:** Finds new versions of the building blocks. “Update safely” works on a separate branch. This works with Rust, JavaScript, Go, Python, PHP and Ruby.
- **Security:** Compares the building blocks with known vulnerabilities and looks for keys and passwords in the code and in older states.
- **Issues & PRs:** Suggests labels and finds what has been sitting for a long time.
- **Reviews:** An agent reviews incoming pull requests. You decide what gets sent as a comment. Hidden text does not go to the agent but is shown to you. DEVwerft never approves such a pull request on its own. The agent reviews large pull requests in parts, see below.
- **Releases:** Prepares a new version including the list of changes. “Publish” sends it to your Git service. The autopilot can take care of the preparation, see below.
- **Code health:** Shows what has piled up in the code and, if you want, has some of it tidied up, see below.

## Major version jumps

A new major version often no longer fits your code. That is why “Update safely” leaves it out. Under “Dependencies” you find “Migrate …” next to it. This works with Rust, JavaScript and Python.

1. You choose the agent and click “Start migration”.
2. DEVwerft creates a separate copy of the latest state and checks that everything works beforehand. If checks are missing or failing, it ends here without the agent costing anything.
3. The agent reads the upgrade guide and the places where your project uses the package, and plans small steps.
4. DEVwerft raises the version, the agent changes the code. Then all checks run.
5. Finally, it looks for leftovers of the old version.

If the migration is interrupted, for example by “Stop”, a usage limit or because DEVwerft was closed, choose “Continue now”. Finished steps stay, only the one in progress starts over. If the main branch has changed in the meantime, it is brought in first. If it no longer fits the finished steps, the migration starts over and says so. “Discard” deletes the copy and the saved progress.

If all goes well, you click “Propose pull request”. If not, you see why. Either way, your project stays as it was. Checks do not see everything, for example how things look. So try the result before you accept it.

## Large pull requests

If a pull request does not fit into one pass, your agent reviews it in parts and combines the results. Before that, DEVwerft shows how many runs it will take at most and roughly what they cost. Nothing begins until you choose “Start review”, and “Stop” ends it at any time.

- **What was reviewed:** The result lists all reviewed files, and the ones left out with the reason. If something important is missing, DEVwerft does not approve the pull request.
- **Second opinion:** Choose a second agent under “Reviews”. Both review independently, then each says once what it thinks of the other's findings. Where they disagree, you see both sides and decide. This costs at least twice as much.
- **Automatic review:** Without you, DEVwerft only reviews part of a very large pull request and says what is missing. “Review again” covers more.

There is an upper limit by hand too, about one million characters. Anything beyond it is listed as left out.

## Comments in pull requests

If others have commented on your pull request, expand “Comments” below it in the “Reviews” tab. This works with every Git service you connect under **Connections → Services**.

1. Tick what the agent should take care of and start it with the button below. It makes changes in a separate copy and drafts a reply to each comment.
2. Once it says “Waiting for your approval”, use “Show changes” to read what changed in the code. Adjust the replies as you like.
3. With “Approve and send” DEVwerft pushes the changes and posts the replies. Nothing is sent before that. “Discard” deletes both.

- **Reply yourself:** “Reply” and “Mark as resolved” also work without an agent.
- **Checks:** DEVwerft installs your project’s packages in the copy and then runs your tests. Install scripts are skipped, and the waiting period applies to new packages from the pull request. If it says “did not run”, DEVwerft gives the reason. Then look at the changes more closely.
- **Credentials:** If the changes contain any, DEVwerft does not send.
- **Copies by others:** If a pull request comes from a fork, you can only reply yourself.
- **Older Gitea versions** don't know “resolved”. Replies appear there as a general comment with a quote.

## New packages

Building blocks from the internet are called packages. Sometimes someone smuggles malicious code into a new version, and agents occasionally make up package names. So DEVwerft is careful.

- **Waiting period:** DEVwerft only adopts new versions after three days, because malicious code is usually noticed by then. The “Dependencies” tab shows what is still waiting and until when. Under “Waiting period for new versions” you set the length for all projects.
- **Security fixes:** If a version closes a known vulnerability, it is applied right away. In “My product”, DEVwerft raises the affected packages itself and then checks everything. The agent only steps in if that doesn't work.
- **Additions by an agent:** If an agent adds a package while building, DEVwerft checks whether it exists, how old it is and whether it was reported as malware. If it fails, the agent has to find another solution before tests and builds run. If that doesn't work out, the flow stops and tells you the package and the reason.
- **Limits:** Free sessions and the terminal are not checked. DEVwerft also does not check packages that come directly from Git or from a web address.

No install scripts run during updates. If a Node project is missing something afterwards, `npm rebuild` in the terminal helps.

### Python, PHP, Ruby and Yarn

For these languages DEVwerft needs the tool your project already uses: uv, Poetry, pip, Composer, Bundler or Yarn. It works on a sealed-off copy, and only the file with the pinned versions comes back.

- **If the tool is missing**, DEVwerft leaves that part out and tells you. Everything else is still updated.
- **Install afterwards:** DEVwerft only changes the version file. Fetch the new packages as usual, for example with `uv sync`, `composer install` or `bundle install`.
- **Not included yet:** Pipenv, PDM and packages from private registries that need a login.

## Autopilot

The autopilot runs the checks on a schedule. It is off until you turn it on for a project in the “Autopilot” tab.

- First it fetches the latest commits from your Git service. Your folder stays unchanged. If fetching fails, it checks what is there and notes that in the history.
- It only speaks up when something new comes up.
- It compares the guides for agents, such as `AGENTS.md`, with your project. If they mention commands or files that no longer exist, it reports the line. Otherwise an agent tries things that cannot work.
- If you want, it proposes updates as a pull request. You decide whether to merge, unless you allow it to.
- It catches up on missed runs as soon as your computer is running again.
- If you want, DEVwerft keeps running in the system tray when closed, or starts with your computer.

### When an update turns the CI red

All updates come in one proposal. So that one stubborn package does not hold up the others, DEVwerft looks after its own proposals. The switch “Split proposals and keep them fresh” is on as soon as the autopilot may propose updates.

- **Finding the package in the way:** If the CI turns red, DEVwerft restarts the red checks once, because it could be chance. If they stay red, it tries half of the packages, then half of those, until it knows which one it is.
- **The rest moves on:** The package is then listed under “Set aside”, with the red checks. Everything else stays in the same proposal. DEVwerft tries it again as soon as a different version comes out, or when you choose “Allow again”.
- **Limited cost:** There are at most ten extra CI runs per proposal for this. If your Git service charges by the minute and your CI takes long, better turn it off.
- **Outdated proposals:** If there is a conflict with the main branch or a proposal is a week old, DEVwerft rebuilds it on the latest state. An approval already given may lapse.
- **Your work stays:** If there is a commit of yours on the branch, or you turn it into a draft, DEVwerft keeps its hands off.
- **Not always clear-cut:** If packages depend on each other, DEVwerft sets them aside together. If it finds none, the whole proposal is left for you. None of this works with Bitbucket.

### Let it merge updates by itself

With “Merge checked updates by itself”, harmless updates disappear from the list on their own. The switch applies to this project only and is off until you turn it on.

- **Only its own proposals:** DEVwerft only merges what the autopilot proposed itself and nobody has changed since.
- **Only small steps:** If a new major version is included, the proposal is left for you.
- **Only when the CI is green:** Without a CI nothing happens. If your repository requires an approval, DEVwerft waits for it.
- **It checks afterwards:** If the CI on the main branch turns red, you get a notification and the revert as a proposal. The switch then turns off until you turn it back on.
- **History:** It lists every merged update and, for open proposals, the reason for waiting.
- **Careful with automatic publishing:** If your project goes online with every change to the main branch, these updates go online too.
- **Bitbucket:** There it stays a proposal, because the service does not guarantee that exactly the checked version is merged.

### Have new versions prepared

Finished improvements help nobody until they are published. The switch “Prepare new versions” is on as soon as the autopilot runs. It applies to projects that have published a version before.

- **When:** Right away for a security fix, otherwise after ten changes or when an improvement has been waiting for two weeks. The CI on the main branch must be green.
- **What you get:** A proposal with the new number and the list of changes. When more comes in, it grows.
- **Your words stay:** Change whatever you like on the branch or in the description. After that, DEVwerft only adds what is new.
- **Only you can publish:** Merge the proposal, get the latest version under **Git**, and create the version in the “Releases” tab. “Publish” then appears there.
- **Rather not?** Close the proposal. DEVwerft only comes back once there is enough new.
- **Not everywhere:** It does not work with Bitbucket. If your project already uses a tool of its own for this, such as Changesets or release-please, DEVwerft stays out of it.

## Code health

Something piles up with every change: code nobody needs any more, the same thing in two places, very long files. All of it makes the next change slower and more expensive. The “Code health” tab shows it to you and has it tidied up in small steps.

- **What is measured:** JavaScript and TypeScript on the main branch, also in Svelte and Vue. Tests do not count. This happens on your computer, without an agent and at no cost.
- **Unused:** In the whole project, the name only appears where it is defined.
- **Duplicated:** At least eight identical lines exist in two places.
- **Long files:** More than 400 lines of code in one file.
- **History:** It goes back six months, even if you only started using DEVwerft today.

### Have something small tidied up

With “Tidy up now” an agent tidies up one small thing, the least risky first. It works in its own copy.

- **Only with proof:** Beforehand, your project's tests must be green, or there are click paths from “My product” that work in the browser. Otherwise DEVwerft does not even start.
- **DEVwerft checks afterwards:** Everything that worked before must still work, and no test may have changed. If the code did not get measurably simpler, DEVwerft discards the result and tells you why.
- **What you get:** A proposal at your Git service. If no account is connected, the copy is under **Sessions** in the “Parallel” tab. Only you can accept it.
- **Once a month:** It does not work more often, so that you can look at every step in peace.
- **By itself:** In the “Autopilot” tab, turn on “Tidy up something small once a month” and choose who tidies up. This is off until you turn it on, because the agent uses your subscription or credit.
- **Still one waiting?** As long as the last proposal is open, there is no new one. Closing it is fine.

## Your own automations

Under **Care → Automations** you write down in your own words what an agent should do for you regularly, such as a daily report. The result appears under “Waiting for you”.

1. Choose “New automation” and write in one sentence what should happen and when, for example “Every Monday at 8 am summarise the open questions”. It can also wait for an event such as a red CI. Or pick one of the templates.
2. If something is unclear, DEVwerft asks. It never guesses a time.
3. “This is how I understood it” shows the schedule, the job and the next three runs. Below it you can change everything, including the agent, the level of freedom and the limits. Then choose “Save automation”.
4. Do a “Trial run”. The agent only reads and describes what it would do.
5. Switch the automation on. Until then nothing runs by itself.

- **Schedule:** An automation runs once a day on fixed weekdays or once a month, for example on the 1st or on the last day. If a month doesn't have the chosen day, its last day counts. Every two weeks or hourly is not possible; DEVwerft tells you so and asks for the days.
- **Suggested by DEVwerft:** If you give the same task on at least three days, you see “You keep asking for this” here. “Look at the automation” opens the filled-in form; after “No, thanks” nothing similar comes back. There is one suggestion a week at most. The comparison happens on your computer only and without an agent. It recognises tasks worded almost the same way. Under **Waiting for you → Notifications** you turn this off with “Suggest automations”.
- **Sentence not understood?** If DEVwerft finds no time in it, you can ask your agent. It suggests something and uses a little of your quota. “Set it up myself” always works.
- **Events:** An automation can wait for a new issue, a new comment, a merged pull request or a finished CI run. For this, the project must be connected under **Connections → Services**. Every event counts exactly once, even after a restart.
- **Product down or back:** For this, DEVwerft watches your published page, see **My product**. An outage counts once, no matter how long it lasts.
- **New version:** This means a new tag such as “v1.2.0” in your project. Pre-releases don't count.
- **Repo care finished:** Every check by the autopilot counts, even if you start it yourself with “Check now”.
- **After another automation:** The next one gets the previous one's report and continues with it. At most three follow one another, and never in a circle. If a run failed or was only a trial run, the next one doesn't start.
- **Changes** are made in a separate working copy. You see them under **Sessions** in the “Parallel” tab and take them over yourself. On a schedule and when the product is down, the settings you chose there for working copies apply. Without settings, DEVwerft installs the packages your tests need by itself. For all other events, files such as `.env` are not brought along and no setup runs.
- **Computer off:** Automations only run while the computer is on and DEVwerft is running. Afterwards one missed run at most is made up for. If DEVwerft was cut off in the middle of a run, it does not start again by itself.
- **Usage limit reached:** The run starts over once as soon as your agent may work again, even after a restart of DEVwerft. The automation shows when, and “Don’t” calls it off. If the next scheduled time comes first, that one counts. New events wait until then. What the agent had already changed stays in its working copy. If the quota runs out the second time too, you find it under “Waiting for you”.
- **Budget:** In addition to your budget under **Agents → Models**, you limit each automation separately. A step that is already running is not cut off. Some agents report no costs; then use tokens or runs as the limit.
- **Texts by others:** The agent gets issues, comments, logs and reports as data only, and DEVwerft removes hidden text. With these triggers the agent may not run commands. DEVwerft does not start tests afterwards either; you do that yourself once you have looked at the changes.
- **Not everywhere:** Comments work with GitHub, GitLab, Gitea and Forgejo, issues also with Azure DevOps. With Bitbucket, only merged pull requests and CI runs work from the service.

## Security watch

The security watch in the “Security” tab looks for newly published vulnerabilities every hour and then checks your projects right away. It is also off until you turn it on.

### What gets checked

For this, DEVwerft reads your project's lockfiles. They list which building blocks are used in which version. This works with Cargo, npm, pnpm, Yarn, Bun, Go, uv, Poetry, `requirements.txt`, Composer and Bundler. Whatever is in Git is always read, even if its folder is listed in `.gitignore`.

Whatever can't be checked is listed under “Not checked” with the reason, for example because a lockfile is missing or DEVwerft doesn't know the package manager yet. “No known problems” only appears if everything has really been checked.

### Leaked keys

A key or password in the code is no longer secret, even if you take it out later: it stays readable in older states. DEVwerft therefore searches all earlier commits too. It shows a finding in the “Security” tab under “Leaked keys”, and for your product also in “My product”. You see at most the last four characters of the key.

Every finding comes with three steps, for eleven common providers with the right page and instructions:

1. **Get a new one:** Create a replacement at the provider.
2. **Enter it safely:** In “My product” it goes to the access keys. For other projects you enter it where your program runs, never in the code.
3. **Revoke the old one:** Revoke the old one at the provider, then click “Old key is revoked”.

Only this click settles the finding. DEVwerft does not check by itself whether the old one is really revoked. If a stranger is already using the key, revoke it first.

If it was only an example or test value, click “Not a real key”. Both can be reopened under “settled”. DEVwerft does not suggest rewriting the history, because a key that has leaked once counts as known.

### Licenses

You may use third-party components, but on the terms of their license. If you want to sell your product, first look under “Package licenses” in the “Dependencies” tab. DEVwerft sorts every component there:

- **Unproblematic:** At most requires its name and license text to be included.
- **Comes with obligations:** Asks for more, such as disclosing your own source code, or restricts use.
- **Unclear:** There is no statement, or DEVwerft doesn't know the license. It often helps to install your project's packages and click “Check again”.

“Save license texts” gives you a file with all license texts to include with your program. This is a pointer, not legal advice. DEVwerft only reads what the packages state themselves and doesn't keep you from anything.

### Bill of materials

Is someone asking what is inside your software, a customer for example? In the “Security” tab, click “Save bill of materials”. You get a file with all third-party components and their exact versions, in the widely used CycloneDX format.

- **Which state:** It covers what was saved last. Open changes don't count.
- **What is missing:** If DEVwerft could not capture something, it tells you, and the file says so too.
- **Stays with you:** DEVwerft sends the list to nobody. Don't simply put it online, because it also reveals which components are outdated.

## When CI turns red

CI is the name for the automatic checks on your Git service. If they fail, DEVwerft shows the log, and an agent can find and fix the cause. With “Repair red CI automatically” this happens by itself: as another commit on feature branches, as a pull request on the main branch. After two unsuccessful attempts DEVwerft stops and tells you. DEVwerft also removes hidden text from logs before an agent reads them.

Not every red test is a real error. That is why DEVwerft first restarts the red checks once. If they turn green, it was chance and no agent changes anything. If they stay red, the repair begins. There is at most one such restart per commit. If it could publish something, DEVwerft skips it and repairs right away.

Under “Flaky tests” you see what was red and then green without any change to the code. From the third time on, “Have the test repaired” lets an agent look for the cause. If it removes or disables a test, DEVwerft does not accept the change. It can tell for Rust, JavaScript, TypeScript, Python and Go.

To restart by hand, use “Restart failed runs”. Neither works with Bitbucket Data Center, because the CI runs outside of it.

## Backup

Under **Backup** DEVwerft keeps earlier versions of all projects, including changes you haven't committed yet. From the start this runs once a day while DEVwerft is open. Under “Back up projects automatically” you set it to “Every hour” or turn it off.

- **Folder:** At first the backup is on the same computer. With “Choose folder” you can pick an external drive or a network folder, which is safer. If the drive is not there, DEVwerft tells you and catches up later.
- **Old versions:** DEVwerft keeps the ten newest, plus one each for the last 14 days, 8 weeks and 12 months.
- **Not included:** ignored files such as `.env`, and uncommitted files over 100 MB. Entries from products with a database are only included with a password.

### Protecting with a password

If the backup is on a drive that can get lost, choose “Protect with a password”. After that nothing in the folder can be read, not even project names. DEVwerft also encrypts what is already there.

- **Write down the password.** If you forget it, nobody can replace it. Keep it apart from the drive.
- **On this computer** DEVwerft does not ask for it. The key is in your operating system's keychain.
- **On another computer** you choose the same backup folder and click “Enter password”.
- **Entries of your products:** If a product has a database, DEVwerft only backs up its contents with a password.
- “Change password” applies to all backups in the folder. After “Turn off protection” the protected ones stay and still need their password.

### Testing the way back

Once a month DEVwerft restores every backup as a test, compares every file and cleans up afterwards. If one is damaged, it sets it aside, starts a new one and tells you. With “Test restoring” you can do this yourself at any time.

### Restoring

Expand the project and choose “Restore” next to a version. This always creates a new folder, and your existing files stay untouched. You can bring back deleted projects this way too.

### Mirrors

A mirror is a copy of your project on another Git service. It only exists if you turn it on with “Set up mirror”. Connect the account under **Connections → Services** first.

- A few minutes after new commits, DEVwerft transfers branches and tags. Uncommitted files stay on your computer.
- DEVwerft does not overwrite what others changed at the target, and it deletes nothing there.
- If something looks like credentials, the mirror stops. Before the first transfer, DEVwerft also searches all older commits, afterwards the new ones. It continues once you have settled the finding under “Leaked keys”.

### Disk space

At the very bottom of **Backup** you see how much space DEVwerft uses on your disk and what for. Your project folders are not counted and never cleaned up.

- **On its own** DEVwerft only deletes old packages in working copies where nothing has happened for two weeks, or two days when space is low. They are downloaded again when needed. You can turn this off with “Delete old packages automatically”.
- **With a click** you delete the packages and build results of all working copies, the browser for the trial run, packages downloaded by agents and older copies of your entries.
- **Never** deleted here are unsaved work, packages in copies where an agent is working right now, and remembered states.

If less than 5 GB are free, DEVwerft warns you where you start a build.

### Moving to a new computer

Under “App data” you save the project list, settings, products and ideas to a file and load it on the new computer. Credentials are never included. You get the projects themselves from the backup folder. Choose it there under **Backup** and enter the password if it is protected.
