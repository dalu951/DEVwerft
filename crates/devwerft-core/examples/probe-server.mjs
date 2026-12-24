import { createServer } from "node:http";
import { appendFileSync, mkdirSync } from "node:fs";
mkdirSync("target/bodies", { recursive: true });
const CMD = "node pruefe.cjs";
const pick = (tools) => {
  for (const t of tools ?? []) {
    const f = t.function ?? t;
    if (/^(bash|shell|shell_command|exec_command|run_shell_command|execute|terminal)$/i.test(f.name ?? "")) {
      const p = (f.parameters ?? f.input_schema)?.properties ?? {};
      const a = {};
      const key = p.command ? "command" : p.cmd ? "cmd" : "command";
      a[key] = p[key]?.type === "array" ? ["node", "pruefe.cjs"] : CMD;
      if (p.description) a.description = "Probe";
      if (p.is_background) a.is_background = false;
      return { name: f.name, args: a };
    }
  }
};
const names = (tools) => (tools ?? []).map((t) => (t.function ?? t).name ?? t.type).join(",");
createServer((req, res) => {
  const parts = [];
  req.on("data", (d) => parts.push(d));
  req.on("end", () => {
    const tag = req.url.split("/")[1].replace(/[^a-z-]/g, "");
    const raw = Buffer.concat(parts).toString();
    let b = {};
    try { b = JSON.parse(raw); } catch {}
    const log = (s) => appendFileSync(`target/bodies/${tag || "x"}.log`, s + "\n");
    log(`${req.method} ${req.url} tools=${names(b.tools).slice(0, 300)}`);
    if (raw.includes("PROBELAUF")) log("AUFTRAG");
    const json = (o, code = 200) => { res.writeHead(code, { "content-type": "application/json" }); res.end(JSON.stringify(o)); };
    const sse = (list) => { res.writeHead(200, { "content-type": "text/event-stream" }); for (const [e, d] of list) res.write((e ? `event: ${e}\n` : "") + `data: ${typeof d === "string" ? d : JSON.stringify(d)}\n\n`); res.end(); };
    const tool = pick(b.tools);
    if (req.url.includes("/messages")) {
      if (req.url.includes("count_tokens")) return json({ input_tokens: 10 });
      const done = raw.includes('"tool_result"');
      if (done) log("ANTWORT " + JSON.stringify(b.messages.at(-1)).slice(0, 700));
      const msg = { id: "msg_1", type: "message", role: "assistant", model: b.model ?? "test", content: [], stop_reason: null, stop_sequence: null, usage: { input_tokens: 1, output_tokens: 1 } };
      const use = tool && !done;
      const block = use ? { type: "tool_use", id: "toolu_1", name: tool.name, input: {} } : { type: "text", text: "" };
      const delta = use ? { type: "input_json_delta", partial_json: JSON.stringify(tool.args) } : { type: "text_delta", text: "fertig" };
      const stop = use ? "tool_use" : "end_turn";
      if (!b.stream) return json({ ...msg, content: [use ? { ...block, input: tool.args } : { type: "text", text: "fertig" }], stop_reason: stop });
      return sse([["message_start", { type: "message_start", message: msg }], ["content_block_start", { type: "content_block_start", index: 0, content_block: block }], ["content_block_delta", { type: "content_block_delta", index: 0, delta }], ["content_block_stop", { type: "content_block_stop", index: 0 }], ["message_delta", { type: "message_delta", delta: { stop_reason: stop, stop_sequence: null }, usage: { output_tokens: 1 } }], ["message_stop", { type: "message_stop" }]]);
    }
    if (req.url.includes("/responses")) {
      const done = raw.includes("function_call_output");
      if (done) log("ANTWORT " + JSON.stringify(b.input.at(-1)).slice(0, 700));
      const use = tool && !done;
      const item = use ? { type: "function_call", id: "fc_1", call_id: "call_1", name: tool.name, arguments: JSON.stringify(tool.args), status: "completed" } : { type: "message", id: "m_1", role: "assistant", status: "completed", content: [{ type: "output_text", text: "fertig", annotations: [] }] };
      const r = { id: "resp_1", object: "response", status: "completed", model: "test", output: [item], usage: { input_tokens: 1, output_tokens: 1, total_tokens: 2, input_tokens_details: { cached_tokens: 0 }, output_tokens_details: { reasoning_tokens: 0 } } };
      if (!b.stream) return json(r);
      return sse([["response.created", { type: "response.created", response: { ...r, status: "in_progress", output: [] } }], ["response.output_item.added", { type: "response.output_item.added", output_index: 0, item }], ["response.output_item.done", { type: "response.output_item.done", output_index: 0, item }], ["response.completed", { type: "response.completed", response: r }]]);
    }
    if (req.url.includes("/chat/completions")) {
      const last = (b.messages ?? []).filter((m) => m.role === "tool").at(-1);
      if (last) log("ANTWORT " + JSON.stringify(last).slice(0, 700));
      const use = tool && !last;
      const call = use && { index: 0, id: "call_1", type: "function", function: { name: tool.name, arguments: JSON.stringify(tool.args) } };
      const message = use ? { role: "assistant", content: null, tool_calls: [call] } : { role: "assistant", content: "fertig" };
      const fin = use ? "tool_calls" : "stop";
      const base = { id: "c1", created: 1, model: "test" };
      const usage = { prompt_tokens: 1, completion_tokens: 1, total_tokens: 2 };
      if (!b.stream) return json({ ...base, object: "chat.completion", choices: [{ index: 0, message, finish_reason: fin }], usage });
      return sse([["", { ...base, object: "chat.completion.chunk", choices: [{ index: 0, delta: message, finish_reason: null }] }], ["", { ...base, object: "chat.completion.chunk", choices: [{ index: 0, delta: {}, finish_reason: fin }], usage }], ["", "[DONE]"]]);
    }
    if (/generateContent/i.test(req.url)) {
      const decls = (b.tools ?? []).flatMap((t) => t.functionDeclarations ?? []).map((d) => ({ name: d.name, parameters: d.parametersJsonSchema ?? d.parameters }));
      const g = pick(decls);
      const done = raw.includes('"functionResponse"');
      if (done) log("ANTWORT " + JSON.stringify(b.contents.at(-1)).slice(0, 700));
      const part = g && !done ? { functionCall: { name: g.name, args: g.args } } : { text: '{"model_choice":"flash","reasoning":"x"}' };
      const r = { candidates: [{ index: 0, content: { role: "model", parts: [part] }, finishReason: "STOP" }], usageMetadata: { promptTokenCount: 1, candidatesTokenCount: 1, totalTokenCount: 2 } };
      return req.url.includes("stream") ? sse([["", r]]) : json(r);
    }
    if (req.url.includes("/models")) return json({ object: "list", data: [{ id: "test", object: "model" }] });
    json({ error: { message: "Probe", type: "not_found" } }, 404);
  });
}).listen(9911, "127.0.0.1", () => console.log("bereit"));
