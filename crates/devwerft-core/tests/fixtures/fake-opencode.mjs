#!/usr/bin/env node
// Nachgestelltes OpenCode: antwortet mit den Texten neben dem Projektordner
// und hält dort fest, womit der Lauf gestartet wurde.
import { readFileSync, writeFileSync } from "node:fs";

const [first, ...rest] = process.argv.slice(2);
const answer = (name) => process.stdout.write(readFileSync(`../${name}`));
if (first === "--version") {
  answer("version");
} else if (first === "debug" || rest[0] === "debug") {
  answer("agents");
} else if (first === "run" || first === "acp") {
  const { OPENCODE_CONFIG, OPENCODE_CONFIG_CONTENT, OPENCODE_PASSWORD, OPENCODE_SERVER_PASSWORD, PWD } = process.env;
  const facts = {
    args: JSON.stringify([first, ...rest]),
    config: OPENCODE_CONFIG_CONTENT,
    rules: OPENCODE_CONFIG ? readFileSync(OPENCODE_CONFIG, "utf8") : "{}",
    pwd: PWD,
    password: OPENCODE_PASSWORD,
    "server-password": OPENCODE_SERVER_PASSWORD,
  };
  for (const [name, text] of Object.entries(facts)) writeFileSync(`../${name}`, text ?? "");
}
