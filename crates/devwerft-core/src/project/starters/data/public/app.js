import { showEntries } from "./entries.js";

showEntries().catch((error) => {
  document.getElementById("message").textContent = error.message;
});
