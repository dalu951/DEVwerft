# My product: from idea to finished software

This area is for everyone who wants to have something and does not want to program. You describe your idea, DEVwerft does the rest.

![The field for your idea in “My product”](../bilder/en-idee.png)

## How it works

1. Open **My product** and describe your idea the way you would tell a friend. If nothing comes to mind, start with one of the twelve example ideas below the field and change the text any way you like.
2. Choose how it should look. This is only a starting point, you can change it later.
3. Click “Let's go”.
4. DEVwerft sums up what it understood. Leave out what you don't need and click “Build exactly this”. If something is still unclear, you find up to five short questions there, each with a recommendation. With “Skip the questions” the recommendation applies everywhere. If you don't understand a question, click the circled ? next to it.
5. Now it gets planned, built and checked. You can close the window or do something else.
6. When everything is done, open your product with “Take a look”.

### A good description

- **Who** uses it? For example: just me, my family, my customers.
- **What** should people be able to do with it? Two or three things are enough to begin with.
- **What** matters most to you? For example: it has to look good on a phone.

A sketch or a screenshot helps too: just paste it, drag it in or click “Attach file”. More about this under [Working with agents](04-agenten.md).

### Your preferences

Some things should always be the same for you, such as large text or no login. You don't have to say so every time.

- **DEVwerft asks you:** If you asked for the same thing in two products, it asks “Should I remember this?”. Without your yes, it remembers nothing. After a no, it doesn't ask about it again.
- **Applies to every new product:** Below the idea you see which preferences apply. Clear the tick where one doesn't fit this time. You can also switch it off with ✕ above “Build exactly this”; the picture is then made again. If your idea says something different, that wins.
- **Changing them:** With “Change preferences” you add your own, change or delete them. This also works under **Design**. Finished products and started projects you bring along stay as they are.
- **Products started from the phone:** All preferences apply there. You can switch them off on the computer before building starts.
- **What DEVwerft recognises:** text size, light or dark look, contrast, uncluttered look, animations, emojis, login, ads and cookies, use without internet and on a phone, language and tone. It never suggests names, addresses or keys.

The list stays on your computer. Your agent reads what applies to a product, so don't put passwords in it.

### Continue something you already started

Did you start with Lovable, Bolt, Base44 or Firebase Studio? Firebase Studio ends on March 22, 2027, so get your project out before then. Other web projects work the same way.

1. In **My product**, choose “Something I already started” at the top.
2. Say where it is: a ZIP file, a folder or a Git address, for example from GitHub.
3. Click “Get it and take a look”. DEVwerft recognizes the app builder and tells you what stays with the other service and which values are still missing.
4. Write down what should change next, or leave the field empty. Click “Continue building”.
5. You see what your project can do today. If that is right, click “That's right, continue”. DEVwerft checks what you brought along, fixes it if necessary and only then builds what you asked for.

Good to know:

- **Your original stays as it is.** DEVwerft works on its own copy. The copy does not know the address of the original and sends nothing back there.
- **Only the code has moved.** Entries, sign-in and uploaded files are still at Supabase, Firebase or Base44. As long as your project needs them, you need an account there.
- **Missing values:** App builders do not hand over some keys. DEVwerft tells you their names. Enter them in the file `.env.local` in your project folder, one `NAME=value` per line. Without them the preview sometimes stays empty.
- **Real entries:** If your project depends on such a database, DEVwerft only looks at the start page and does not click anything. In the preview you work with your real entries yourself.
- **Credentials** from `.env` files stay on your computer and never become part of a saved version. If there are any in the code itself, DEVwerft stops and names the file.
- **Projects with hooks or their own tools for agents** need your approval before the first start, like any project from someone else.

### Where your data lives

Most products store data in the browser, and every device has its own. If your idea needs more, you see it under “Where the data lives” before building starts:

- **Database on your computer:** for many entries that only you use. The product only runs on this computer.
- **With sign-in:** Everyone has an account and sees their own entries and what is shared in their groups, for example in the family. Before the product is finished, DEVwerft tries out with test accounts whether that is true.

Both need Node.js 22.13 or later, but no internet and no account with a provider. Your entries are in the `data` folder of your product.

### Using it together

Every new product with sign-in starts like this. Your agent adapts it to your idea, so texts and looks can differ.

