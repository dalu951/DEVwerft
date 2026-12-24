// Startet einen Lauf einmal neu, wenn GitHub keinen freien Rechner für ihn hatte (ADR-0106).
// Solche Jobs gelten nach 15 Minuten als abgebrochen und machen den Lauf rot, obwohl im Code
// nichts falsch ist. Echte Fehler und überholte Läufe bleiben, wie sie sind.
//
//   GH_TOKEN=… GITHUB_REPOSITORY=besitzer/repo node scripts/rerun-missing.mjs <Lauf>
import { pathToFileURL } from "node:url";

const NO_RUNNER = /was not acquired by Runner/i;
const PASSED = ["success", "skipped", "neutral"];

/** Startet den Lauf neu, falls nur Rechner fehlten. Sagt, was geschah. */
export async function rerunMissing(run, call) {
  const { run_attempt: attempt } = await call("GET", `/actions/runs/${run}`);
  if (attempt !== 1) return `Lauf ${run} ist schon der ${attempt}. Versuch.`;
  const { jobs } = await call("GET", `/actions/runs/${run}/jobs?per_page=100`);
  const open = jobs.filter((job) => !PASSED.includes(job.conclusion));
  if (!open.length) return `In Lauf ${run} fehlt nichts.`;
  for (const job of open) {
    // Wer einen Rechner bekam, hat Schritte. Ohne Grund von GitHub war es ein überholter Lauf.
    const notes = job.steps.length ? [] : await call("GET", `/check-runs/${job.id}/annotations`);
    if (!notes.some((note) => NO_RUNNER.test(note.message))) return `„${job.name}“ scheiterte nicht an einem fehlenden Rechner.`;
  }
  await call("POST", `/actions/runs/${run}/rerun-failed-jobs`);
  return `Neu gestartet, weil kein Rechner frei war: ${open.map((job) => job.name).join(", ")}`;
}

async function github(method, path) {
  const answer = await fetch(`https://api.github.com/repos/${process.env.GITHUB_REPOSITORY}${path}`, {
    method,
    headers: { authorization: `Bearer ${process.env.GH_TOKEN}`, accept: "application/vnd.github+json" },
  });
  const text = await answer.text();
  if (!answer.ok) throw new Error(`${method} ${path}: ${answer.status} ${text}`);
  return text ? JSON.parse(text) : null;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  console.log(await rerunMissing(process.argv[2], github));
}
