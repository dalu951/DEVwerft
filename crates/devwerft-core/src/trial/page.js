// Läuft in der Seite des Produkts. Findet Elemente so, wie ein Mensch sie
// benennt: nach Beschriftung, nicht nach Aufbau.
((op, ...args) => {
  const norm = (s) => (s ?? "").replace(/[\u00ad\u200b]/g, "").replace(/\s+/g, " ").trim().toLowerCase();
  const visible = (el) => {
    // Was in einem zugeklappten <details> steckt, hat Maße, ist aber nicht zu sehen.
    if (el.checkVisibility?.() === false) return false;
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
  // Überlebt mehrere Aufrufe, solange die Seite offen ist.
  const memory = (globalThis.__devwerft ??= { typed: new WeakMap(), marks: [], last: null, first: null });
  // Was der Klickweg selbst in ein Feld getippt hat, beweist nichts.
  const own = (el) => el.value && memory.typed.get(el) === el.value;
  const text = () => roots().map((r) => (r === document ? document.body?.innerText : [...r.children].map((c) => c.innerText ?? "").join(" ")) ?? "").join(" ")
    + " " + all(FIELDS).filter((el) => visible(el) && !own(el)).map((el) => (el.type === "password" ? "" : el.tagName === "SELECT" ? el.selectedOptions[0]?.text : el.value) ?? "").join(" ");
  const set = (el, value) => {
    const proto = { SELECT: HTMLSelectElement, TEXTAREA: HTMLTextAreaElement }[el.tagName] ?? HTMLInputElement;
    Object.getOwnPropertyDescriptor(proto.prototype, "value").set.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  };

  // Ab hier Bedienbarkeit (ADR-0072).
  // Übergänge zu Ende bringen, sonst wird ein halb eingeblendeter Text gemessen.
  const calm = () => {
    for (const a of document.getAnimations()) try { a.finish(); } catch { /* endlose laufen weiter */ }
  };
  const place = (el) => {
    // Sprache, Titel und Zoom gelten für die ganze Seite.
    if (el.matches("html, body, head *")) return { label: "", element: "page" };
    const raw = [el.innerText, el.getAttribute("aria-label"), el.labels?.[0]?.innerText, el.getAttribute("placeholder"), el.getAttribute("title")];
    const kinds = { "img, svg, canvas, [role=img]": "picture", "button, summary, [role=button], input[type=submit], input[type=button]": "button", "a, [role=link]": "link", [FIELDS]: "field" };
    return {
      label: (raw.find((s) => s?.trim()) ?? "").replace(/\s+/g, " ").trim().slice(0, 60),
      element: Object.entries(kinds).find(([selector]) => el.matches(selector))?.[1] ?? "part",
    };
  };
  const path = (el) => {
    const parts = [];
    for (let n = el; n?.tagName && n !== document.body && parts.length < 4; n = n.parentElement) {
      if (n.id) { parts.unshift(`#${CSS.escape(n.id)}`); break; }
      const same = [...(n.parentElement?.children ?? [])].filter((c) => c.tagName === n.tagName);
      parts.unshift(n.tagName.toLowerCase() + (same.length > 1 ? `:nth-of-type(${same.indexOf(n) + 1})` : ""));
    }
    return parts.join(" > ");
  };
  // Woran man sieht, wo die Tastatur steht. Unsichtbare Ränder zählen nicht.
  const looks = (el) => {
    const clear = (color) => color === "transparent" || /, 0\)$|\/ 0\)$/.test(color);
    const one = (n, pseudo) => {
      const s = getComputedStyle(n, pseudo);
      const line = (style, width, color) => (style === "none" || parseFloat(width) === 0 || clear(color) ? "" : style + width + color);
      const shadow = s.boxShadow.split(/,(?![^(]*\))/).filter((x) => !/, 0\)|\/ 0\)|transparent| 0px 0px 0px 0px/.test(x)).join();
      return [
        line(s.outlineStyle, s.outlineWidth, s.outlineColor), shadow === "none" ? "" : shadow, line(s.borderTopStyle, s.borderTopWidth, s.borderTopColor),
        line(s.borderBottomStyle, s.borderBottomWidth, s.borderBottomColor), line(s.borderLeftStyle, s.borderLeftWidth, s.borderLeftColor),
        s.backgroundColor, s.backgroundImage, s.color, s.textDecoration, s.fontWeight, s.opacity, s.transform, s.filter, pseudo ? s.content + s.width : "",
      ].join("|");
    };
    const near = [el, el.parentElement, el.parentElement?.parentElement, el.nextElementSibling, ...(el.labels ?? [])].filter(Boolean);
    return near.flatMap((n) => [one(n), one(n, "::before"), one(n, "::after")]).join("\n");
  };
  const NATIVE = `button, a[href], summary, ${FIELDS}`;
  const REACH = `${NATIVE}, [tabindex]:not([tabindex="-1"])`;
  const ACTS = `${REACH}, [onclick], [role=button], [role=link], [role=checkbox], [role=switch], [role=radio], [role=tab], [role=menuitem], [role=option], [role=slider]`;
  // Darin führen Pfeiltasten weiter, die Tabulatortaste erreicht nur einen Eintrag.
  const COMPOSITE = "[role=tablist], [role=menu], [role=menubar], [role=listbox], [role=grid], [role=tree], [role=radiogroup], [role=toolbar]";
  const TYPED = "textarea, [contenteditable=''], [contenteditable=true], input:not([type=checkbox], [type=radio], [type=button], [type=submit], [type=reset], [type=range], [type=color], [type=file], [type=image])";
  const active = () => {
    let el = document.activeElement;
    while (el?.shadowRoot?.activeElement) el = el.shadowRoot.activeElement;
    return el && el !== document.body && el !== document.documentElement ? el : null;
  };

  // Ab hier der Vergleich des Aussehens (ADR-0138).
  const boxesOf = (node) => {
    const range = document.createRange();
    range.selectNodeContents(node);
    return [...range.getClientRects()].filter((box) => box.width >= 4 && box.height >= 6);
  };
  const texts = () => roots().flatMap((root) => {
    const walker = document.createTreeWalker(root === document ? document.body : root, NodeFilter.SHOW_TEXT);
    const found = [];
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const el = node.parentElement;
      if (!node.data.trim() || !el || el.closest("script, style, noscript, svg, select, [aria-hidden=true]")) continue;
      if (el.checkVisibility?.({ opacityProperty: true, visibilityProperty: true }) === false) continue;
      found.push({ node, boxes: boxesOf(node) });
    }
    return found;
  });
  // Uhrzeiten, Tage und Grüße auf Deutsch und Englisch. Preise wie 3.50 gehören nicht dazu.
  const MONTHS = "(jan|feb|m[äa]r|apr|mai|may|jun|jul|aug|sep|o[ck]t|nov|de[zc])\\p{L}*\\.?";
  const UNITS = "(sekunde|minute|stunde|tag|woche|monat|jahr|second|hour|day|week|month|year)\\p{L}*";
  const TIME = new RegExp([
    "\\d{1,2}:\\d{2}", "\\d{1,2}([.]\\d{2})? ?(uhr|[ap]m)", "\\d{4}-\\d{2}-\\d{2}", "\\d{1,2}\\. ?\\d{1,2}\\.", "\\d{1,2}/\\d{1,2}/\\d{2,4}", "20\\d{2}",
    `\\d{1,2}\\.? ${MONTHS}`, `${MONTHS} \\d{1,4}`, `\\d+ ${UNITS}`,
    "(mon|diens|donners|frei|sams|sonn)tag", "mittwoch", "sonnabend", "(mon|tues|wednes|thurs|fri|satur|sun)day",
    "gute[nr]? (morgen|tag|abend|nacht)", "good (morning|afternoon|evening|night)",
  ].map((part) => `(?<![\\p{L}\\d])${part}(?![\\p{L}\\d])`).join("|"), "iu");

  const ops = {
    // Automatische Regeln nach WCAG 2.2 A und AA. `axe` liegt schon in der Seite.
    rules: async () => {
      calm();
      const found = await globalThis.axe.run(document, {
        runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"] },
        rules: { "target-size": { enabled: true } },
        resultTypes: ["violations", "incomplete"],
        iframes: false,
        elementRef: true,
      });
      return {
        barriers: found.violations.map((v) => ({
          rule: v.id,
          help: v.help,
          places: v.nodes.slice(0, 40).map((n) => ({
            ...place(n.element),
            selector: n.target.flat().join(" "),
            detail: `${n.html.slice(0, 160)} ${(n.failureSummary ?? "").replace(/\s+/g, " ").slice(0, 300)}`,
          })),
        })),
        unsure: found.incomplete.filter((v) => v.id === "color-contrast").flatMap((v) => v.nodes.map((n) => n.target.flat().join(" "))),
      };
    },
    // Merkt sich alles, was man anklicken kann, und wie es ohne Fokus aussieht.
    mark: () => {
      active()?.blur();
      calm();
      const modal = all("dialog, [aria-modal=true]").filter((el) => visible(el) && (el.matches(":modal") || el.getAttribute("aria-modal") === "true")).at(-1);
      const pointer = (el) => el && getComputedStyle(el).cursor === "pointer";
      // Ein Element mit Zeigerhand, das nichts Bedienbares enthält, ist ein selbst gebauter Knopf.
      const homemade = all("body *").filter((el) => pointer(el) && !pointer(el.parentElement) && !el.closest(`${ACTS}, label`)
        && !el.querySelector(`${ACTS}, label`) && (el.innerText?.trim() || el.querySelector("img, svg")));
      const here = (el) => {
        const box = el.getBoundingClientRect();
        return box.right + scrollX > 0 && box.bottom + scrollY > 0 && box.left < Math.max(innerWidth, document.documentElement.scrollWidth);
      };
      const list = [...new Set([...all(ACTS), ...homemade])].filter((el) => visible(el) && here(el) && !el.closest("[inert]")
        && !el.disabled && !el.closest("fieldset:disabled") && el.getAttribute("aria-disabled") !== "true" && (!modal || inside(el, modal)));
      memory.marks = list.map((el) => ({ el, look: looks(el), reached: false, dim: false }));
      memory.first = memory.last = null;
      return list.length;
    },
    // Wo steht die Tastatur nach einem Druck auf Tab?
    stop: () => {
      const el = active();
      if (!el) return { nowhere: true };
      calm();
      const same = el === memory.last;
      const round = !same && el === memory.first;
      memory.first ??= el;
      memory.last = el;
      const mark = memory.marks.find((m) => m.el === el);
      if (mark && !mark.reached) {
        mark.reached = true;
        mark.dim = visible(el) && !el.matches(TYPED) && looks(el) === mark.look;
      }
      // In einem Rahmen wandert der Fokus weiter, ohne dass man es hier sieht.
      return { same: same && !el.matches("iframe, video, audio"), round };
    },
    journey: () => {
      const tell = (el) => ({ ...place(el), selector: path(el), detail: el.outerHTML.slice(0, 160) });
      const reached = new Set(memory.marks.filter((m) => m.reached).map((m) => m.el));
      const covered = (el) => {
        const group = el.closest(COMPOSITE);
        if (group && [...reached].some((r) => inside(r, group))) return true;
        return el.type === "radio" && [...reached].some((r) => r.type === "radio" && r.name === el.name && r.form === el.form);
      };
      const missed = memory.marks.filter(({ el }) => el.isConnected && visible(el) && !reached.has(el) && !covered(el)
        // Was in etwas Erreichbarem liegt, löst dieses aus.
        && ![...reached].some((r) => r !== el && inside(el, r)));
      return {
        missed: missed.map((m) => tell(m.el)),
        dim: memory.marks.filter((m) => m.dim && m.el.isConnected).map((m) => tell(m.el)),
        last: memory.last?.isConnected ? [tell(memory.last)] : [],
      };
    },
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
      // Auf der ganzen Seite gemessen, verrät derselbe Ort, dass nichts mehr verrutscht.
      return { x, y, place: [Math.round(x + scrollX), Math.round(y + scrollY)] };
    },
    // Feld leeren. Datum, Zahl und Ähnliches lassen sich nicht tippen und werden gesetzt.
    prepare: (target, value) => {
      const el = find(target, true);
      if (!el) return { error: "not-found" };
      memory.typed.set(el, value);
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
    // Was sich auch ohne Änderung am Produkt ändert, in Pixeln des Fensters (ADR-0138).
    moving: () => {
      calm();
      const areas = [];
      const add = (box) => {
        const area = [Math.floor(box.left), Math.floor(box.top), Math.ceil(box.right), Math.ceil(box.bottom)];
        if (area[2] > 0 && area[3] > 0 && area[0] < innerWidth && area[1] < innerHeight && areas.length < 200) areas.push(area);
      };
      // Eine breitere Uhrzeit rückt ihre Zeile zurecht, deshalb zählt die ganze Zeile.
      const row = (el, box) => {
        let block = el;
        while (block.parentElement && getComputedStyle(block).display.startsWith("inline")) block = block.parentElement;
        const { left, right } = block.getBoundingClientRect();
        add({ left: Math.min(left, box.left), right: Math.max(right, box.right), top: box.top, bottom: box.bottom });
      };
      for (const el of all("time, [role=timer]").filter(visible)) row(el, el.getBoundingClientRect());
      for (const { node, boxes } of texts()) if (TIME.test(node.data)) boxes.forEach((box) => row(node.parentElement, box));
      for (const el of all("video, iframe").filter(visible)) add(el.getBoundingClientRect());
      for (const move of document.getAnimations().slice(0, 100)) {
        const { target } = move.effect ?? {};
        const length = Number(move.effect?.getComputedTiming().duration);
        if (move.playState !== "running" || !target || !length) continue;
        // Der ganze Weg zählt, nicht nur die Stelle, an der es gerade ist.
        const now = move.currentTime;
        const way = [0, 0.25, 0.5, 0.75, 0.999].map((part) => {
          move.currentTime = move.effect.getComputedTiming().delay + part * length;
          return target.getBoundingClientRect();
        });
        move.currentTime = now;
        const box = {
          left: Math.min(...way.map((w) => w.left)), right: Math.max(...way.map((w) => w.right)),
          top: Math.min(...way.map((w) => w.top)), bottom: Math.max(...way.map((w) => w.bottom)),
        };
        // Ein bewegter Hintergrund darf nicht die ganze Seite verdecken.
        if ((box.right - box.left) * (box.bottom - box.top) < (innerWidth * innerHeight) / 2) add(box);
      }
      return areas;
    },
    // Texte, die ein Mensch übereinander sieht. Verdeckt einer den anderen ganz, ist es Absicht.
    overlaps: () => {
      const lines = texts().flatMap(({ node, boxes }) => boxes.map((box) => ({ node, box }))).slice(0, 1500);
      const meet = (a, b) => {
        const left = Math.max(a.left, b.left), right = Math.min(a.right, b.right);
        const top = Math.max(a.top, b.top), bottom = Math.min(a.bottom, b.bottom);
        // Enge Zeilen berühren sich, ohne unleserlich zu sein.
        return right - left >= 6 && bottom - top >= 0.4 * Math.min(a.height, b.height) ? [(left + right) / 2, (top + bottom) / 2] : null;
      };
      const solid = (el) => {
        if (el.matches("img, video, canvas, iframe")) return true;
        const { backgroundColor, backgroundImage } = getComputedStyle(el);
        const alpha = /(?:^rgba\(.*, |\/ )([\d.]+)\)$/.exec(backgroundColor);
        return backgroundImage !== "none" || !alpha || Number(alpha[1]) > 0.8;
      };
      const seen = (a, b) => {
        a.parentElement.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
        const at = boxesOf(a).flatMap((x) => boxesOf(b).map((y) => meet(x, y))).find(Boolean);
        if (!at) return false;
        const stack = document.elementsFromPoint(...at);
        const [i, j] = [stack.indexOf(a.parentElement), stack.indexOf(b.parentElement)];
        if (i < 0 || j < 0) return false;
        const lower = i > j ? a.parentElement : b.parentElement;
        return !stack.slice(0, Math.max(i, j)).some((el) => !el.contains(lower) && solid(el));
      };
      const pairs = new Map();
      for (let i = 0; i < lines.length; i++) {
        for (let j = i + 1; j < lines.length; j++) {
          const [a, b] = [lines[i], lines[j]];
          if (a.node.parentElement === b.node.parentElement || !meet(a.box, b.box)) continue;
          const short = ({ node }) => node.data.replace(/\s+/g, " ").trim().slice(0, 40);
          pairs.set(`${short(a)}\n${short(b)}`, [a.node, b.node, short(a), short(b)]);
        }
      }
      const [x, y] = [scrollX, scrollY];
      const found = [...pairs.values()].slice(0, 40).filter(([a, b]) => seen(a, b)).slice(0, 5);
      scrollTo({ left: x, top: y, behavior: "instant" });
      return found.map(([, , a, b]) => [a, b]);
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