- **Groups:** Your own area belongs to you alone. For everything shared you create a group, for example for the family. Everyone in it sees the same entries.
- **Inviting:** Create an invitation link in the group and send it to whoever you like. It is valid for seven days and for up to 20 people. A new link replaces the old one. Whoever joins sees the email addresses of the others in the group.
- **Rights:** Everyone in the group may manage, add entries or only read. So the coach adds entries and the parents read along. You choose this with the invitation link and change it later in the list of members. At least one person manages the group. If they leave or their account is blocked, whoever has been there longest takes over, starting with someone who may already add entries.
- **New accounts by invitation only:** You simply create the first account on your computer. All others need a link.
- **Forgotten password:** Whoever has the first account creates a link for a new password in the account section and passes it on. It is valid for 24 hours and works once.
- **Blocking an account:** Whoever has the first account blocks others under *Konto* (account). A blocked person is signed out on all devices at once and cannot get back in, and the account receives no emails. Their entries stay, and you can unblock the account at any time. Invitation links of the groups the account belongs to are no longer valid afterwards.
- **Deleting an account:** Everyone deletes their own account under *Konto*. What they added in groups stays there unless they delete it too.
- **On your computer** only whoever sits in front of it can reach the product. For others to use it on their devices, you put it on a server. How that works is described further down in the part on products with sign-in.

Products you built earlier keep running unchanged, including their open sign-up. If you want groups, rights or blocking accounts there, write it as a wish.

### Reminders and emails

New products with sign-in remind people on their own, for example of tomorrow's training. Under an entry, choose *Erinnern* (remind) and set the day and time. Everyone in the group then gets a message in the product.

Once your product runs on your server, reminders can also arrive by email:

1. **Enter your mailbox:** The file `E-MAILS.md` in the package explains how to enter your mailbox on the server. It is best to use one just for your product.
2. **Switch on:** Everyone switches on emails themselves under *Konto* (account) and confirms their address with a link.
3. **Unsubscribe:** This works in the product and with the link in every email.

- **Never from the preview:** On your computer and while trying things out, the building block sends no email. You only see the messages in the product.
- **Your password** is only on your server. DEVwerft and your agent never get it.
- **Nothing twice:** Each reminder goes out as an email at most once, even after a restart. The limit is 100 a day, which you can change.
- **Limit:** Reminders happen once, not every week. Mailboxes at Outlook.com and Hotmail do not work. The product cannot see whether an email ends up in the spam folder.

### Photos and files

A photo for a plant, a receipt for an expense: in new products with a database or sign-in, you attach something to an entry with *Foto oder Datei anhängen* (attach photo or file). On a phone you can take the photo right there.

- **What works:** Photos, PDF, text and files from Word, Excel, PowerPoint and LibreOffice. Each can be up to 10 MB, with at most 20 per entry. If a photo cannot be opened, for example a HEIC from an iPhone on a computer, save it as JPEG first.
- **No location:** Photos are made smaller. Place, time and camera are removed along the way. In other files, including photos inside a Word document, everything stays as it is.
- **Who sees them:** Only people who also see the entry. The address of a photo alone gets nobody in. The browser opens photos and saves everything else. The product does not scan for viruses.
- **Space:** All of them together take up at most 1000 MB, a single account at most half of that. You can allow more with `FILES_LIMIT_MB`, as described in the `README.md` of your product.
- **Going back and backups:** If you go back to an earlier state and take the entries from that time, their photos and files come back too. A backup with a password includes them. When you delete an entry, they are gone from the product but stay in earlier copies.

Products you built earlier stay as they are. If you want photos there, write it as a wish.

### Importing and saving tables

New products with a database or sign-in take in lists from Excel, for example the members of your club. Your agent adapts the columns to your idea.

1. **Save in Excel:** Choose *Save as* and then *CSV UTF-8*. The product does not read Excel files themselves.
2. **Choose the file:** Open the table section at the bottom of your product. You see which column goes where, what is left out and what the first entries look like.
3. **Import:** If a row is not right, you see which one and why. Nothing changes until everything fits. Entries that already exist exactly like that are not added twice.

Up to 5000 rows work at once. With sign-in, the table goes into the group you are looking at.

You can also save everything in the list as a CSV file for Excel. If a text starts with `=`, `+`, `-` or `@`, the file has a `'` in front of it so that Excel does not run anything. It disappears again when you import the file.

### Time and cost

Above “Build exactly this” you see roughly how long building takes and what it may cost. If you leave something out, the estimate changes with it.

- **Always a range:** Four out of five products should fall within it. Before your first product it is based on real trial builds and on how quickly your agent understood your idea. That is rough, and it says so.
- **It learns:** After every finished product, DEVwerft compares the estimate with the result. If it was off, the next one shifts accordingly. If it was right, the range gets narrower. You see how many of your estimates were right. These numbers stay on your computer.
- **While building:** After the first finished step you see what to expect in the end. It gets more accurate with every step.
- **Subscription:** You see the time instead of an amount. Building uses part of your quota. If your agent reports how much is left, you see it while building.
- **Your own model:** It costs nothing per task, so you only see the time.
- **Limit:** With “Stop and ask me at” you set how much this build may cost or how long it may take. If you pay by usage, a limit is already filled in. While building, you change it with “Change limit”.
- **At the end** the estimate and what it actually took stand side by side under “Time and cost”.
- **What it went into:** This shows how much each part of the work took and which model did it.

Only working time counts, without breaks. DEVwerft does not cut off a step that is already running, so it can end up slightly above your limit. The limit only applies until the first version is finished. After that, your monthly budget applies. If the cost cannot be estimated, the limit is in hours.

