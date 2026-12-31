# Customize agents and models

DEVwerft works without these settings. Here you get more out of it.

## Setup

**Setup** shows which agents are ready. You also set the language, light or dark appearance, the default agent and the folder for new projects.

Each version is marked “tested” or “untested”. DEVwerft regularly tests how it works together with the agents. But agents are released so often that your version may already be newer than the last test. So “untested” is not an error, and the agent starts as always. If something doesn't work, first look for a DEVwerft update. Tests run on Linux.

## Skills

Skills (**Agents → Skills**) are abilities an agent uses while working, for example for a programming language or for security. Search, read the description and install with one click, for all projects or only the current one.

## MCP servers

MCP servers (**Agents → MCP servers**) give agents extra tools, for example access to GitHub, databases or documentation. Choose one from the catalog or add your own. An MCP server can see what the agent sends it. Only use ones you trust.

## A model on your computer

A local model needs no account and costs nothing per request. In return it needs a strong computer. DEVwerft does the setup for you:

1. Open **Agents → Models**. “Model on your computer” shows what your computer can do and which model suits it.
2. Choose the agent that should work with it.
3. Click “Download and set up”. The button also says how much will be downloaded, usually 9 to 40 GB.

DEVwerft downloads the model, starts it, checks it and assigns it to the agent. You can keep working meanwhile. If you stop, or the connection drops, it continues at the same point next time.

**Is my computer good enough?** As a rule of thumb:

| Computer | What works |
|---|---|
| Graphics card with 12 GB | small changes |
| Graphics card with 16 GB or a Mac with 24 GB | manageable tasks |
| Graphics card with 24 GB | most tasks |
| Graphics card with 48 GB or a Mac with 64 GB | the strongest model on the list |

Below that, DEVwerft advises against it and says why. Without a suitable graphics card you wait many minutes for every step. Even a good local model makes more mistakes than the providers' large models.

- **If the model does not pass the check,** your agent keeps its previous setting.
- **Ollama:** This is the program the model runs in. If you have a current Ollama open, DEVwerft uses it. Otherwise it downloads its own, which only runs while DEVwerft is open.
- **Getting rid of it:** “Delete from computer” next to the model frees the space.

## Your own models

Normally every agent uses its own sign-in with its provider. Under **Agents → Models** you can also connect models that already run on a server:

1. Click “Add model …” and choose the type, for example your own server for vLLM, Ollama, LM Studio and similar.
2. Enter the address and access key and test the connection.
3. Choose which agent uses which model.

4. Click “Check model” under “Your models” before you work with it.

The check sends fixed sample text to your server and finds out whether agents can work with the model:

- **Context:** How much text the model really reads at once. Many servers cut long texts without saying so. At least 64,000 tokens are recommended, and below 32,000 agents hardly manage.
- **Tools:** Whether the model calls tools correctly several times in a row.
- **Reply in parts and speed:** Whether the server answers continuously and how fast.
- **Images:** Whether the model understands images. A text-only model is still useful, it just cannot look at screenshots.

If something does not work, the next step is shown beside it, for Ollama for example the right setting. If the context is large enough, DEVwerft sets it for every agent, together with the time limit. If you change the address or the model, check again. The same goes for changes on the server.

Not every agent can talk to every server. DEVwerft shows what fits together. Gemini CLI and Antigravity CLI only use their own sign-in.

## Accounts

Some subscriptions only allow work while someone is present. Ignoring that can get an account suspended. Under **Agents → Models**, section “Accounts”, you see for every agent how it is signed in, what the provider says about it and when that was last checked. DEVwerft does not show your credentials there.

- **“also without you”:** Automations, CI repairs, suggestions, reviews and scheduled work start by themselves.
- **“only with you”:** The agent does not start by itself. Whatever you click works as usual. If something should have started, the reason is listed under **Waiting for you**.

If work should still go on without you, choose another model next to “Unattended instead”, for example one with an API key or on your computer. It only steps in when nobody is present. Without your choice DEVwerft takes none, because it could cost money.

If DEVwerft does not recognise the sign-in or the rule is unclear, the stricter reading applies. This is not legal advice, your provider's terms are what counts.

## Compare models

Also under **Agents → Models**, you let agents and models solve the same practice tasks. That shows you which one is reliable, how long it takes and what it costs. Practice happens in small separate projects, never in yours.

## Learned

With “Learn from the work”, the agents remember how work is done in a project. Under **Agents → Learned** you confirm what becomes a rule. The rules are kept in the file `AGENTS.md` and apply to all agents. You can also add your own rules there.

## Knowledge from Ludmanager

If you have a Ludmanager subscription, notes and decisions from there can flow into the research before a feature. You find the key in Ludmanager under its settings. Everything else works just the same without a subscription.
