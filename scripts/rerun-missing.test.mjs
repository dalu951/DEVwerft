import { expect, test } from "vitest";
import { rerunMissing } from "./rerun-missing.mjs";

const NOT_ACQUIRED = "The job was not acquired by Runner of type hosted even after multiple attempts";
const good = { id: 1, name: "rust", conclusion: "success", steps: [{}] };
const mac = { id: 2, name: "native (macos-15-intel)", conclusion: "cancelled", steps: [] };

/** GitHub mit einem Lauf. Merkt sich, was neu gestartet wurde. */
function github({ attempt = 1, jobs, notes = {} }) {
  const restarted = [];
  const call = async (method, path) => {
    if (method === "POST") return void restarted.push(path);
    if (path.endsWith("/annotations")) return (notes[path.split("/")[2]] ?? []).map((message) => ({ message }));
    return path.includes("/jobs") ? { jobs } : { run_attempt: attempt };
  };
  return { call, restarted };
}

test("startet neu, wenn nur ein Rechner fehlte", async () => {
  const { call, restarted } = github({ jobs: [good, mac], notes: { 2: [NOT_ACQUIRED] } });
  expect(await rerunMissing(7, call)).toContain("native (macos-15-intel)");
  expect(restarted).toEqual(["/actions/runs/7/rerun-failed-jobs"]);
});

test.each([
  ["beim zweiten Versuch", { attempt: 2, jobs: [mac], notes: { 2: [NOT_ACQUIRED] } }],
  ["bei einem überholten Lauf", { jobs: [good, mac], notes: { 2: ["Canceling since a higher priority waiting request exists"] } }],
  ["bei einem Abbruch ohne Grund", { jobs: [mac] }],
  ["wenn daneben etwas wirklich scheiterte", { jobs: [mac, { ...good, id: 3, conclusion: "failure" }], notes: { 2: [NOT_ACQUIRED] } }],
  ["wenn nichts fehlt", { jobs: [good, { ...good, conclusion: "skipped" }] }],
])("lässt den Lauf in Ruhe %s", async (_, state) => {
  const { call, restarted } = github(state);
  await rerunMissing(7, call);
  expect(restarted).toEqual([]);
});