### Build tonight

If you need your computer and your quota yourself right now, click “Build tonight” next to “Build exactly this”. Choose a time and click “Schedule”. Building then starts by itself at that time, exactly once.

- **Leave your computer on** and DEVwerft running, a laptop plugged in with the lid open. Until it starts, the computer then does not go to sleep on its own.
- **Slept through it?** If the computer was off or asleep at the chosen time, DEVwerft asks you once it is more than two hours late. “Build now” starts right away, “Move to later” lets you choose a new time.
- **Changed your mind?** “Build now” stops the waiting, “Different time” moves the start, “Pause” calls it off. You can also schedule a paused build with “Continue later”.

If the build is not finished in the morning, it carries on. If it should only run at night, open “For the curious” at the bottom and tick “Only work by itself at set times”. Building, wishes and daily care then only begin during these hours. A step that is already running still gets finished. “Continue now” starts right away anyway, until the next working hours begin.

Some sign-ins do not allow work without you. DEVwerft then tells you as soon as you schedule.

### Thorough or balanced

With Claude Code or Codex you choose under “Who builds?” how your product is made:

- **Thorough** is the default. Your agent's usual model does everything.
- **Balanced:** A smaller model from the same provider builds the steps that the plan calls simple. Planning, reviewing and everything about sign-in and security stays with the usual one.

If a simple step doesn't work out the first time, the usual model takes over. “What happened so far” names every step that a smaller one built. You can change your choice at any time under “For the curious”. It applies from the next step on.

- **Your own choice:** If you chose a model yourself, in DEVwerft or in your agent, it keeps doing every step.
- **Limit:** Whether “Balanced” saves you anything has not been measured yet. That is why the estimate is wider at first. You see how much each model used under “What it went into”.

## While it is being built

- **Your computer has to be on** and DEVwerft has to be running. The window may be closed, and the screen may turn off. While your product is being built, a plugged-in computer does not go to sleep on its own. Leave the lid open. Read more under [Working with agents](04-agenten.md).
- “Pause” and “Continue” let you interrupt whenever you like. Finished work stays saved.
- If your agent's quota is used up or the network is down, DEVwerft waits and continues by itself. If you don't want to wait, for example because you extended your quota, click “Continue now”. After a restart, too, everything already checked stays finished. If you have changed something yourself in the meantime, only the task in progress starts over.
- **No waiting:** If you have set up a second agent, it can keep building during this break. DEVwerft suggests it and tells you whether it costs money. One click under “Rather not wait?” is enough. It gets to see your project for that. As soon as your own agent is available again, it carries on with the next step. The permission also covers later breaks. Give it or take it back under “If I get stuck or my allowance runs out”. If neither has any quota left, work continues as soon as the first one is available again.
- After a restart it continues where it left off.
- **One folder, one building site:** While your product is being built, neither “Build a feature” nor a free session that writes files starts in this project, and you cannot switch the branch under **Code → Git**. If someone is already working there, your wish waits and then begins by itself. Parallel agents work alongside, and you take over their work during a pause or at the end.
- Some subscriptions, such as Kimi's, only allow work while you are present. After a pause, DEVwerft then waits for you, and there is no daily care for the finished product. See [Accounts](08-anpassen.md) for more.

## When DEVwerft needs you

This rarely happens. The top then says “I need you for a moment”, with the reason below:

- **A part doesn't work:** By then DEVwerft has already looked for the cause, tried it another way and, if possible, split the part into smaller ones. You see two suggestions for how to go on. Pick one and click “Try it this way”, or give a tip of your own. You can also leave the part out and continue. If you have set up several agents, another one can take over this part. It gets to see your project for that. To allow this without being asked, use “If I get stuck or my allowance runs out”, before building or later in the product.
- **The agent is signed out:** Sign in again right there and click “Continue”. For agents other than Claude Code and Codex, one click takes you to the terminal.
- **A limit is reached:** This is the limit for this build or your monthly budget. A new value is already filled in. Change it if you like and click “Raise and continue”. With the monthly budget you can also wait until next month.
- **Passwords in a file:** Open the file and take them out. If your product needs them, click “Keep only on my computer”. DEVwerft does not save such files, so nothing gets passed on by accident.
- **Your product needs an access key:** Enter it, or click “Continue without a key”. See “Access keys” below for more.
- **Something new in the project:** If there is something agents could run on their own, “Look and approve” lets you check it first.

If a text names a section that the simple view hides, its name is underlined. One click opens it.

### Access keys

Some services, for maps or translations for example, require a key. It is like a password for your product. DEVwerft prefers services without one. If there is none, a card shows what the key is for, where to get it and whether it costs anything. This information comes from the agent, so check with the service what applies right now.

