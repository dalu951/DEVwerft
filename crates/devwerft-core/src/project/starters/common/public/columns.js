// Welche Spalten eine eingelesene oder gespeicherte Tabelle hat. Bekommt ein Eintrag ein neues Feld,
// kommt es hier dazu. `kind` ist "text" (ohne Angabe), "number", "date" (JJJJ-MM-TT) oder "yesNo".
// `also` sind weitere Überschriften, an denen die Spalte erkannt wird.
export const columns = [
  { field: "title", label: "Titel", also: ["Name", "Bezeichnung", "Eintrag"], required: true },
  { field: "note", label: "Notiz", also: ["Bemerkung", "Beschreibung", "Kommentar"] },
  { field: "done", label: "Erledigt", kind: "yesNo", also: ["Fertig"] },
];
