// Spielt `ecc doctor --json`: alles eingerichtet.
console.log(
  JSON.stringify({
    packageVersion: "2.2.0",
    results: [{ adapter: { id: "claude-home", target: "claude" }, status: "ok", issues: [] }],
  }),
);
