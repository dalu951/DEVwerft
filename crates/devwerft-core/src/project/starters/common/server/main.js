// Startet das Produkt. PORT, HOST, PUBLIC_URL und DATA_DIR kommen aus der Umgebung,
// ohne Angaben läuft es nur auf diesem Rechner.
const [major, minor] = process.versions.node.split(".").map(Number);
if (major < 22 || (major === 22 && minor < 13)) {
  console.error(`Dieses Produkt braucht Node.js ab 22.13, installiert ist ${process.versions.node}.`);
  process.exit(1);
}

try {
  // Erst nach der Prüfung laden, ältere Versionen kennen node:sqlite nicht.
  const { readConfig } = await import("./config.js");
  const { startApp } = await import("./app.js");
  const config = readConfig(process.env);
  const app = await startApp(config);
  console.log(`Bereit: ${config.publicUrl ?? app.url}`);
  for (const signal of ["SIGINT", "SIGTERM"]) {
    process.once(signal, () => app.close().then(() => process.exit(0)));
  }
} catch (error) {
  console.error(error.code === "EADDRINUSE" ? `Der Port ist schon belegt: ${error.port}` : error.message);
  process.exit(1);
}
