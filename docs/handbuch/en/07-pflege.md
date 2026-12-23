# Repo care: stay up to date and safe

Software ages even if nobody touches it. Under **Repo care** DEVwerft keeps your project in shape.

## What gets looked after

- **Branches:** Finds finished and abandoned ones. You can bring deleted ones back.
- **Dependencies:** Finds new versions of the building blocks. “Update safely” works on a separate branch.
- **Security:** Compares the building blocks with known vulnerabilities and looks for passwords in the code.
- **Issues & PRs:** Suggests labels and finds what has been sitting for a long time.
- **Reviews:** An agent reviews incoming pull requests. You decide what gets sent as a comment.
- **Releases:** Prepares a new version including the list of changes. “Publish” sends it to your Git service.

## Autopilot

The autopilot runs the checks on a schedule. It is off until you turn it on for a project in the “Autopilot” tab.

- It only speaks up when something new comes up.
- If you want, it proposes updates as a pull request. You always decide whether to merge.
- It catches up on missed runs as soon as your computer is running again.
- If you want, DEVwerft keeps running in the system tray when closed, or starts with your computer.

## Security watch

The security watch in the “Security” tab looks for newly published vulnerabilities every hour and then checks your projects right away. It is also off until you turn it on.

## When CI turns red

CI is the name for the automatic checks on your Git service. If they fail, DEVwerft shows the log, and an agent can find and fix the cause. With “Repair red CI automatically” this happens by itself: as another commit on feature branches, as a pull request on the main branch. After two unsuccessful attempts DEVwerft stops and tells you.
