import { defineMessages } from "../core";

// Probe für eigene Modelle: Ergebnisse und nächste Schritte.
export default defineMessages({
  de: {
    "modelCheck.start": "Modell prüfen",
    "modelCheck.again": "Erneut prüfen",
    "modelCheck.stop": "Anhalten",
    "modelCheck.hint":
      "Prüft, ob Agenten mit diesem Modell arbeiten können. Dafür gehen je nach Server 70.000 bis 200.000 Tokens fester Beispieltext an den Server, nichts aus deinen Projekten. Auf langsamen Servern dauert das viele Minuten.",
    "modelCheck.background": "Die Prüfung läuft. Das Ergebnis erscheint hier.",
    "modelCheck.checkedOn": "Geprüft am {date}",
    "modelCheck.none": "Noch nicht geprüft",
    "modelCheck.grade.good": "Bereit für Agenten",
    "modelCheck.grade.weak": "Mit Einschränkungen",
    "modelCheck.grade.bad": "Für Agenten ungeeignet",
    "modelCheck.usedBad": "Dieses Modell hat die Prüfung nicht bestanden. Was zu tun ist, steht unter „Deine Modelle“.",
    "modelCheck.usedNone": "Dieses Modell ist noch nicht geprüft.",
    "modelCheck.kind.streaming": "Antwort in Teilen",
    "modelCheck.kind.tools": "Werkzeuge",
    "modelCheck.kind.context": "Kontext",
    "modelCheck.kind.speed": "Tempo",
    "modelCheck.images": "Bilder",
    "modelCheck.imagesYes": "versteht Bilder",
    "modelCheck.imagesNo": "nur Text",
    "modelCheck.waiting": "wartet",
    "modelCheck.checking": "wird geprüft …",
    "modelCheck.speedResult": "{speed} Tokens je Sekunde, erstes Zeichen bei langem Text nach {seconds} s",
    "modelCheck.contextFine": "{tokens} Tokens nachgewiesen",
    "modelCheck.contextResult": "{tokens} Tokens nachgewiesen, empfohlen sind mindestens 64.000",
    "modelCheck.applied": "DEVwerft stellt Kontext und Zeitlimit für jeden Agenten passend ein.",
    "modelCheck.found.fine": "in Ordnung",
    "modelCheck.found.not-streamed": "Der Server schickt die Antwort nur am Stück.",
    "modelCheck.found.buffered": "Die Antwort kommt erst ganz am Ende an.",
    "modelCheck.found.tools-rejected": "Der Server lehnt Werkzeuge ab.",
    "modelCheck.found.tool-as-text": "Das Modell schreibt den Aufruf als Text, statt das Werkzeug zu benutzen.",
    "modelCheck.found.tool-ignored": "Das Modell benutzt die Werkzeuge nicht.",
    "modelCheck.found.tool-name-wrong": "Das Modell ruft Werkzeuge mit falschem Namen auf.",
    "modelCheck.found.tool-arguments-wrong": "Das Modell ruft Werkzeuge mit falschen Angaben auf.",
    "modelCheck.found.tool-endless": "Das Modell findet kein Ende.",
    "modelCheck.found.tool-gave-up": "Das Modell bricht mitten in der Aufgabe ab.",
    "modelCheck.found.context-tight": "Der Kontext ist knapp.",
    "modelCheck.found.context-small": "Der Kontext ist zu klein.",
    "modelCheck.found.context-unknown": "Auch kurze Texte kamen nicht vollständig an.",
    "modelCheck.found.context-timeout": "Lange Texte dauern dem Server zu lange.",
    "modelCheck.found.slow": "Der Server ist langsam.",
    "modelCheck.fix.context.ollama":
      "Starte Ollama mit mehr Kontext: OLLAMA_CONTEXT_LENGTH=64000 ollama serve. In der Ollama-App geht es über den Regler in den Einstellungen. Prüfe danach erneut.",
    "modelCheck.fix.context.llama-cpp":
      "Starte llama-server mit -c 65536. Mit --parallel teilen sich mehrere Anfragen diesen Wert, dann brauchst du entsprechend mehr. Prüfe danach erneut.",
    "modelCheck.fix.context.lm-studio":
      "Lade das Modell in LM Studio neu und stelle dabei die Kontextlänge auf mindestens 64.000. Prüfe danach erneut.",
    "modelCheck.fix.context.vllm":
      "Starte vLLM mit --max-model-len 65536, wenn das Modell so viel unterstützt. Prüfe danach erneut.",
    "modelCheck.fix.context.unknown":
      "Stelle im Server einen Kontext von mindestens 64.000 Tokens ein oder wähle ein Modell, das so viel unterstützt. Prüfe danach erneut.",
    "modelCheck.fix.tools.llama-cpp":
      "Starte llama-server mit --jinja. Hilft das nicht, wähle ein Modell, das Werkzeuge unterstützt.",
    "modelCheck.fix.tools.vllm":
      "Starte vLLM mit --enable-auto-tool-choice und dem --tool-call-parser, der zu deinem Modell gehört.",
    "modelCheck.fix.tools.other":
      "Schalte Werkzeugaufrufe im Server ein. Kann das Modell keine Werkzeuge, wähle ein anderes.",
    "modelCheck.fix.model":
      "Aktualisiere den Server, denn oft liegt es an der Vorlage für das Modell. Bleibt es dabei, wähle ein anderes Modell.",
    "modelCheck.fix.streaming":
      "Schalte Streaming im Server ein. Liegt ein Vermittler dazwischen, etwa nginx, schalte dort das Puffern ab.",
    "modelCheck.fix.slow":
      "Agenten können damit arbeiten, brauchen aber Geduld. Schneller wird es mit einem kleineren Modell oder wenn das Modell ganz in den Grafikspeicher passt.",
  },
  en: {
    "modelCheck.start": "Check model",
    "modelCheck.again": "Check again",
    "modelCheck.stop": "Stop",
    "modelCheck.hint":
      "Checks whether agents can work with this model. This sends 70,000 to 200,000 tokens of fixed sample text, depending on the server, to the server, nothing from your projects. On slow servers it takes many minutes.",
    "modelCheck.background": "The check is running. The result will appear here.",
    "modelCheck.checkedOn": "Checked on {date}",
    "modelCheck.none": "Not checked yet",
    "modelCheck.grade.good": "Ready for agents",
    "modelCheck.grade.weak": "With limitations",
    "modelCheck.grade.bad": "Not suitable for agents",
    "modelCheck.usedBad": "This model did not pass the check. See “Your models” for what to do.",
    "modelCheck.usedNone": "This model has not been checked yet.",
    "modelCheck.kind.streaming": "Reply in parts",
    "modelCheck.kind.tools": "Tools",
    "modelCheck.kind.context": "Context",
    "modelCheck.kind.speed": "Speed",
    "modelCheck.images": "Images",
    "modelCheck.imagesYes": "understands images",
    "modelCheck.imagesNo": "text only",
    "modelCheck.waiting": "waiting",
    "modelCheck.checking": "checking …",
    "modelCheck.speedResult": "{speed} tokens per second, first character after {seconds} s with a long text",
    "modelCheck.contextFine": "{tokens} tokens confirmed",
    "modelCheck.contextResult": "{tokens} tokens confirmed, at least 64,000 are recommended",
    "modelCheck.applied": "DEVwerft sets a fitting context and time limit for every agent.",
    "modelCheck.found.fine": "fine",
    "modelCheck.found.not-streamed": "The server only sends the reply in one piece.",
    "modelCheck.found.buffered": "The reply only arrives at the very end.",
    "modelCheck.found.tools-rejected": "The server rejects tools.",
    "modelCheck.found.tool-as-text": "The model writes the call as text instead of using the tool.",
    "modelCheck.found.tool-ignored": "The model does not use the tools.",
    "modelCheck.found.tool-name-wrong": "The model calls tools by the wrong name.",
    "modelCheck.found.tool-arguments-wrong": "The model calls tools with wrong details.",
    "modelCheck.found.tool-endless": "The model does not come to an end.",
    "modelCheck.found.tool-gave-up": "The model stops in the middle of the task.",
    "modelCheck.found.context-tight": "The context is tight.",
    "modelCheck.found.context-small": "The context is too small.",
    "modelCheck.found.context-unknown": "Even short texts did not arrive completely.",
    "modelCheck.found.context-timeout": "Long texts take the server too long.",
    "modelCheck.found.slow": "The server is slow.",
    "modelCheck.fix.context.ollama":
      "Start Ollama with more context: OLLAMA_CONTEXT_LENGTH=64000 ollama serve. In the Ollama app, use the slider in the settings. Then check again.",
    "modelCheck.fix.context.llama-cpp":
      "Start llama-server with -c 65536. With --parallel, several requests share this value, so you need correspondingly more. Then check again.",
    "modelCheck.fix.context.lm-studio":
      "Reload the model in LM Studio and set the context length to at least 64,000. Then check again.",
    "modelCheck.fix.context.vllm":
      "Start vLLM with --max-model-len 65536 if the model supports that much. Then check again.",
    "modelCheck.fix.context.unknown":
      "Set a context of at least 64,000 tokens in the server or choose a model that supports that much. Then check again.",
    "modelCheck.fix.tools.llama-cpp":
      "Start llama-server with --jinja. If that does not help, choose a model that supports tools.",
    "modelCheck.fix.tools.vllm":
      "Start vLLM with --enable-auto-tool-choice and the --tool-call-parser that belongs to your model.",
    "modelCheck.fix.tools.other":
      "Turn on tool calls in the server. If the model cannot use tools, choose another one.",
    "modelCheck.fix.model":
      "Update the server, because the template for the model is often the cause. If it stays that way, choose another model.",
    "modelCheck.fix.streaming":
      "Turn on streaming in the server. If there is a proxy in between, such as nginx, turn off buffering there.",
    "modelCheck.fix.slow":
      "Agents can work with it but need patience. A smaller model is faster, or one that fits completely into graphics memory.",
  },
});