- **Entering:** Paste the key into the field and click “Enter”. It is then kept in your computer's keychain. Only your running product gets it, also when you try it on your phone. The agent never does.
- **Later:** With “Continue without a key” your product still gets finished and says in that place what is missing.
- **Changing:** “Replace” and “Remove” swap or delete it. Open your product again afterwards.
- **Warning for pages in the browser:** If your product runs entirely in the browser, every visitor could read the key. Then click “Use a service without a key”.

If a key was ever in the code, for example in a project you brought along, the “Leaked keys” card shows you how to replace it. The chapter on care has more about this.

Never write keys into a wish or a tip, because the agent reads those. During the trial run DEVwerft watches that the key does not reach the browser. When you stop looking after the product, its keys are deleted.

## When it is finished

- **Wishes:** Under “What else would you like?” you describe what to add or change. The same path then starts again on a small scale.
- **Care:** Once a day DEVwerft checks that everything is safe and up to date. If an update breaks something, it leaves it out. The care report shows the result.
- **Backup:** When your first product is finished, DEVwerft asks once whether to back up to another drive. That way your product survives a broken computer too. More under [Care](07-pflege.md).
- **Going back:** “Saved states” brings back any earlier state. Even that can be undone.

### Care report

After every check this shows what DEVwerft did and what is still open. The report costs nothing, your agent has no part in it.

- **Still open:** Click a point to read what it means and whether you need to do anything.
- **Vulnerability without a solution:** Your product is partly made of third-party building blocks. When a vulnerability becomes known in one of them, sometimes there is no repaired version yet. It then stays listed here until it is fixed.
- **Renewed:** Which building blocks last moved to a newer version.
- **Checked:** What was really looked at last time.
- **Limit:** DEVwerft cannot tell whether a vulnerability actually affects your product.

### Bigger renovation

Every few years, third-party building blocks come out in a fundamentally new version. An update is not enough then, your product has to be adapted. DEVwerft suggests this once a month at most and tells you the reason, the time and the cost.

- **Renovate now:** Your agent renovates a copy. Then DEVwerft uses every feature there that worked before. Only if everything still works is the result adopted.
- **Later:** No suggestion for three months, unless a new vulnerability becomes known.
- **Interrupted:** After a usage limit or a restart, the renovation continues by itself from the last finished step.
- **If it doesn't work out:** Your product stays as it is. “Try again” starts another attempt.
- **Going back:** The state before stays under “Saved states”.
- **Limit:** The suggestion only comes if DEVwerft could try out your product in the browser, and not for products you brought along that work with real entries at a service. Better check rarely used special cases yourself after the renovation.

### Change by clicking

“Change by clicking” opens your product large inside DEVwerft. You point at what should be different and do not have to describe the place.

1. Keep “Select” switched on and click on a button, a text or an area. “Select a larger area” takes what lies around it.
2. Add your wish and click “Pin wish”. You can collect up to ten wishes this way, even on different pages.
3. Send them all together. For each wish, your agent gets a picture with the place marked and changes only these places.

- **Change right away:** You change many texts as well as colours, corners and fonts yourself, without an agent and at no cost. You see the new look at once, it is only saved with “Apply look”.
- **The same everywhere:** A colour applies everywhere your product uses it. If only one single place should look different, pin a wish.
- **Other pages:** With “Use”, clicks and keys go to your product. You see a copy without your entries.
- **Going back:** Every change is a state of its own under “Saved states”.
- **Limit:** If your product puts a text together itself, or it appears several times, it only works as a wish. DEVwerft tells you so. It needs the same browser as the trial below.

### Tried out in the browser

Before reporting your product as ready, DEVwerft opens it invisibly in a real browser and uses every feature once, the way you would.

- **Pictures:** You see the start page on a computer and on a phone. Click a feature to see the individual steps and one picture each from before and after.
- **What works should keep working:** Once a feature has worked, DEVwerft remembers the steps in your project and plays them again after every change. If a new wish breaks something old, DEVwerft notices and the agent repairs it.
- **Something should work differently:** Write it as a wish. Only a wish about exactly this feature changes the remembered steps. “What happened so far” then shows which one it was.
- **Something does not work:** The agent fixes it, up to three times. If a page stays empty, the product is not reported as ready. If only a single feature does not work, it says so openly.
- **Does it still look like before?** After every change DEVwerft compares the start page with the state that was last ready. If it looks clearly different, you see both pictures side by side. If you wanted it that way, there is nothing to do. If texts lie on top of each other since the change, the agent repairs that by itself. Times, dates and animations do not count. DEVwerft compares what is visible without scrolling.
- **Does it load fast enough?** Below the pictures you see how much the start page loads on a phone and roughly how long that takes on a slow connection. If a change makes it much larger, the agent fixes that. Usually a picture is too large, and DEVwerft prepares a smaller version for the agent. Your entries stay as they are.
- **Your data:** Everything is tried out with an empty browser and without your saved entries.
- **No browser:** You need Chrome, Chromium, Edge or a related browser. If there is none, “Download browser (about 130 MB)” fetches a small one that is only used for this.
- **Once more:** “Try it out again” starts the run yourself. It is also part of the daily care.
- **Limit:** Some things cannot be shown this way, for example e-mails, downloads or the camera. It then says so.

