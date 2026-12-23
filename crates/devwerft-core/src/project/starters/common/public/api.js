// Spricht mit dem eigenen Server. Fehler kommen mit einem Text, den man zeigen kann.
export async function call(method, address, body) {
  let response;
  try {
    response = await fetch(address, {
      method,
      headers: body ? { "content-type": "application/json" } : {},
      body: body ? JSON.stringify(body) : undefined,
    });
  } catch {
    throw new Error("Der Server antwortet nicht. Läuft das Programm noch?");
  }
  const answer = await response.json().catch(() => null);
  if (!response.ok) {
    throw Object.assign(new Error(answer?.error ?? "Da ist etwas schiefgegangen."), { status: response.status });
  }
  return answer;
}

/** Baut ein Element. Texte landen immer als Text auf der Seite, nie als HTML. */
export function element(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) {
    if (name.startsWith("on")) node.addEventListener(name.slice(2), value);
    else if (typeof value === "boolean") node[name] = value;
    else node.setAttribute(name, value);
  }
  node.append(...children);
  return node;
}
