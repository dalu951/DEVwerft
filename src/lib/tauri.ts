// Aufrufe in den Kern. Scheitert ein Befehl, steht seine Meldung hier schon in der Sprache
// der Oberfläche (ADR-0089). Deshalb `invoke` immer von hier holen.
import { invoke as call } from "@tauri-apps/api/core";
import { said } from "#lib/i18n/index.svelte";

export { Channel } from "@tauri-apps/api/core";

export async function invoke<T>(...args: Parameters<typeof call>): Promise<T> {
  try {
    return await call<T>(...args);
  } catch (err) {
    throw typeof err === "string" ? said(err) : err;
  }
}
