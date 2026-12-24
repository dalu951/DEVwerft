// Kleiner WebDriver-Client für die Webansicht von Tauri. Die Schnittstelle ist ein
// W3C-Standard aus wenigen HTTP-Aufrufen; `tauri-driver` reicht sie nur an dieselben
// Treiber weiter (WebKitWebDriver, msedgedriver) und müsste in der CI erst gebaut werden.
import { spawn, spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import { setTimeout as pause } from "node:timers/promises";

/** Tasten, die der Standard als eigene Zeichen führt. */
export const KEY = {
  tab: "\uE004",
  shift: "\uE008",
  ctrl: "\uE009",
  enter: "\uE007",
  escape: "\uE00C",
  space: " ",
  down: "\uE015",
  up: "\uE013",
};

function freePort() {
  return new Promise((done, fail) => {
    const server = createServer();
    server.once("error", fail);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => done(port));
    });
  });
}

/** Eigener unsichtbarer Bildschirm: Auf einem geteilten nähmen sich die Fenster den Fokus weg. */
function openScreen() {
  return new Promise((done, fail) => {
    const server = spawn("Xvfb", ["-displayfd", "3", "-screen", "0", "1400x900x24", "-nolisten", "tcp"], {
      stdio: ["ignore", "ignore", "ignore", "pipe"],
    });
    let number = "";
    server.once("error", fail);
    server.once("exit", (code) => fail(new Error(`Xvfb endete mit ${code}`)));
    server.stdio[3].on("data", (chunk) => {
      number += chunk;
      if (number.endsWith("\n")) done({ display: `:${number.trim()}`, close: () => server.kill() });
    });
  });
}

/** Linux: WebKitGTK auf einem eigenen Bildschirm. */
async function webkit(binary, env, port) {
  const screen = await openScreen();
  const driver = spawn("WebKitWebDriver", [`--port=${port}`, "--host=127.0.0.1"], {
    env: { ...env, TAURI_AUTOMATION: "true", TAURI_WEBVIEW_AUTOMATION: "true", DISPLAY: screen.display, GDK_BACKEND: "x11" },
    stdio: ["ignore", "pipe", "pipe"],
    // Eigene Gruppe: Die App läuft auf Wunsch im Hintergrund weiter, wenn ihr Fenster schließt.
    detached: true,
  });
  return {
    driver,
    wanted: { "webkitgtk:browserOptions": { binary, args: [] } },
    quit: () => {
      try {
        process.kill(-driver.pid, "SIGKILL");
      } catch {
        // Schon beendet.
      }
      screen.close();
    },
  };
}

/** Windows: WebView2. Der Treiber muss zur installierten Fassung passen (scripts/edge-driver.ps1). */
function webview2(binary, env, port) {
  // Fester Ordner, sonst vergäße die Webansicht beim Neustart ihre Einstellungen.
  const userDataFolder = join(env.LOCALAPPDATA, "webansicht");
  const driver = spawn(process.env.DEVWERFT_EDGE_DRIVER ?? "msedgedriver", [`--port=${port}`], {
    env,
    stdio: ["ignore", "pipe", "pipe"],
    windowsHide: true,
  });
  return {
    driver,
    wanted: {
      browserName: "webview2",
      "ms:edgeOptions": { binary, args: [], webviewOptions: { userDataFolder } },
    },
    quit: async () => {
      // Samt App und allem, was sie gestartet hat.
      spawnSync("taskkill", ["/PID", String(driver.pid), "/T", "/F"], { stdio: "ignore" });
      // Erst wenn die Webansicht ihre Sperre hergibt, kann eine neue App denselben Ordner öffnen.
      for (let i = 0; i < 100 && existsSync(join(userDataFolder, "EBWebView", "lockfile")); i++) await pause(100);
    },
  };
}

/** Startet Treiber und App. Jede App hat ihre eigenen und stört keine andere. */
export async function launch(binary, env) {
  const windows = process.platform === "win32";
  const port = await freePort();
  const { driver, wanted, quit } = await (windows ? webview2 : webkit)(binary, env, port);
  let output = "";
  let gone = null;
  const collect = (chunk) => (output = (output + chunk).slice(-20_000));
  driver.stdout.on("data", collect);
  driver.stderr.on("data", collect);
  driver.once("error", (err) => (gone = err));
  driver.once("exit", (code) => (gone ??= new Error(`Der Treiber endete mit ${code}`)));

  const call = async (method, path, body) => {
    if (gone) throw new Error(`${gone.message}\n${output}`);
    const answer = await fetch(`http://127.0.0.1:${port}${path}`, {
      method,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(60_000),
    }).catch((err) => {
      throw new Error(`WebDriver ${path}: ${err.message}\n${output}`, { cause: err });
    });
    const { value } = await answer.json();
    if (!answer.ok) throw new Error(`WebDriver ${path}: ${value?.error} ${value?.message ?? ""}\n${output}`);
    return value;
  };

  try {
    for (let tries = 0; ; tries++) {
      try {
        if ((await call("GET", "/status")).ready) break;
      } catch (err) {
        if (gone || tries > 100) throw err;
      }
      await pause(50);
    }
    const { sessionId } = await call("POST", "/session", {
      capabilities: { alwaysMatch: wanted },
    });
    const at = `/session/${sessionId}`;
    await call("POST", `${at}/timeouts`, { script: 45_000 });
    if (windows) {
      // Die Seite verhält sich, als hätte ihr Fenster den Fokus, auch wenn ein anderes vorn liegt.
      await call("POST", `${at}/ms/cdp/execute`, { cmd: "Emulation.setFocusEmulationEnabled", params: { enabled: true } });
    }
    return {
      run: (script, ...args) => call("POST", `${at}/execute/sync`, { script, args }),
      runAsync: (script, ...args) => call("POST", `${at}/execute/async`, { script, args }),
      picture: async () => Buffer.from(await call("GET", `${at}/screenshot`), "base64"),
      /** Drückt die Tasten zusammen, etwa Strg und K. */
      press: (...keys) =>
        call("POST", `${at}/actions`, {
          actions: [
            {
              type: "key",
              id: "tastatur",
              actions: [
                ...keys.map((value) => ({ type: "keyDown", value })),
                ...keys.toReversed().map((value) => ({ type: "keyUp", value })),
              ],
            },
          ],
        }),
      type: (text) =>
        call("POST", `${at}/actions`, {
          actions: [
            {
              type: "key",
              id: "tastatur",
              actions: [...text].flatMap((value) => [
                { type: "keyDown", value },
                { type: "keyUp", value },
              ]),
            },
          ],
        }),
      output: () => output,
      async close() {
        // Unter Windows beendete der Treiber nur die App, ihre Webansicht bliebe verwaist zurück.
        if (!windows) await call("DELETE", at).catch(() => {});
        await quit();
      },
    };
  } catch (err) {
    await quit();
    throw err;
  }
}
