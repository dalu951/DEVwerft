import { upload } from "./config.js";

export function checkUpload(file) {
  if (file.size > upload.maxBytes) return "zu groß";
  if (!upload.allowed.includes(file.type)) return "Dateityp nicht erlaubt";
  return null;
}
