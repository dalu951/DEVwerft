// Läuft in der Seite des Produkts. Findet Elemente so, wie ein Mensch sie
// benennt: nach Beschriftung, nicht nach Aufbau.
((op, ...args) => {
  const norm = (s) => (s ?? "").replace(/[\u00ad\u200b]/g, "").replace(/\s+/g, " ").trim().toLowerCase();
  const visible = (el) => {
    const box = el.getBoundingClientRect();
    const style = getComputedStyle(el);
    return box.width > 0 && box.height > 0 && style.visibility !== "hidden" && style.display !== "none" && Number(style.opacity) > 0;
  };
  const roots = (root = document) => {
    const found = [root];
    for (const el of root.querySelectorAll("*")) if (el.shadowRoot) found.push(...roots(el.shadowRoot));
    return found;
  };
  const all = (selector) => roots().flatMap((r) => [...r.querySelectorAll(selector)]);
  const FIELDS = "input:not([type=hidden]), textarea, select, [contenteditable=''], [contenteditable=true]";
  const CONTROLS = `button, a[href], summary, label, [role], [onclick], [tabindex], ${FIELDS}`;
  const names = (el) => {
    const labelled = (el.getAttribute("aria-labelledby") ?? "").split(/\s+/).filter(Boolean)
      .map((id) => el.getRootNode().getElementById?.(id)?.textContent ?? "").join(" ");
    const button = el.tagName === "INPUT" && ["submit", "button", "reset"].includes(el.type);
    const field = el.matches(FIELDS);
    return [
      el.getAttribute("aria-label"), labelled,
      ...[...(el.labels ?? [])].map((l) => l.innerText),
      el.getAttribute("placeholder"), el.getAttribute("title"), el.getAttribute("alt"),
      el.querySelector?.("img[alt]")?.getAttribute("alt"),
      button ? el.value : null, field ? el.getAttribute("name") : null,
      field ? null : el.innerText,
    ].map(norm).filter(Boolean);
  };
  const find = (target, fields) => {
    if (target.startsWith("css:")) {
      try { return all(target.slice(4).trim()).find(visible) ?? null; } catch { return null; }
    }
    const wanted = norm(target).replace(/[:*]+$/, "").trim();
    const strip = (n) => n.replace(/[:*]+$/, "").trim();
    // Eine eigene Gestaltung verbirgt oft das Kästchen und zeigt nur die Beschriftung.
    const controls = all(fields ? FIELDS : CONTROLS).filter(visible);
    const exact = controls.filter((el) => names(el).some((n) => strip(n) === wanted));
    const loose = controls.filter((el) => names(el).some((n) => n.includes(wanted)));
    const inner = (list) => list.find((el) => !list.some((o) => o !== el && el.contains(o)));
    const found = inner(exact) ?? inner(loose);
    if (found || fields) return found ?? null;
    return inner(all("body *").filter((el) => visible(el) && norm(el.innerText) === wanted)) ?? null;
  };
  const deepest = (x, y) => {
    let el = document.elementFromPoint(x, y);
    while (el?.shadowRoot) {
      const next = el.shadowRoot.elementFromPoint(x, y);
      if (!next || next === el) break;
      el = next;
    }
    return el;
  };
  const inside = (el, outer) => {
    for (let n = el; n; n = n.parentNode ?? n.host) if (n === outer) return true;
    return false;
  };
  const label = (el) => (names(el)[0] ?? el.tagName.toLowerCase()).slice(0, 60);
  const text = () => roots().map((r) => (r === document ? document.body?.innerText : [...r.children].map((c) => c.innerText ?? "").join(" ")) ?? "").join(" ")
    + " " + all(FIELDS).filter(visible).map((el) => (el.type === "password" ? "" : el.tagName === "SELECT" ? el.selectedOptions[0]?.text : el.value) ?? "").join(" ");
  const set = (el, value) => {
    const proto = { SELECT: HTMLSelectElement, TEXTAREA: HTMLTextAreaElement }[el.tagName] ?? HTMLInputElement;
    Object.getOwnPropertyDescriptor(proto.prototype, "value").set.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  };

  const ops = {
    state: () => ({
      empty: norm(text()) === "" && !all("img, svg, canvas, video, iframe, button, input, select, textarea").some(visible),
      width: Math.max(window.innerWidth, document.documentElement?.scrollWidth ?? 0),
    }),
    has: (wanted) => norm(text()).includes(norm(wanted)),
    // Wohin man klicken muss, oder warum das nicht geht.
    locate: (target, fields) => {
      const el = find(target, fields);
      if (!el) return { error: "not-found" };
      if (el.disabled || el.closest("fieldset:disabled") || el.getAttribute("aria-disabled") === "true") return { error: "disabled" };
      el.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
      const box = el.getClientRects()[0] ?? el.getBoundingClientRect();
      const x = Math.min(Math.max(box.left + box.width / 2, 1), window.innerWidth - 1);
      const y = Math.min(Math.max(box.top + box.height / 2, 1), window.innerHeight - 1);
      const top = deepest(x, y);
      const mine = top && (inside(top, el) || inside(el, top) || [...(el.labels ?? [])].some((l) => inside(top, l)));
      if (!mine) return { error: "covered", by: top ? label(top) : "" };
      return { x, y };
    },
    // Feld leeren. Datum, Zahl und Ähnliches lassen sich nicht tippen und werden gesetzt.
    prepare: (target, value) => {
      const el = find(target, true);
      if (!el) return { error: "not-found" };
      if (el.tagName === "INPUT" && ["date", "time", "datetime-local", "month", "week", "color", "range"].includes(el.type)) {
        set(el, value);
        return { done: true };
      }
      el.focus();
      if (el.select) el.select();
      else getSelection().selectAllChildren(el);
      if (value === "" && "value" in el) set(el, "");
      return { done: value === "" };
    },
    choose: (target, value) => {
      const el = find(target, true);
      if (!el || el.tagName !== "SELECT") return { error: "not-found" };
      const options = [...el.options];
      const option = options.find((o) => norm(o.text) === norm(value)) ?? options.find((o) => norm(o.text).includes(norm(value)));
      if (!option) return { error: "not-found", by: options.map((o) => o.text).join(", ").slice(0, 200) };
      if (el.disabled || option.disabled) return { error: "disabled" };
      set(el, option.value);
      return {};
    },
    // Was ein Besucher sieht, kurz genug für einen Auftrag.
    outline: () => {
      const lines = all(`h1, h2, h3, ${CONTROLS}`).filter(visible).map((el) => {
        const name = /^H[1-3]$/.test(el.tagName) ? norm(el.innerText) : names(el)[0];
        const kind = el.type && el.tagName === "INPUT" ? `input ${el.type}` : el.tagName.toLowerCase();
        return name ? `${kind}: ${name.slice(0, 80)}` : null;
      }).filter(Boolean);
      return [...new Set(lines)].slice(0, 60).join("\n") + "\n\n" + (document.body?.innerText ?? "").replace(/\s+/g, " ").trim().slice(0, 1500);
    },
  };
  return ops[op](...args);
})
