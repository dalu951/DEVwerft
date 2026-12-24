import { afterEach, describe, expect, it } from "vitest";
import { i18n, said } from "./index.svelte";
import { parseTemplate, translator } from "./said";

describe("translator", () => {
  const en = translator({
    "Ungültiger Pfad: {0}": "Invalid path: {0}",
    "Git-Fehler: {0}": "Git error: {0}",
    "Es ist nichts geändert. {e}": "Nothing was changed. {e}",
    "{0} bietet dieser Dienst nicht an": "Not supported: {0}",
    "Kommentare": "comments",
    "nicht lesbar": "not readable",
    "{first} und {second}": "{first} and {second}",
    "{} Antworten auf {} Anfragen": "{1} requests, {0} answers",
    "{scope} ist aufgebraucht ({:.2} $ von {:.2} $).": "{scope} is used up (${} of ${}).",
    "Phase {id} hat noch Aufgaben": "Phase {id} still has tasks",
    "{what} hat noch Aufgaben": "{what} still has some tasks",
    "Aufgabe {id} hängt an {id}": "Task {id} depends on itself",
  });

  it("setzt die Werte ein und lässt sie unverändert", () => {
    expect(en("Ungültiger Pfad: /tmp/Straße: {0} $&")).toBe("Invalid path: /tmp/Straße: {0} $&");
  });

  it("übersetzt auch Meldungen, die in einer anderen stecken", () => {
    expect(en("Es ist nichts geändert. Git-Fehler: locked")).toBe("Nothing was changed. Git error: locked");
    expect(en("Kommentare bietet dieser Dienst nicht an")).toBe("Not supported: comments");
    expect(en("package.json: nicht lesbar")).toBe("package.json: not readable");
  });

  it("zählt namenlose Platzhalter wie Rust", () => {
    expect(en("2 Antworten auf 3 Anfragen")).toBe("3 requests, 2 answers");
    expect(en("Das Budget ist aufgebraucht (3.10 $ von 3.00 $).")).toBe("Das Budget is used up ($3.10 of $3.00).");
  });

  it("nimmt den Satz mit dem meisten festen Text", () => {
    expect(en("Phase p1 hat noch Aufgaben")).toBe("Phase p1 still has tasks");
  });

  it("verlangt für denselben Namen denselben Wert", () => {
    expect(en("Aufgabe A hängt an A")).toBe("Task A depends on itself");
    expect(en("Aufgabe A hängt an B")).toBe("Aufgabe A hängt an B");
  });

  it("behält Fehlercodes und übersetzt mehrere Zeilen einzeln", () => {
    expect(en("[invalid_path] Ungültiger Pfad: a")).toBe("[invalid_path] Invalid path: a");
    expect(en("Ungültiger Pfad: a\nGit-Fehler: b")).toBe("Invalid path: a\nGit error: b");
    expect(en("nicht lesbar\nGit-Fehler: b")).toBe("not readable\nGit error: b");
  });

  it("lässt fremde Texte stehen", () => {
    const text = "Ich habe zwei Dateien geändert:\nKommentare\nREADME: Kommentare";
    expect(en(text)).toBe(text);
    expect(en("Ich habe a.ts und b.ts geändert.")).toBe("Ich habe a.ts und b.ts geändert.");
    expect(en("Ungültiger Pfad: a und b")).toBe("Invalid path: a and b");
  });

  it("zerlegt Sätze mit Formatangaben", () => {
    expect(parseTemplate("{a:?} und {}")).toEqual({ pieces: ["", " und ", ""], names: ["a", "0"] });
  });
});

describe("said", () => {
  afterEach(() => i18n.set("de"));

  it("übersetzt nur in der englischen Oberfläche", () => {
    const text = "Der Zielordner ist bereits belegt: /tmp/a";
    i18n.set("de");
    expect(said(text)).toBe(text);
    i18n.set("en");
    expect(said(text)).toBe("The target folder is already in use: /tmp/a");
  });
});
