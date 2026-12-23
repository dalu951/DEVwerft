// Läuft in der Seite des Produkts. Nennt, was gerade zu sehen ist, und beschreibt
// ein gewähltes Element. Verändert die Seite nur für das Bild mit Rahmen.
((op, ...args) => {
  const KEPT = Symbol.for("devwerft.preview");
  const norm = (s) => (s ?? "").replace(/[\u00ad\u200b]/g, "").replace(/\s+/g, " ").trim();
  const FIELDS = ["INPUT", "TEXTAREA", "SELECT"];
  const MEDIA = ["IMG", "svg", "PICTURE", "VIDEO", "CANVAS"];
  const HIDDEN = ["SCRIPT", "STYLE", "TEMPLATE", "NOSCRIPT", "OPTION", "BR", "HEAD"];
  const all = (root = document.body) => {
    const found = [];
    for (const el of root ? [root, ...root.querySelectorAll("*")] : []) {
      if (el.parentElement?.closest("svg, picture")) continue;
      if (el.nodeType === 1) found.push(el);
      if (el.shadowRoot) for (const inner of el.shadowRoot.children) found.push(...all(inner));
    }
    return found;
  };
  const up = (el) => el.parentElement ?? (el.getRootNode() instanceof ShadowRoot ? el.getRootNode().host : null);
  const inside = (el, outer) => {
    for (let n = el; n; n = up(n)) if (n === outer) return true;
    return false;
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
  // Der sichtbare Ausschnitt eines Elements, falls man es an irgendeiner Stelle trifft.
  const seen = (el) => {
    const style = getComputedStyle(el);
    if (style.visibility === "hidden" || Number(style.opacity) === 0) return null;
    const r = el.getBoundingClientRect();
    const [x, y] = [Math.max(r.left, 0), Math.max(r.top, 0)];
    const [w, h] = [Math.min(r.right, innerWidth) - x, Math.min(r.bottom, innerHeight) - y];
    if (w < 4 || h < 4) return null;
    const spots = [[0.5, 0.5], [0.1, 0.1], [0.9, 0.1], [0.1, 0.9], [0.9, 0.9]];
    const hit = spots.some(([a, b]) => {
      const top = deepest(x + w * a, y + h * b);
      return top && inside(top, el);
    });
    return hit ? { x, y, w, h } : null;
  };
  const textNode = (el) => {
    const nodes = [...el.childNodes].filter((n) => n.nodeType === 3 && norm(n.data));
    return nodes.length === 1 && !FIELDS.includes(el.tagName) ? nodes[0] : null;
  };
  const kind = (el) => {
    const role = el.getAttribute("role");
    if (el.tagName === "BUTTON" || role === "button" || (el.tagName === "INPUT" && ["submit", "button", "reset"].includes(el.type))) return "button";
    if (el.tagName === "A" || role === "link") return "link";
    if (/^H[1-6]$/.test(el.tagName) || role === "heading") return "heading";
    if (MEDIA.includes(el.tagName)) return "image";
    if (FIELDS.includes(el.tagName)) return "field";
    if (el === document.body) return "page";
    return textNode(el) ? "text" : "area";
  };
  const label = (el) => {
    const field = FIELDS.includes(el.tagName);
    const names = [
      el.getAttribute("aria-label"),
      field ? el.labels?.[0]?.innerText : null,
      field && ["submit", "button", "reset"].includes(el.type) ? el.value : null,
      el.getAttribute("placeholder"), el.getAttribute("alt"),
      textNode(el)?.data,
      ["button", "link", "heading"].includes(kind(el)) ? el.innerText : null,
      field || el === document.body ? null : el.querySelector("h1, h2, h3, h4, legend, label")?.innerText,
      field || el === document.body ? null : el.innerText,
      el.getAttribute("title"),
    ];
    return (names.map(norm).find(Boolean) ?? "").slice(0, 60);
  };
  const selector = (el) => {
    const parts = [];
    for (let n = el; n && n !== document.documentElement; n = n.parentElement) {
      const root = n.getRootNode();
      if (n.id && root.querySelectorAll(`#${CSS.escape(n.id)}`).length === 1) {
        parts.unshift(`#${CSS.escape(n.id)}`);
        break;
      }
      const tag = n.localName;
      const same = [...(n.parentNode?.children ?? [])].filter((c) => c.localName === tag);
      parts.unshift(same.length > 1 ? `${tag}:nth-of-type(${same.indexOf(n) + 1})` : tag);
    }
    const own = parts.join(" > ");
    const root = el.getRootNode();
    return root instanceof ShadowRoot ? `${selector(root.host)} >>> ${own}` : own;
  };
  const dark = () => {
    const theme = document.documentElement.dataset.theme;
    return theme ? theme === "dark" : matchMedia("(prefers-color-scheme: dark)").matches;
  };

  // ---- Woher das Aussehen kommt ----
  const rules = (start) => {
    const found = [];
    const walk = (list) => {
      for (const rule of list) {
        if (rule.media && !matchMedia(rule.media.mediaText).matches) continue;
        if (rule.selectorText !== undefined) found.push(rule);
        try {
          if (rule.cssRules?.length) walk(rule.cssRules);
          if (rule.styleSheet) walk(rule.styleSheet.cssRules);
        } catch { /* fremde Datei */ }
      }
    };
    const sheets = [...document.styleSheets, ...document.adoptedStyleSheets];
    for (let el = start; el; el = up(el)) {
      const root = el.getRootNode();
      if (root instanceof ShadowRoot) sheets.push(...root.styleSheets, ...root.adoptedStyleSheets);
    }
    for (const sheet of new Set(sheets)) {
      try { walk(sheet.cssRules); } catch { /* fremde Datei */ }
    }
    return found;
  };
  const variables = (text) => [...(text ?? "").matchAll(/var\(\s*--([\w-]+)/g)].map((m) => m[1]);
  // Eigene Zwischennamen (`--knopf: var(--color-primary)`) führen zur Variable des Designs.
  const known = (name, list, tokens, depth = 3) => {
    if (tokens.includes(name)) return [name];
    if (!depth) return [];
    return list.flatMap((r) => variables(r.style.getPropertyValue(`--${name}`))).flatMap((n) => known(n, list, tokens, depth - 1));
  };
  // Welche Variable den sichtbaren Wert wirklich bestimmt, zeigt der Vergleich.
  const paint = (el, list, tokens, prop, written, prefix, inherited) => {
    for (let n = el; n; n = inherited ? up(n) : null) {
      const styles = [n.style, ...list.filter((r) => { try { return n.matches(r.selectorText); } catch { return false; } }).map((r) => r.style)];
      const names = [...new Set(styles.flatMap((s) => written.flatMap((w) => variables(s.getPropertyValue(w)))))]
        .flatMap((name) => known(name, list, tokens)).filter((name) => name.startsWith(prefix));
      const actual = getComputedStyle(n)[prop];
      const probe = document.createElement("div");
      n.ownerDocument.body.append(probe);
      const match = names.find((name) => {
        probe.style[prop] = `var(--${name})`;
        return getComputedStyle(probe)[prop] === actual;
      });
      probe.remove();
      if (match) return match;
    }
    return null;
  };
  const paints = (el, tokens) => {
    const list = rules(el);
    const style = getComputedStyle(el);
    const found = [];
    const add = (part, name) => name && found.push({ part, token: name });
    if (norm(el.innerText) || FIELDS.includes(el.tagName)) {
      add("text", paint(el, list, tokens, "color", ["color"], "color-", true));
    }
    add("background", paint(el, list, tokens, "backgroundColor", ["background-color", "background"], "color-", false));
    if (parseFloat(style.borderTopWidth) > 0) {
      add("border", paint(el, list, tokens, "borderTopColor", ["border-color", "border-top-color", "border", "border-top"], "color-", false));
    }
    if (norm(el.innerText)) add("font", paint(el, list, tokens, "fontFamily", ["font-family", "font"], "font-", true));
    add("corners", paint(el, list, tokens, "borderTopLeftRadius", ["border-top-left-radius", "border-radius"], "radius-", false));
    return found;
  };

  // Svelte und React nennen im Entwicklungsmodus Datei und Zeile.
  const origin = (el) => {
    const svelte = el.__svelte_meta?.loc;
    if (svelte?.file) return { file: String(svelte.file), line: Number(svelte.line) || 1 };
    const fiber = Object.keys(el).find((k) => k.startsWith("__reactFiber$"));
    const react = fiber && el[fiber]?._debugSource;
    if (react?.fileName) return { file: String(react.fileName), line: Number(react.lineNumber) || 1 };
    return null;
  };

  const element = (id) => {
    const el = window[KEPT]?.[id];
    return el?.isConnected ? el : null;
  };

  const ops = {
    dark,
    ready: () => document.readyState === "complete",
    // Übergänge zu Ende bringen, sonst zeigt das Bild eine Farbe dazwischen.
    calm: () => {
      for (const a of document.getAnimations()) if (a instanceof CSSTransition) a.finish();
    },
    scene: () => {
      const found = [];
      const kept = [];
      for (const el of all()) {
        if (HIDDEN.includes(el.tagName) || found.length >= 500) continue;
        const box = seen(el);
        if (!box) continue;
        found.push({ id: kept.length, kind: kind(el), label: label(el), selector: selector(el), ...box });
        kept.push(el);
      }
      // Nicht aufzählbar, damit das Produkt nichts davon merkt.
      Object.defineProperty(window, KEPT, { value: kept, configurable: true });
      const ids = new Map(kept.map((el, i) => [el, i]));
      const parent = (el) => {
        for (let n = up(el); n; n = up(n)) if (ids.has(n)) return ids.get(n);
        return null;
      };
      found.forEach((f, i) => (f.parent = parent(kept[i])));
      return {
        elements: found, scroll: scrollY, height: document.documentElement.scrollHeight,
        origin: location.origin, page: location.pathname + location.search + location.hash,
      };
    },
    scrollBy: (y) => void scrollBy({ top: y, behavior: "instant" }),
    scrollTo: (y) => void scrollTo({ top: y, behavior: "instant" }),
    detail: (id, tokens) => {
      const el = element(id);
      if (!el) return null;
      const node = textNode(el);
      const text = node ? norm(node.data) : null;
      const twins = text ? all().filter((o) => o.localName === el.localName && norm(textNode(o)?.data) === text) : [];
      const copy = el.cloneNode(true);
      copy.querySelectorAll("script, style").forEach((n) => n.remove());
      return {
        kind: kind(el), label: label(el), selector: selector(el), html: copy.outerHTML.slice(0, 1500), dark: dark(),
        clues: {
          text, tag: el.localName, id: el.id ?? "", classes: [...el.classList].filter((c) => !/^(svelte|css|sc)-/.test(c)).slice(0, 12),
          nth: twins.indexOf(el) + 1, of: twins.length, origin: origin(el),
        },
        paints: tokens.length ? paints(el, tokens) : [],
      };
    },
    // Rahmen mit Nummer für das Bild an den Agenten.
    mark: (id, number) => {
      const el = element(id);
      if (!el) return false;
      const r = el.getBoundingClientRect();
      const box = document.createElement("div");
      box.setAttribute("data-devwerft-mark", "");
      box.style.cssText = `all:initial;position:fixed;left:${r.left - 4}px;top:${r.top - 4}px;width:${r.width + 2}px;height:${r.height + 2}px;border:3px solid #e11d48;border-radius:4px;z-index:2147483647;pointer-events:none`;
      const tag = document.createElement("div");
      const low = r.top < 26;
      tag.textContent = String(number);
      tag.style.cssText = `all:initial;position:absolute;left:-3px;${low ? "top:-3px" : "top:-25px"};min-width:22px;height:22px;box-sizing:border-box;padding:0 6px;background:#e11d48;color:#fff;font:700 14px/22px sans-serif;text-align:center;border-radius:4px`;
      box.append(tag);
      document.documentElement.append(box);
      return true;
    },
    unmark: () => document.querySelectorAll("[data-devwerft-mark]").forEach((n) => n.remove()),
    // Probiert Werte des Designs aus, ohne sie zu speichern.
    tryOut: (values) => {
      const root = document.documentElement;
      for (const name of root[KEPT] ?? []) root.style.removeProperty(name);
      for (const [name, value] of Object.entries(values)) root.style.setProperty(name, value);
      Object.defineProperty(root, KEPT, { value: Object.keys(values), configurable: true });
    },
  };
  return ops[op](...args);
})
