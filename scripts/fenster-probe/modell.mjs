// Nachgebautes Modell: lässt den Agenten eine Datei schreiben und antwortet dann.
import http from "node:http";
import { appendFileSync } from "node:fs";
const [port, target, log] = process.argv.slice(2);
http.createServer((req, res) => {
  let body = "";
  req.on("data", (d) => (body += d));
  req.on("end", () => {
    if (log) appendFileSync(log, `${req.method} ${req.url}\n`);
    if (!req.url.startsWith("/v1/messages") || req.url.includes("count_tokens")) {
      res.setHeader("content-type", "application/json");
      return res.end(JSON.stringify(req.url.includes("count_tokens") ? { input_tokens: 10 } : { data: [{ id: "test-modell", type: "model" }] }));
    }
    const ask = JSON.parse(body);
    const hasWrite = (ask.tools ?? []).some((t) => t.name === "Write");
    const done = JSON.stringify(ask.messages).includes('"tool_result"');
    const block = hasWrite && !done
      ? { type: "tool_use", id: "toolu_1", name: "Write", input: { file_path: target, content: "Hallo aus dem Agenten\n" } }
      : { type: "text", text: "Fertig." };
    const usage = { input_tokens: 10, output_tokens: 5 };
    const stop = block.type === "tool_use" ? "tool_use" : "end_turn";
    const base = { id: "msg_1", type: "message", role: "assistant", model: ask.model, usage };
    if (!ask.stream) {
      res.setHeader("content-type", "application/json");
      return res.end(JSON.stringify({ ...base, content: [block], stop_reason: stop, stop_sequence: null }));
    }
    res.setHeader("content-type", "text/event-stream");
    const send = (type, data) => res.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...data })}\n\n`);
    send("message_start", { message: { ...base, content: [], stop_reason: null, stop_sequence: null } });
    const tool = block.type === "tool_use";
    send("content_block_start", { index: 0, content_block: tool ? { ...block, input: {} } : { type: "text", text: "" } });
    send("content_block_delta", { index: 0, delta: tool ? { type: "input_json_delta", partial_json: JSON.stringify(block.input) } : { type: "text_delta", text: block.text } });
    send("content_block_stop", { index: 0 });
    send("message_delta", { delta: { stop_reason: stop, stop_sequence: null }, usage });
    send("message_stop", {});
    res.end();
  });
}).listen(Number(port), "127.0.0.1");