### View it on your phone

This puts your product in your hand right after building, without publishing it.

1. Under “View on your phone”, click “Show code for the phone”. DEVwerft builds the last finished state and checks it for passwords.
2. Connect your phone to the same Wi-Fi as your computer.
3. Point the camera at the code and tap the link.

- **Only briefly and only at your place:** Your product is open for 30 minutes, only on your network and only with the code. “End” closes it at once. Use it only on networks you trust, because the connection is not encrypted.
- **What you enter:** Whatever you type on the phone stays there. The next code starts empty again.
- **Products with their own database:** If you already have entries, first choose “Start empty” or “With a copy of my entries”. The phone never touches your real entries, and whatever you enter there is gone once you end it. The code only works for the first device. “New code” lets another one in and locks out the previous one.
- **Products with sign-in:** On the phone they always start empty. Create an account there just for trying it out, with a new password that you use nowhere else.
- **After a change:** End it and get a new code, then you see the new state.
- **Not working:** Usually the phone is on mobile data or a guest network, or a firewall blocks DEVwerft. “Not working?” tells you what helps.
- **Limit:** If an agent built your product with a server entirely of its own, it cannot be viewed this way yet. Camera and location only work once your product is online.

### Usable for everyone

In the same run DEVwerft measures whether people with weak eyesight, without a mouse, with a screen reader or on a phone can use your product, too.

- **What is measured:** How readable the text is in light and dark mode, the size of buttons, names and descriptions, and whether everything can be reached with the Tab key.
- **Something stands out:** The agent fixes it, up to twice, in a small step just for this. DEVwerft then uses every feature once more. If one no longer works, the attempt is discarded.
- **Something stays open:** Your product is still reported as ready. Click an entry to see who is affected and where it is. If it matters to you, describe it as a wish.
- **Limit:** A machine only finds part of it. “What only people can check” shows you what to try yourself. This is not a legal certificate.

### View and correct entries

If your product has its own database, “Your entries” shows what is stored in it. You can fix a typo yourself, without a wish to the agent. Your product may keep running.

1. Click “View entries”. Search for a word, or click a column to sort by it.
2. Click “Edit” next to an entry, correct it and click “Save”. In the open product you see the change once you reload the page.
3. “Delete” first shows you what else disappears with the entry.

- **Safe:** Before the first change DEVwerft saves a copy of your data, and after that a new one at most every 15 minutes. “Bring back earlier data” takes you back to it. Anything added since that copy is then gone as well.
- **Rules:** What your product does not allow in the database is not possible here either. DEVwerft does not know rules that only exist on the page itself.
- **Private:** Entries stay on this computer and never appear in a task for the agent. DEVwerft does not show passwords or sign-ins, and of accounts at most the email address as the owner of an entry.
- **Limit:** You do not see entries on your server or in the browser here. References to other entries, files and very long texts can only be viewed.

### Remembering a state

“For the curious” lists all saved states of your product.

- **Naming:** Click “Name” and give the state a name, for example “Before the summer party”. That also remembers it.
- **Remembering:** ☆ remembers a state without a name. Remembered states are at the top.
- **What stays:** DEVwerft shows the last 50 states. Remembered ones are kept on top of that, together with the copy of your entries from back then if your product has a database. You can choose it when going back.
- **Start picture:** After every trial run the current state gets a small picture of the start page. States that were never shown in the browser have none.
- **Published:** What you put online with DEVwerft is marked by itself.

### Back to an earlier state

1. Pause if something is being built, and open “For the curious”.
2. Click “Go back here” next to the state you want. Nothing changes yet.
3. You see which steps will no longer be included. Keep them in the plan and “Continue” builds them again, or leave them out for good.
4. If your product has a database, you choose which data to use. If the current data fits the state, it stays. Otherwise DEVwerft suggests a copy from back then.

Before every step DEVwerft saves a copy of your entries in a place agents can't reach. On Windows this applies once you have [set up the protection](10-datenschutz.md). If a step changes the database, DEVwerft tries that on a copy first. If entries got lost, the step does not make it into your product.

Have entries disappeared although the product is fine? Then click “Bring back data” next to the current state. Close your product first.

### Use it as a template

Need something like this again, just a little different? The list for the sports club becomes one for the choir.

1. Under “Use it as a template”, click “Copy product” and give the copy a name.
2. Add what should be different. If you leave the field empty, you get an exact copy.
3. Click “Create copy”. DEVwerft opens the copy, checks it once and carries out your wish.

- **On its own:** The copy has its own folder and history. What you change there does not touch the original, and the other way round.
- **Stays with the original:** Your entries, access keys, saved versions and publishing. If the copy needs a key, you enter it there again.
- **The name** changes in the title and the heading. If the old one still appears elsewhere, write it as a wish.
- **When it works:** As soon as your product is ready and no wish is waiting. The last saved version is copied.

