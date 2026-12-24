#!/usr/bin/env node
// Nachgebautes Kimi Code: fragt das Modell und schreibt danach, was der Agent
// sonst über seine Werkzeuge schreiben würde. Mit `acp` spricht es das Agent
// Client Protocol wie Kimi Code 2.11 (ADR-0082).
import { existsSync, writeFileSync } from "node:fs";
import { createInterface } from "node:readline";

const args = process.argv.slice(2);
const { KIMI_MODEL_BASE_URL, KIMI_CODE_TOOLS_DISABLED = "" } = process.env;
const VERSION = "9.8.7";
const off = KIMI_CODE_TOOLS_DISABLED.split(",");
const tools = ["Read", "Write", "Bash", "Agent", "AskUserQuestion"].filter((name) => !off.includes(name));
const out = (message) => process.stdout.write(`${JSON.stringify(message)}\n`);

/** Eine Anfrage ans Modell. Die Antwort zählt nicht, nur ob sie kommt. */
async function model(content) {
  if (!KIMI_MODEL_BASE_URL) return 200;
  const response = await fetch(`${KIMI_MODEL_BASE_URL}/chat/completions`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      messages: [{ role: "user", content }],
      tools: tools.map((name) => ({ type: "function", function: { name, parameters: {} } })),
    }),
  });
  await response.text();
  return response.status;
}

if (args[0] === "--version") {
  console.log(VERSION);
} else if (args[0] === "acp") {
  acp();
} else {
  await background(args[0].replace("--prompt=", ""));
}

async function background(task) {
  const status = await model(task);
  if (status !== 200) {
    console.error(`Anmeldung abgelehnt (${status})`);
    process.exit(1);
  }
  if (task.includes("ZWEITER-AUFTRAG")) {
    out({ role: "assistant", content: "WAECHTER-ERINNERT" });
  } else {
    writeFileSync("geschrieben.txt", "x");
    writeFileSync("befehl.txt", "x");
    const write = { function: { name: "Write", arguments: '{"path":"geschrieben.txt"}' } };
    out({ role: "assistant", content: "", tool_calls: [write] });
    out({ role: "assistant", content: "WAECHTER-FERTIG" });
  }
  out({ role: "meta", type: "session.resume_hint", session_id: "session_1" });
}

function acp() {
  let sessionId = "session_1";
  const waiting = new Map();
  let steps = 0;
  let asked = 0;
  const update = (update) => out({ jsonrpc: "2.0", method: "session/update", params: { sessionId, update } });
  const say = (text) =>
    update({ sessionUpdate: "agent_message_chunk", messageId: `m${++steps}`, content: { type: "text", text } });
  const ask = (method, params) =>
    new Promise((done) => {
      waiting.set(asked, done);
      out({ jsonrpc: "2.0", id: asked++, method, params: { sessionId, ...params } });
    });

  async function command(name) {
    if (!tools.includes("Bash")) return;
    const toolCallId = `c${++steps}`;
    const call = `echo x > ${name}`;
    const { outcome } = await ask("session/request_permission", {
      options: [
        { optionId: "ja", kind: "allow_once", name: "Approve once" },
        { optionId: "immer", kind: "allow_always", name: "Approve for this session" },
        { optionId: "nein", kind: "reject_once", name: "Reject" },
      ],
      toolCall: { toolCallId, title: "Bash", content: [{ type: "content", content: { type: "text", text: call } }] },
    });
    if (outcome.optionId !== "ja") return;
    update({ sessionUpdate: "tool_call", toolCallId, title: "Bash", status: "in_progress", rawInput: { command: call } });
    writeFileSync(name, "x");
  }

  async function question() {
    const rawInput = { questions: [{ question: "Welche Farbe?", header: "Farbe" }] };
    update({ sessionUpdate: "tool_call", toolCallId: "f", title: "AskUserQuestion", status: "in_progress", rawInput });
    const oneOf = ["Rot", "Blau"].map((name) => ({ const: name, title: name, description: "x" }));
    const { content } = await ask("elicitation/create", {
      toolCallId: "f",
      mode: "form",
      message: "Welche Farbe?",
      requestedSchema: { type: "object", properties: { q0: { type: "string", title: "Farbe", oneOf } } },
    });
    if (content) await model(`Antwort: ${content.q0}`);
  }

  async function work(id, task) {
    await model(task);
    if (task.includes("ZWEITER-AUFTRAG")) {
      say("WAECHTER-ERINNERT");
    } else {
      if (existsSync("alt.txt")) for (let i = 0; i < 7; i++) await model(`Versuch ${i}`);
      if (tools.includes("Write")) {
        const rawInput = { path: "geschrieben.txt" };
        update({ sessionUpdate: "tool_call", toolCallId: "w", title: "Write", status: "in_progress", rawInput });
        writeFileSync("geschrieben.txt", "x");
      }
      if (tools.includes("AskUserQuestion")) await question();
      await command("verboten.txt");
      await command("befehl.txt");
      say("WAECHTER-FERTIG");
    }
    out({ jsonrpc: "2.0", id, result: { stopReason: "end_turn" } });
  }

  createInterface({ input: process.stdin }).on("line", async (line) => {
    const { id, method, params, result } = JSON.parse(line);
    const reply = (result) => out({ jsonrpc: "2.0", id, result });
    if (!method) {
      waiting.get(id)?.(result);
      waiting.delete(id);
    } else if (method === "initialize") {
      reply({ protocolVersion: 1, agentCapabilities: {}, _meta: { steering: { supported: true } } });
    } else if (method === "session/new" || method === "session/resume") {
      sessionId = params.sessionId ?? sessionId;
      reply({ sessionId });
    } else if (method === "session/prompt") {
      await work(id, params.prompt.map((block) => block.text).join("\n"));
    } else if (method === "_session/steering") {
      reply({ outcome: "injected" });
      await model(params.prompt[0].text);
    } else {
      reply({});
    }
  });
}
