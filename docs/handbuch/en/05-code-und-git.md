# View, review and save code

This chapter is for everyone who wants to look at the code. You don't need it for “My product”.

## Review

Under **Code → Review** you see what an agent changed, section by section.

- **Accept** gets the section ready for the next commit.
- **Reject** resets it. You can undo that.
- **Comment** collects notes, also on single lines. “Send feedback to agent” sends them together as the next task.

When a free session is done, “Review changes” in its result takes you straight here.

### Do the tests really test anything?

Green tests prove little when someone deleted some or when they don't notice anything. That is why DEVwerft looks at this in two ways:

- **Lost tests** show up at once: removed, skipped, or set so that only one still runs. On a branch of your own, DEVwerft compares with the main branch, otherwise with the last commit. This can be on purpose, so nothing is blocked. After a free session, the hint is also in the result.
- “Put the tests to the test” puts small faults into a copy of your project, one at a time, such as a comparison the wrong way round. If no test notices the fault, you see the place. You also see changed lines that no test runs. You choose how long this may take at most.

“Let the agent improve them” turns the findings into a task for the free session. Not every unnoticed fault matters: some changes make no difference to anyone.

The faults only go into the copy, never into your project, not even after a crash. DEVwerft recognises single tests in Rust, JavaScript, TypeScript, Python and Go.

## Files

Under **Code → Files** you find the file tree, an editor and a search across the whole project, including replace. Markdown and images have a preview.

- Ctrl+S saves, Ctrl+P opens a file by name, Ctrl+F searches in the file. On a Mac, use ⌘ instead of Ctrl.
- If an agent changes a file you are editing, DEVwerft asks which version should win.
- “Origin” shows next to each line who last changed it and when. Click it to open the commit. Lines without a note are not in any commit yet.
- “File history” lists every commit that changed this file, also under earlier names.

## Git

Git remembers every state of your project. Under **Code → Git** you do the most important things without commands:

- view changes, stage them and save them as a commit, also amend the last commit
- create and switch branches
- put changes aside in the stash and bring them back
- sync with the server: fetch, pull and push
- combine branches by merge or rebase, and pick single commits

If there are conflicts, DEVwerft shows both versions side by side. You choose one, take both, or click “Ask agent to resolve”. Nothing is final until you finish, and aborting restores the old state. If a file still contains conflict markers when you combine branches or finish a conflict, DEVwerft stops and shows you the place. For a normal commit it points them out.

While an agent is working in the project, everything that would pull the branch away from it has to wait: switching, pull, merge and rebase. While “My product” or “Build a feature” is running, this also applies to commit, discard and stash. DEVwerft then tells you who is working. You can always look at everything.

The history shows all commits with their branches, even in very large projects. At the top you choose “All branches” or “This branch only”. Click a commit to see what it changed.

## Find a bug

Something used to work and no longer does? Under **Code → Git**, “Find a bug” finds the commit that broke it.

1. Describe what goes wrong and name a command that fails while the bug exists, for example a test.
2. If you have no suitable test, click “Let an agent write a test”. New files named in your command are put into every version. If the test is already in a commit, enter it under “More settings” in “Files to put into every version”.
3. Click “Start search”. DEVwerft tests earlier versions and narrows the bug down step by step.
4. Once found, “View change” shows the commit. “Let an agent explain it” opens a session in which your agent explains the cause.

The old versions run shielded in a folder of their own. Your project and unsaved changes stay untouched. If the protection is not set up on Windows, the form says so.

- **If a version cannot be tested**, DEVwerft skips it. Sometimes several commits remain.
- **If old versions fail for another reason**, enter a text from the error message under “More settings”.
- **Not possible** is a search with commands that need Git themselves. The result stays until you quit DEVwerft.

## Rules for commits

Some projects check commits with hooks, require a signature or keep large files in Git LFS. DEVwerft follows these rules, even when an agent, “Build feature” or the autopilot makes the commit. Below the commit button you see beforehand what applies.

- **A hook says no:** you see its reason, and no commit is made. In “Build feature” the agent fixes the problem itself. Hooks run shielded and only see your project.
- **Signing fails:** check that your key is set up in Git. DEVwerft does not make an unsigned commit instead.
- **Git LFS is missing:** install [Git LFS](https://git-lfs.com), and large files end up in the project the right way.
- **Submodule with changes:** commit and push in the submodule first, then in the project.

## Services

Under **Connections → Services** you connect GitHub, GitLab, Gitea or Forgejo, Bitbucket and Azure DevOps, including self-hosted ones.

1. Click “Connect account …” and choose the service.
2. Create an access token on the service. The field tells you which permissions it needs.
3. Paste it and click “Verify and connect”.

After that you can clone repositories, open, comment on and merge pull requests, and create issues.

DEVwerft loads up to 1,000 entries per list. If the service has more, a note below the list says so, and “Load more” fetches the rest. Search only finds what has been loaded.

## Terminal

Under **Code → Terminal** you start tasks found in your project with one click, or open a normal command line. If that starts a website, DEVwerft shows it right next to it.

After DEVwerft restarts, you see “Open last time” at the top. There you reopen single terminals or all of them, or dismiss the list. Nothing starts on its own, and the output is not saved.
