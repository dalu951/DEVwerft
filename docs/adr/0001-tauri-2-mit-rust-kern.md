# ADR-0001: Tauri 2 mit Rust-Kern

- **Status:** angenommen (2026-12-18)
- **Kontext:** Devwerft soll auf Windows, macOS, Linux, iOS und Android laufen und einen Rust-Kern haben.
- **Optionen:** Tauri 2 · Electron · Flutter · reines Rust-UI (Slint, Dioxus)
- **Entscheidung:** Tauri 2. Ein Code-Stand für alle fünf Plattformen, Rust-Kern, kleine Installationsgröße, feingranulare Capabilities.
- **Folgen:** Mobile-Builds brauchen Xcode bzw. Android SDK. Die Oberfläche läuft in der System-WebView.
