import { defineConfig } from "vite";
import adapter from "@sveltejs/adapter-static";
import { sveltekit } from "@sveltejs/kit/vite";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";
// @ts-expect-error type error without @types/node package
import process from "node:process";
const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(() => ({
  // Tauri hat keinen Node-Server für SSR, daher adapter-static mit Fallback
  // auf index.html (SPA-Modus). Seit SvelteKit 3 steht die Konfiguration hier
  // statt in svelte.config.js. Siehe https://v2.tauri.app/start/frontend/sveltekit/
  plugins: [
    sveltekit({
      preprocess: vitePreprocess(),
      adapter: adapter({
        fallback: "index.html",
      }),
    }),
  ],

  build: {
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            {
              // Sprachdateien trennen, damit kein einzelner Chunk über 500 kB wächst.
              name: "i18n-core",
              test: /[\\/]src[\\/]lib[\\/]i18n[\\/]core[\\/]/,
              priority: 2,
            },
            {
              name: "i18n-messages",
              test: /[\\/]src[\\/]lib[\\/]i18n[\\/]messages[\\/]/,
              priority: 1,
              maxSize: 300_000,
            },
          ],
        },
      },
    },
  },

  // Nur Tests der Oberfläche; die Übungsprojekte der Modell-Evals
  // (crates/…/evals/fixtures) bringen eigene node:test-Dateien mit.
  test: {
    include: ["src/**/*.{test,spec}.{js,ts}", "scripts/**/*.{test,spec}.{js,mjs,ts}"],
    coverage: {
      provider: "v8",
      reporter: ["text", "json-summary"],
      include: ["src/lib/**/*.ts"],
      exclude: ["src/lib/**/*.test.ts", "src/lib/i18n/messages/**"],
    },
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    // Das Handbuch in der App kommt aus docs/ (src/lib/handbook.ts).
    fs: { allow: ["docs/handbuch"] },
    host: host || "127.0.0.1",
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
