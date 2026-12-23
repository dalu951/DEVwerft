# View, review and save code

This chapter is for everyone who wants to look at the code. You don't need it for “My product”.

## Review

Under **Review** you see what an agent changed, section by section.

- **Accept** gets the section ready for the next commit.
- **Reject** resets it. You can undo that.
- **Comment** collects notes, also on single lines. “Send feedback to agent” sends them together as the next task.

When a free session is done, “Review changes” in its result takes you straight here.

## Files

Under **Files** you find the file tree, an editor and a search across the whole project, including replace. Markdown and images have a preview.

- Ctrl+S saves, Ctrl+P opens a file by name, Ctrl+F searches in the file. On a Mac, use ⌘ instead of Ctrl.
- If an agent changes a file you are editing, DEVwerft asks which version should win.

## Git

Git remembers every state of your project. Under **Git** you do the most important things without commands:

- view changes, stage them and save them as a commit, also amend the last commit
- create and switch branches
- put changes aside in the stash and bring them back
- sync with the server: fetch, pull and push
- combine branches by merge or rebase, and pick single commits

If there are conflicts, DEVwerft shows both versions side by side. You choose one, take both, or click “Ask agent to resolve”. Nothing is final until you finish, and aborting restores the old state.

## Rules for commits

Some projects check commits with hooks, require a signature or keep large files in Git LFS. DEVwerft follows these rules, even when an agent, “Build feature” or the autopilot makes the commit. Below the commit button you see beforehand what applies.

- **A hook says no:** you see its reason, and no commit is made. In “Build feature” the agent fixes the problem itself. Hooks run shielded and only see your project.
- **Signing fails:** check that your key is set up in Git. DEVwerft does not make an unsigned commit instead.
- **Git LFS is missing:** install [Git LFS](https://git-lfs.com), and large files end up in the project the right way.
- **Submodule with changes:** commit and push in the submodule first, then in the project.

## Services

Under **Services** you connect GitHub, GitLab, Gitea or Forgejo, Bitbucket and Azure DevOps, including self-hosted ones.

1. Click “Connect account …” and choose the service.
2. Create an access token on the service. The field tells you which permissions it needs.
3. Paste it and click “Verify and connect”.

After that you can clone repositories, open, comment on and merge pull requests, and create issues.

DEVwerft loads up to 1,000 entries per list. If the service has more, a note below the list says so, and “Load more” fetches the rest. Search only finds what has been loaded.

## Terminal

Under **Terminal** you start tasks found in your project with one click, or open a normal command line. If that starts a website, DEVwerft shows it right next to it.

After DEVwerft restarts, you see “Open last time” at the top. There you reopen single terminals or all of them, or dismiss the list. Nothing starts on its own, and the output is not saved.