## Put it online

“Publish” gives your product an address on the internet that you can pass on.

1. Choose where it should be: in your own account at Netlify, on your web space (it has to support SFTP) or as a folder to upload yourself.
2. DEVwerft builds the page on your computer and checks it for passwords and open data.
3. You see the address and possible notes, for example a missing imprint. Nothing is sent until you click “Put it online now”.

- **New version:** If your product has changed, “Publish new version” appears. Nothing goes online by itself unless you allow it for security fixes. More on that further down.
- **Check afterwards:** DEVwerft opens your page at its real address and tries out the most important feature. It never creates entries there. If it fails twice, the previous version comes back and you read what went wrong. With “Have it repaired” you pass that on right away. If the previous one did not work either or nothing was online yet, the new one stays. A short network problem does not bring anything back.
- **Online anyway:** If a version was taken back and you want it all the same, tick “Keep it online even if the check fails again” the next time you publish.
- **Earlier version:** Under “Earlier versions and settings”, “Put back online” brings one back. You can also take the page offline there.
- **Limit:** Only what runs completely in the browser can go to Netlify or your web space. Products with sign-in need a server of their own, see below.
- **Licenses:** Many third-party components require their license text to be included. That is why DEVwerft adds the file `third-party-licenses.txt` to the built page. If a component comes with further obligations, you see a note before publishing. It doesn't stop you and is not legal advice.
- **Bill of materials:** Under “Bill of materials” you save a file with all third-party components of the published version, for a customer for example. It does not go online.

### Show it as a draft first

Should your family look at the new version before everyone gets it? Before publishing, click “Show it as a draft first”. The draft gets a link of its own, and everyone else still sees the current version.

- **Who sees it:** Anyone who has the link. It cannot be guessed, and search engines are asked not to list it. It has no password.
- **“Publish it like this”:** Publishes exactly what the draft shows, even if your product has changed in the meantime. You see everything once more first and give your okay. The link disappears afterwards.
- **“Discard”:** Deletes the draft from the internet. DEVwerft checks that it is really gone.
- **Same entries:** On your web space, someone who already uses your page sees the same entries in the draft. If your product uses a database on the internet, that goes for everyone. What is changed there is changed on the page too. The card tells you when this is the case.
- **Limit:** On the web space the draft sits in a subfolder. Some pages cannot find their files there, and DEVwerft then offers to have that changed. On Netlify there is no draft while your page is taken offline, and Netlify deletes it by itself after 30 days.

### When you share the link

If you send the address by WhatsApp, Signal or email, a small preview usually appears there. Before publishing, DEVwerft shows you under “What your link looks like when shared” what others will see: a title, a sentence and a picture.

- **What your product says itself counts.** DEVwerft only adds what is missing, and only in the version that goes online.
- **The sentence:** It comes from the description of your page, otherwise from the text right below the heading. If nothing there fits, DEVwerft does not make anything up but tells you.
- **The picture:** It shows your start page the way a new visitor sees it. What you entered on your computer is not in it. If DEVwerft finds no browser, the icon of your product appears.
- **Links that lead nowhere:** If a link points to a page or file of your own that does not exist, it is listed in the same window before publishing. “Add as a wish” has it fixed. The window also tells you if the language of the page is missing or, on Netlify, a page of your own for mistyped addresses. You can publish anyway.
- **Not in search engines:** With “Ask search engines not to list the page” the page stays out of Google and most others. This is a request, not protection: anyone who has the address sees the page. You can change it later under “Earlier versions and settings” with “Change this”.
- **Limit:** If you have sent the link before, some services keep showing the old preview for a while. Drafts and folders you upload yourself get no picture. DEVwerft does not check other sites on the internet or jump marks within a page.

### As an app on the home screen

Every published version comes with a name and an icon. The name is taken from the title of your page, the icon shows its first letter in your main colour. If your product already has its own icon as a square PNG of at least 180 pixels, that one is used.

1. Next to the address, click “Get it on your phone” and scan the code.
2. **iPhone:** In Safari, tap “Share” and then “Add to Home Screen”.
3. **Android:** In Chrome, open the menu and choose “Add to Home screen”.

This only works with an address that starts with `https://`.

### Without internet

Anyone who has visited your published page once can open it without internet afterwards, for example the shopping list in the supermarket basement. There is nothing to set up. Before publishing, the window with the address tells you whether it works for your product.

- **New version:** With internet, the latest version always appears. If the network does not answer for three seconds, the last saved one opens.
- **Taken offline:** For earlier visitors the page disappears the next time they open it with internet.
- **Limit:** It needs an address that starts with `https://`. At most 20 MB are saved. Whatever your product loads from other addresses, such as weather data, is missing without internet. Products with sign-in always need a connection. Some browsers delete what is saved if someone does not open the page for weeks.

### Products with sign-in

