# Begleiter-App in die Stores bringen

Alles, was App Store und Google Play fragen, mit fertigen Antworten. Einreichen kann nur, wem die Konten gehören.
Hintergrund: [ADR-0094](../adr/0094-begleiter-in-die-stores.md), Secrets: [release.md](../release.md).
Die rechtlichen Punkte sind Orientierung, keine Beratung.

## Was du selbst tun musst

1. **Google Play:** Konto unter <https://play.google.com/console/signup> anlegen (einmalig 25 $) und die Identität prüfen
   lassen. Privatkonten müssen vor der Veröffentlichung
   [14 Tage lang mit 12 Testern](https://support.google.com/googleplay/android-developer/answer/14151465) testen. Google nennt
   diese Pflicht nur für Privatkonten. Ein Firmenkonto braucht eine D-U-N-S-Nummer, die ist kostenlos und dauert bis zu 28 Tage.
2. **Signaturschlüssel:** nach [release.md](../release.md#android-begleiter-githubworkflowsandroid-releaseyml) erzeugen, sicher
   aufheben und als Secrets eintragen. Ohne ihn kann niemand die App je aktualisieren.
3. **Apple:** Mitgliedschaft unter <https://developer.apple.com/programs/enroll/> (99 $ im Jahr), dann in App Store Connect die
   App mit der Bundle-ID `dev.devwerft.begleiter` anlegen.
4. **Angaben zur Person:** In der EU zeigen beide Stores Name, Anschrift und Kontakt von Händlern öffentlich. Die
   [Datenschutzerklärung](datenschutz.md) verweist darauf. Lies sie einmal durch.
5. **Vorführmodus bei Apple anfragen:** Apple verlangt dafür eine
   [Zustimmung vorab](https://developer.apple.com/app-store/review/guidelines/#performance) (Regel 2.1a), am einfachsten über
   <https://developer.apple.com/contact/app-store/>. Der Text für Prüfer unten passt auch dafür.

Google prüft ab 2027 weltweit auch Apps [außerhalb von Play](https://developer.android.com/developer-verification). Mit einem
Play-Konto wird die App dort mitregistriert.

## Text für die Prüfer (App Review Notes)

> DEVwerft Begleiter is a companion for the open-source desktop app DEVwerft (https://github.com/dalu951/devwerft). It shows
> what the user's own coding agents are doing on the user's own computer and lets the user answer their questions.
>
> **No account and no computer needed for review:** tap "Try it without a computer" on the first screen. The demo mode shows all
> features with made-up data: approvals and questions, conversations and follow-up messages, starting and stopping tasks, feature
> runs, "My product" with pictures, starting a new product from an idea and photos, changes, pull requests and CI. Only pairing itself (QR code or text) needs a computer. Tap
> "End demo" to leave.
>
> **AI and consent (5.1.2(i)):** before the first message that can reach a third-party AI provider, the app names the possible
> providers and asks for permission. Reading works without it. Consent can be withdrawn under "Privacy and AI", which also contains
> the privacy policy and a form to report AI answers.
>
> **Not a remote desktop client (4.2.7):** see below.
>
> **No downloaded code (2.5.2):** all code is in the bundle. The app shows text and pictures from the user's computer and never
> runs them. Code is built and executed on that computer only.

## Begründung zu Regel 4.2.7 (Fernsteuer-Apps)

Regel 4.2.7 erlaubt Fernsteuer-Apps, die bestimmte Programme spiegeln, nur im lokalen Netz. Der Begleiter verbindet sich auch
unterwegs. Ob Apple die Regel anwendet, ist offen. Dieser Text gehört in die Hinweise für Prüfer:

> The app is not a remote desktop client and doesn't mirror the host or any software on it. It never receives or renders the
> host's screen, and it can't send pointer or keyboard input. It exchanges a small, fixed set of structured messages (status,
> question, answer, new task, new product idea, stop) and presents them in its own interface made for the phone, like companion apps for build servers, home
> automation or messaging. Each capability beyond viewing status is off until the user enables it on the computer. The app connects
> only to a personal computer owned by the user, paired once with a QR code. There is no cloud service, no store-like interface and
> nothing to buy.

Lehnt Apple trotzdem ab, bleiben zwei Wege: Einspruch beim App Review Board oder eine iOS-Fassung, die nur im Heimnetz verbindet.
Im Code gibt es das schon (`Network::LocalOnly`), unterwegs ginge die App auf dem iPhone dann nicht.

## Datenangaben

### Apple: App-Datenschutz

„Daten werden nicht erfasst“. Der Anbieter bekommt nichts, und der Vermittlungsserver sieht nur durchgeleitete, verschlüsselte
Daten. Der Scanner auf dem iPhone kommt von Apple selbst. Die Datei `PrivacyInfo.xcprivacy` baut der Workflow ein.

### Google: Datensicherheit

Der QR-Scanner ML Kit meldet Google technische Daten. Das zählt als Erfassen, auch wenn der Anbieter sie nie sieht
([Angaben von Google](https://developers.google.com/ml-kit/android-data-disclosure)).

| Frage | Antwort |
|---|---|
| Erfasst oder teilt die App Daten? | Ja |
| Geräte- oder andere IDs | erfasst, nicht geteilt, freiwillig (Koppeln geht auch per Text), Zweck: Analyse |
| App-Leistung: Diagnose | erfasst, nicht geteilt, freiwillig, Zweck: Analyse |
| Nachrichten, Fotos, Dateien und andere Inhalte | nicht erfasst: [durchgehend verschlüsselt](https://support.google.com/googleplay/android-developer/answer/10787469) an den eigenen Rechner |
| Weitergabe an den KI-Anbieter | nicht „geteilt“: Der Nutzer löst sie selbst aus und hat zugestimmt |
| Bei der Übertragung verschlüsselt? | Ja |
| Löschen möglich? | Ja, „Kopplung aufheben“ oder App löschen. Ein Konto gibt es nicht |

### Weitere Fragen

| Frage | Antwort |
|---|---|
| Datenschutzerklärung | `https://github.com/dalu951/devwerft/blob/main/docs/begleiter/datenschutz.md`, englisch `privacy.md` |
| Zugang für Prüfer | Kein Konto. „Ohne Rechner ausprobieren“ antippen |
| KI-Inhalte | Ja, Textantworten. Melden: „Datenschutz und KI“, „KI-Antwort melden“. Das Formular öffnet sich in der App, braucht aber ein GitHub-Konto |
| Werbung, Käufe, Standort, Kontakte | Nein |
| Zielgruppe | Ab 18, nicht für Kinder |
| Kategorie | Entwicklertools (Apple), Produktivität (Google) |
| Verschlüsselung (Apple) | Ja, Standardverfahren zusätzlich zu denen von iOS (TLS 1.3 über QUIC). Für Frankreich verlangt Apple dann eine [französische Erklärung](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption/). Am einfachsten Frankreich zuerst auslassen |

## Eintrag im Store

**Name:** DEVwerft Begleiter

**Kurzbeschreibung (höchstens 80 Zeichen):** Sieh unterwegs, was deine Coding-Agenten tun, und antworte ihnen.

**Beschreibung:**

> Der Begleiter zu DEVwerft, der kostenlosen Desktop-App für Coding-Agenten. Du brauchst DEVwerft auf deinem Rechner und dort
> einen Agenten eines anderen Herstellers, etwa Claude Code oder Codex.
>
> • Fragen beantworten und Befehle freigeben
> • Unterhaltungen lesen und weiterschreiben
> • Aufgaben starten und anhalten
> • „Mein Produkt“ mit Bildern ansehen und Wünsche schicken
> • Ein neues Produkt mit einer Idee und Fotos beginnen
> • Änderungen, Pull Requests und CI prüfen
>
> Die Verbindung zu deinem Rechner ist durchgehend verschlüsselt. Kein Konto, keine Werbung. Was das Handy darf, legst du am
> Rechner fest. Ohne Rechner siehst du dir die App in der Vorführung an.
>
> Die Agenten sind KI-Programme. Ihre Antworten können falsch sein.

**Short description:** See what your coding agents are doing while you're away, and answer them.

**Description:**

> The companion to DEVwerft, the free desktop app for coding agents. You need DEVwerft on your computer and an agent from another
> vendor there, such as Claude Code or Codex.
>
> • Answer questions and approve commands
> • Read conversations and keep writing
> • Start and stop tasks
> • See “My product” with pictures and send wishes
> • Start a new product with an idea and photos
> • Check changes, pull requests and CI
>
> The connection to your computer is encrypted end to end. No account, no ads. You decide on your computer what the phone may do.
> Without a computer, you can explore the app in demo mode.
>
> The agents are AI programs. Their answers can be wrong.

## Vor jeder Einreichung

- Auf einem echten Gerät koppeln, scannen, antworten und eine Mitteilung bekommen. Der Emulator in der CI prüft nur Installieren,
  Starten, Vorführung und Aktualisieren.
- Die Angaben oben mit den Formularen vergleichen. Die Regeln wurden am 24.12.2026 nachgelesen.
