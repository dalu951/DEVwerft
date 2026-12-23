import { createServer } from "node:http";
import { appendFileSync, mkdirSync, rmSync } from "node:fs";
rmSync("target/bodies", { recursive: true, force: true });
mkdirSync("target/bodies", { recursive: true });
const texts = (v) => typeof v === "string" ? [v] : v && typeof v === "object" ? Object.values(v).flatMap(texts) : [];
createServer((req, res) => {
  const parts = [];
  req.on("data", (d) => parts.push(d));
  req.on("end", () => {
    const tag = req.url.split("/")[1].replace(/[^a-z-]/g, "");
    let body = Buffer.concat(parts).toString();
    try { body = texts(JSON.parse(body)).join("\n"); } catch {}
    if (body && tag) appendFileSync(`target/bodies/${tag}`, body + "\n");
    res.writeHead(400, { "content-type": "application/json" });
    res.end('{"error":{"message":"Probe","type":"invalid_request_error","code":400}}');
  });
}).listen(9911, "127.0.0.1", () => console.log("bereit"));
