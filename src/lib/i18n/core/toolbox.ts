// Meldungen aus toolbox (ADR-0104)
const messages: Record<string, string> = {
  "DEVwerft erreicht das Internet nicht. Prüfe deine Verbindung und versuch es noch einmal. Was schon geladen ist, bleibt erhalten.": "DEVwerft cannot reach the internet. Check your connection and try again. What has been downloaded is kept.",
  "{0} gibt die Datei gerade nicht heraus (Fehler {1}). Versuch es später noch einmal.": "{0} is not handing out the file right now (error {1}). Try again later.",
  "Der Download kam beschädigt an und wurde gelöscht. Versuch es noch einmal. Passiert es wieder, verändert vielleicht ein Virenscanner oder das Netz die Datei.": "The download arrived damaged and was deleted. Try again. If it happens again, a virus scanner or the network may be changing the file.",
  "Auf der Festplatte fehlen {}. Schaff etwas Platz und versuch es noch einmal.": "The disk needs {} more. Free up some space and try again.",
  "DEVwerft hat keine Schreibrechte im Ordner {0}. Prüfe, ob er dir gehört und ob ein Virenscanner ihn sperrt.": "DEVwerft may not write to the folder {0}. Check whether it belongs to you and whether a virus scanner blocks it.",
  "Für dieses System kann DEVwerft {0} nicht selbst installieren. Nimm die Seite des Herstellers und klicke danach auf „Erneut prüfen“.": "DEVwerft cannot install {0} itself on this system. Use the maker’s page and then click “Check again”.",
  "{0} ist geladen, startet aber nicht. Installiere es von der Seite des Herstellers und klicke danach auf „Erneut prüfen“.": "{0} is downloaded but does not start. Install it from the maker’s page and then click “Check again”.",
  "Der Agent ließ sich nicht installieren. Versuch es noch einmal oder nimm die Seite des Herstellers. npm meldet: {0}": "The agent could not be installed. Try again or use the maker’s page. npm says: {0}",
  "keine Einzelheiten": "no details",
  "Die neue Fassung von {0} läuft auf diesem Rechner nicht. Die bisherige ist wieder da und funktioniert weiter wie zuvor.": "The new version of {0} does not run on this computer. The previous one is back and works as before.",
  "Gerade arbeitet noch ein Programm. DEVwerft erneuert seine Werkzeuge, sobald nichts mehr läuft.": "A program is still working. DEVwerft updates its tools as soon as nothing is running.",
  "Es wird schon etwas installiert.": "Something is already being installed.",
  "Angehalten. Beim nächsten Mal geht es an derselben Stelle weiter.": "Stopped. Next time it continues where it left off.",
  "Beim Speichern ging etwas schief. Versuch es noch einmal.": "Something went wrong while saving. Try again.",
  "Die Anmeldung wurde nicht abgeschlossen. Klicke noch einmal auf „Anmelden“ und bestätige sie im Browser.": "The sign-in was not completed. Click “Sign in” again and confirm it in the browser.",
  "{name} fehlt auf diesem Rechner. Unter „Einrichtung“ installiert DEVwerft es für dich.": "{name} is missing on this computer. Under “Setup” DEVwerft installs it for you.",
  "{program} konnte nicht gestartet werden: {err}": "{program} could not be started: {err}",
};
export default messages;
