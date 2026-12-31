/** Entwurf eines neuen Kommentars zu einem Abschnitt, optional zu einer Zeile. */
export interface ReviewDraft {
  path: string;
  hunk: string;
  line: number | null;
  excerpt: string;
  text: string;
}
