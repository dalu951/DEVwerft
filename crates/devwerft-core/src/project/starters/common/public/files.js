// Zu jedem Eintrag: Fotos und Dateien ansehen, anhängen und entfernen. Fotos verkleinert und dreht schon
// der Browser, der Server entfernt danach alles, was nicht zum Bild gehört.
import { call, element } from "./api.js";
import { extendRows, run } from "./entries.js";

const MAX_FILE = 10 * 1024 * 1024;
const MAX_SIDE = 1920;
const ACCEPT = "image/*,.pdf,.txt,.csv,.docx,.xlsx,.pptx,.odt,.ods,.odp";
const ADD = "Foto oder Datei anhängen";

let files = [];

async function decode(file) {
  const address = URL.createObjectURL(file);
  try {
    const image = new Image();
    image.src = address;
    await image.decode();
    return image;
  } catch {
    throw new Error("Dieses Foto kann der Browser nicht öffnen. Speichere es als JPEG und versuche es noch einmal.");
  } finally {
    URL.revokeObjectURL(address);
  }
}

/** Ein Foto als JPEG in vernünftiger Größe, alles andere unverändert. */
async function prepare(file) {
  if (!file.type.startsWith("image/") && !/\.hei[cf]$/i.test(file.name)) return { name: file.name, content: file };
  const image = await decode(file);
  const scale = Math.min(1, MAX_SIDE / Math.max(image.naturalWidth, image.naturalHeight));
  const canvas = element("canvas");
  canvas.width = Math.max(1, Math.round(image.naturalWidth * scale));
  canvas.height = Math.max(1, Math.round(image.naturalHeight * scale));
  const paint = canvas.getContext("2d");
  // JPEG kennt nichts Durchsichtiges, ohne Grund würde es schwarz.
  paint.fillStyle = "white";
  paint.fillRect(0, 0, canvas.width, canvas.height);
  paint.drawImage(image, 0, 0, canvas.width, canvas.height);
  const content = await new Promise((resolve) => canvas.toBlob(resolve, "image/jpeg", 0.85));
  if (!content) throw new Error("Dieses Foto ließ sich nicht verkleinern.");
  return { name: `${file.name.replace(/\.[^.]*$/, "")}.jpg`, content };
}

async function attach(entry, chosen, button) {
  button.disabled = true;
  button.textContent = "Wird angehängt …";
  const failed = [];
  await run(async () => {
    for (const file of chosen) {
      try {
        const { name, content } = await prepare(file);
        if (content.size > MAX_FILE) throw new Error("Die Datei ist zu groß, höchstens 10 MB.");
        await call("POST", `/api/entries/${entry.id}/files?name=${encodeURIComponent(name)}`, content);
      } catch (error) {
        // Abgemeldet, gelöscht oder nur noch lesen: Der Rest ginge auch nicht.
        if ([401, 403, 404].includes(error.status)) throw error;
        failed.push(`${file.name}: ${error.message}`);
      }
    }
  });
  if (failed.length) document.getElementById("message").textContent = failed.join(" ");
  focus(entry);
}

/** Die Liste ist neu gebaut, der Knopf auch. Klappte das nicht, geht der alte wieder. */
function focus(entry) {
  const button = document.querySelector(`[data-attach="${entry.id}"]`);
  if (!button) return;
  button.disabled = false;
  button.textContent = ADD;
  button.focus();
}

function add(entry) {
  const input = element("input", { type: "file", accept: ACCEPT, multiple: true, hidden: true });
  const button = element("button", { type: "button", class: "quiet", "data-attach": entry.id, "aria-label": `${ADD}, ${entry.title}`, onclick: () => input.click() }, ADD);
  input.addEventListener("change", () => input.files.length && attach(entry, [...input.files], button));
  return [input, button];
}

function show(entry, file, readOnly) {
  const address = `/api/files/${file.id}`;
  const remove = async () => {
    await run(() => call("DELETE", address));
    focus(entry);
  };
  return element(
    "div",
    {},
    element("a", { href: address, target: "_blank", rel: "noopener" }, file.photo ? element("img", { src: address, alt: file.name, loading: "lazy" }) : file.name),
    ...(readOnly ? [] : [element("button", { type: "button", class: "quiet", "aria-label": `${file.name} entfernen`, onclick: remove }, "Entfernen")]),
  );
}

extendRows({
  async load() {
    files = await call("GET", "/api/files");
  },
  parts(entry, { readOnly }) {
    const mine = files.filter((file) => file.entry === entry.id);
    if (readOnly && !mine.length) return [];
    return [element("div", { class: "files" }, ...mine.map((file) => show(entry, file, readOnly)), ...(readOnly ? [] : add(entry)))];
  },
});
