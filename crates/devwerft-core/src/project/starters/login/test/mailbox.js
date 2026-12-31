// Ein nachgebauter Mailserver für Tests. Er nimmt nur an, verschickt wird nichts.
import net from "node:net";

const KNOWN = "drei-rote-Koffer";
const decode = (text) => Buffer.from(text, "base64").toString("utf8");

/** Betreff und Text wieder lesbar, dazu die rohen Kopfzeilen. */
function read(to, raw) {
  const at = raw.indexOf("\r\n\r\n");
  const head = raw.slice(0, at);
  const subject = [...head.matchAll(/=\?utf-8\?B\?([^?]*)\?=/g)].map((m) => decode(m[1])).join("");
  return { to, head, subject, text: decode(raw.slice(at + 4)) };
}

/**
 * `on(schritt, zeile)` darf die Antwort ändern. Schritte: `auth`, `rcpt`, `data` (vor dem Text)
 * und `end` (nach dem Text). `null` legt auf, ohne zu antworten.
 */
export async function openMailbox({ secret = KNOWN, on = () => undefined } = {}) {
  const inbox = [];
  const sockets = new Set();
  let calls = 0;
  const server = net.createServer((socket) => {
    calls += 1;
    sockets.add(socket);
    socket.on("close", () => sockets.delete(socket));
    socket.on("error", () => {});
    let text = "";
    let to = null;
    let body = false;
    const say = (step, line, usual) => {
      const answer = on(step, line);
      if (answer === null) return socket.destroy();
      socket.write(`${answer ?? usual}\r\n`);
      return (answer ?? usual).startsWith("2") || (answer ?? usual).startsWith("3");
    };
    socket.write("220 nachbau\r\n");
    socket.on("data", (chunk) => {
      text += chunk.toString("latin1");
      for (;;) {
        const end = text.indexOf(body ? "\r\n.\r\n" : "\r\n");
        if (end < 0) return;
        const line = text.slice(0, end);
        text = text.slice(end + (body ? 5 : 2));
        if (body) {
          body = false;
          // Ab hier hat er die E-Mail, auch wenn die Antwort nicht mehr ankommt.
          const mail = read(to, line);
          const answer = on("end", line);
          if (answer === undefined || answer === null) inbox.push(mail);
          if (answer === null) socket.destroy();
          else socket.write(`${answer ?? "250 angenommen"}\r\n`);
        } else if (line.startsWith("EHLO")) socket.write("250-nachbau\r\n250 AUTH LOGIN PLAIN\r\n");
        else if (line.startsWith("AUTH PLAIN ")) {
          const right = decode(line.slice(11)) === `\0verein@example.com\0${secret}`;
          say("auth", line, right ? "235 ja" : `535 falsch: ${line}`);
        } else if (line.startsWith("MAIL FROM")) socket.write("250 ja\r\n");
        else if (line.startsWith("RCPT TO")) {
          to = /<(.*)>/.exec(line)[1];
          say("rcpt", line, "250 ja");
        } else if (line === "DATA") body = say("data", line, "354 los");
        else if (line === "QUIT") socket.end("221 bis bald\r\n");
        else socket.write("500 unbekannt\r\n");
      }
    });
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return {
    inbox,
    get calls() {
      return calls;
    },
    access: { host: "127.0.0.1", port: server.address().port, user: "verein@example.com", password: KNOWN, from: "verein@example.com", limit: 100, site: "https://verein.example" },
    close: () =>
      new Promise((resolve) => {
        server.close(resolve);
        for (const socket of sockets) socket.destroy();
      }),
  };
}
