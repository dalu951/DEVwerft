# Customize agents and models

DEVwerft works without these settings. Here you get more out of it.

## Setup

**Setup** shows which agents are ready. You also set the language, light or dark appearance, the default agent and the folder for new projects.

Each version is marked “tested” or “untested”. DEVwerft regularly tests how it works together with the agents. But agents are released so often that your version may already be newer than the last test. So “untested” is not an error, and the agent starts as always. If something doesn't work, first look for a DEVwerft update. Tests run on Linux.

## Skills

**Skills** are abilities an agent uses while working, for example for a programming language or for security. Search, read the description and install with one click, for all projects or only the current one.

## MCP servers

**MCP servers** give agents extra tools, for example access to GitHub, databases or documentation. Choose one from the catalog or add your own. An MCP server can see what the agent sends it. Only use ones you trust.

## Your own models

Normally every agent uses its own sign-in with its provider. Under **Models** you can connect your own instead:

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

Not every agent can talk to every server. DEVwerft shows what fits together. Gemini CLI only uses its own sign-in.

## Compare models

Also under **Models**, you let agents and models solve the same practice tasks. That shows you which one is reliable, how long it takes and what it costs. Practice happens in small separate projects, never in yours.

## Learned

With “Learn from the work”, the agents remember how work is done in a project. Under **Learned** you confirm what becomes a rule. The rules are kept in the file `AGENTS.md` and apply to all agents. You can also add your own rules there.

## Knowledge from Ludmanager

If you have a Ludmanager subscription, notes and decisions from there can flow into the research before a feature. You find the key in Ludmanager under its settings. Everything else works just the same without a subscription.
