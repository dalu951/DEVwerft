import { showEntries } from "./entries.js";
import "./files.js";
import "./transfer.js";

showEntries().catch((error) => {
  document.getElementById("message").textContent = error.message;
});