They need a server of your own on the internet. You rent it from a provider, ideally with Debian or Ubuntu and otherwise empty. You also create an address there that points to the server, for example `notes.example.com`.

1. Click “Publish” and choose “On my own server”. Enter what the provider sent you: server, user name and password.
2. DEVwerft shows the key the server identifies itself with. Compare it if your provider displays it, then click “Yes, this is my server”. After that your password only ever goes to exactly this server.
3. You see what is missing or in the way on the server. If Docker is missing, DEVwerft sets it up with “Set up Docker now”.
4. Give your okay. DEVwerft transfers your product, starts it and waits for the secure connection. The first time this takes a few minutes.
5. If there are already entries on your computer, you choose what it starts with on the server: with these entries or empty. Your accounts and passwords go along with the entries.
6. If it starts empty, get your first account with “Link for a new account”. After that you invite everyone else in the product itself. If the button is missing after the first time, simply create your account.

- **New version:** DEVwerft first tries it out on the server with a copy of the entries. If it does not start, the current one stays. If it then does not work on the internet, the current one comes back. No entries are lost. While switching, your product cannot be reached for a few seconds.
- **Everything else on the server:** DEVwerft does not touch it. If another program already uses ports 80 or 443, it tells you beforehand which one. Several products from DEVwerft share one server, each with an address of its own.
- **Access keys and emails:** Access keys come along from the keychain. If you have changed one, click “Transfer it again” under “Earlier versions and settings”. For emails, `E-MAILS.md` explains what to enter on the server.
- **Taking it offline:** The entries stay on the server and are back the next time you publish.
- **Moving:** If you enter a new server, you can start there with the latest copy from the previous one. DEVwerft never replaces entries that already exist on a server when publishing.
- **Limit:** It only works with a password, not with an SSH key. If the server wants a new password first, set it with your provider. DEVwerft sets up Docker on Debian, Ubuntu, Fedora and CentOS. Very small servers sometimes do not have enough memory.

Rather do it by hand? Choose “I will upload it myself”. You get a folder and the commands to start it on the server and create your first account. Access keys are not included, `ZUGANGSSCHLUESSEL.md` explains how to enter them. DEVwerft does not take over a product started this way later, so stop it first.

**Copies of the entries:** Your server makes a copy every day and checks it. Once a day one also comes to your computer while DEVwerft is running. Under “Entries on the server”, “View copies” shows them all.

- **Bringing back:** Click “Bring back” next to a copy and confirm with “Bring back now”. The server tries it out first and keeps the current state. You can bring that back in the same way. Your product cannot be reached for a moment, and everyone signs in again.
- **What is kept:** The server keeps the copies of the last 7 days and one from each of the 4 weeks before that, plus the last 3 states from before bringing one back or from your computer. Your computer keeps at most 30. Older ones disappear on their own.
- **Only on the server:** The copies also contain the entries and email addresses of the others. If you do not want them on your computer, untick “Also fetch a copy to this computer once a day” and click “Delete copies on this computer”. If the server is lost, the copies are then lost too.
- **Limit:** Your computer and the server are not kept in sync. What you enter in one place does not appear in the other. If your product has been on the server for a while, the copies start the next time you publish.

A product with a database but without sign-in stays on your computer, because otherwise anyone could get at your entries. “Have sign-in added” passes that to your agent as a wish.

### Can strangers get at your data?

If your product stores data outside the browser, DEVwerft looks at what a stranger and what a second user gets to see before you publish.

- **Something is open or unclear:** You read what it is about. “Have it repaired” passes it to your agent as a wish. It only goes online if you tick “I know this and want it that way anyway.”
- **Database on the internet:** At first DEVwerft only reads the rules in your project. With “It is mine, have a look” it asks the database itself, reading only.
- **Product with sign-in:** DEVwerft starts a copy with an empty database and tries out with test accounts whether anyone gets at entries that are not shared with them. Your own entries are never involved.
- **Another server of your own:** Open your product with “Take a look” first, so that DEVwerft can check it. For this it creates a test account there and in a database on your computer, with a name that starts with `fremdenblick`.
- **Limit:** Supabase, your own server and files of the page are checked. For other services, such as PocketBase, DEVwerft tells you that it cannot look. The check is not a guarantee.

### Safe online, too

The daily care keeps your product up to date on your computer. But what runs on the internet is the version you published last. That is why DEVwerft compares it with the list of known security gaps twice a day as well, and “Compare now” does it right away. The result is shown under “Is the version online safe?”.

