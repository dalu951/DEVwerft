import { invoke } from "#lib/tauri";

/** Der Link nach draußen, den dieser Klick trifft. Von allein öffnet die Webansicht keinen. */
export function clickedLink(event: MouseEvent): string | null {
  if (event.defaultPrevented || event.button !== 0) return null;
  const target = (event.target as Element | null)?.closest<HTMLAnchorElement>('a[target="_blank"]');
  return target && /^https?:$/.test(target.protocol) ? target.href : null;
}

/** Öffnet einen Link im Browser des Nutzers. */
export const openLink = (url: string) => invoke<void>("link_open", { url });