- **Gap found:** DEVwerft brings the care forward, builds in the repaired version of the building block and checks your whole product. If you do not want to wait, click “Build it in and check now”.
- **Fix ready:** It then shows up under **Waiting for you** and next to your product. “View the fix and put it online” shows you everything as with any new version, and only after that does it go online.
- **What counts:** Only third-party building blocks that reach your visitors. Tools that merely help with building do not raise an alarm. If DEVwerft is not sure, a building block counts.
- **Without asking:** With “Publish security fixes without asking from now on”, such fixes go online by themselves. The switch applies to this product only and is off at first. It only takes effect if nothing but third-party building blocks changed since the version online, all checks passed and strangers cannot reach any data. Building blocks without a gap may become newer along the way. If the new version does not run online, the previous one comes back. In all other cases DEVwerft asks you and says why.
- **Your own server:** Nothing ever goes there by itself, so there is no such switch. If you brought your product there by hand, DEVwerft compares the package you exported last, as soon as the address is entered. “Export the fix for the server” then puts the new version into a folder.
- **Harmful building block:** If one is reported as malware, you learn about it right away, even without a fix. Take your product offline until it is replaced.
- **Limit:** Comparing only happens while DEVwerft is running. DEVwerft does not see building blocks that your page loads from someone else's address when it is opened.

### Is it still running?

Once your product is online, DEVwerft checks every 15 minutes whether it can be reached and whether it is really your page that appears. If something is wrong, it shows up under **Waiting for you** and next to your product, together with what helps. Once it is fixed, the message disappears by itself.

- **Only while DEVwerft is running:** If your computer is off, nobody notices an outage, unless you set up the watcher on your server, see below. “Check now” checks right away.
- **Certificate:** If it expires soon or is no longer valid, you find out before browsers warn your visitors.
- **Domain:** Under “What I watch” you can have DEVwerft ask for the expiry date of the domain too. Some endings, such as `.de`, have no public date.
- **Not reachable:** DEVwerft tells you the cause as far as it can: your address, a problem at your provider or missing files. If only the files are missing, “Put the last version back online” transfers them once more after your okay.
- **Started by hand:** After the first start, enter the address of your product and click “Watch address”.
- **Errors in live use:** Products with accounts count in their database when something crashes: kind, place in the code and address, never what people entered or their accounts. With “Have the errors repaired” your agent reproduces the error with a test, fixes it and checks the whole product. After that it says “The fix is ready”, with one button that brings the new version to your server or saves it as a folder. The message ends as soon as it is running there.
- **Repair without asking:** Under “What I watch” you can let the agent start on its own. This uses your quota, so it is off at first. It tries at most twice per error, and your budget and working hours apply. Nothing ever goes online without your click.
- **False alarm:** If your computer has no internet, that does not count as an outage. If your connection is only partly disrupted, it can look like one. That is why DEVwerft tries several times before it tells you.

### Watcher on your server

If DEVwerft brought your product to your own server, a small watcher can look after it there, even when your computer is off. It checks every 30 seconds.

1. Under “Is it still running?”, enter your email address at “Watcher on your server” and click “Set up the watcher”.
2. To be able to write, it needs a mailbox on your server. The file `E-MAILS.md` in your project explains how to enter it. Then click “Transfer it again”.
3. “Send a test email” shows you whether the message arrives.

- **If something goes wrong:** If your product stops answering, it restarts it once. If it runs again after that, it tells you so. If that does not help, it lets you know after about ten minutes. There is at most one email per outage, and further short outages on the same day are only listed in DEVwerft.
- **What it has seen:** DEVwerft fetches the history when you connect or click “Fetch history”, otherwise every six hours.
- **Security:** To restart your product, it needs full rights over Docker on the server. It cannot be reached from outside, and no code from your product runs in it.
- **Switching it off:** You do that under “Change or switch off the watcher”. If you take your product offline, it disappears by itself.
- **Limit:** If the whole server goes down, the watcher cannot report anything. Address and certificate are still only checked by DEVwerft from your computer.

### What others report

New products with accounts have a button “Etwas stimmt nicht” (something is wrong). Anyone who is signed in can write there what does not work. DEVwerft collects the reports from your server about once an hour, “Check now” collects them right away. You find them next to your product under “Feedback” and as a note under **Waiting for you**. Reports about the same thing are shown together.

- **Turn into a wish:** Only then does your agent get the report. Add what it should change if you know more precisely. After that you bring the new version to your server.
- **Tick off:** The report disappears, nothing changes in the product.
- **Who sees what:** You see text, page and time, but not who sent the report. The product says so above the button for sending, and also that an AI service may receive the text.
- **Hidden instructions:** If a report contains text that you cannot see when reading, DEVwerft removes it and shows it to you.
- **Limits:** Five reports a day per account, at most 1000 characters. After 30 days the product deletes them. If someone is a nuisance, block the account, and their reports disappear too.
- **Requirement:** Your product runs from the package that DEVwerft created, and you have entered its address. Otherwise nobody reads along, and the button is missing.

## Good to know

- Your product is a normal folder on your computer. You find its location under “For the curious”.
- “My product” never puts anything on the internet and never sends anything to a Git service by itself.
- The agent sends your description and parts of the code to the model you use. More under [Privacy](10-datenschutz.md).
- “Stop looking after it” leaves your product as it is. DEVwerft just no longer builds or maintains it.
