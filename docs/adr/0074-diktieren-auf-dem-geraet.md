# ADR-0074: Diktieren auf dem Gerät

- **Status:** angenommen (2026-12-23)
- **Kontext:** Aufträge zu sprechen geht schneller, als sie zu tippen, und hilft Menschen, die nicht gern
  oder nicht gut tippen. Übliche Diktierdienste schicken die Stimme an einen Server. Das passt nicht zu
  einer App ohne Telemetrie. Das Projekt steht unter MIT und wird gewerblich genutzt, Bibliothek und
  Modell müssen das erlauben.
- **Entscheidung:**
  - **Whisper über whisper.cpp**, eingebunden mit `whisper-rs`. Es rechnet auf jedem Prozessor, ohne
    Python und ohne eigenen Dienst.

    | Teil | Lizenz |
    |---|---|
    | [whisper.cpp](https://github.com/ggml-org/whisper.cpp) und die umgerechneten Modelle | MIT |
    | [Whisper](https://github.com/openai/whisper) (Code und Gewichte, OpenAI) | MIT |
    | [Silero VAD](https://github.com/snakers4/silero-vad) | MIT |
    | [whisper-rs](https://codeberg.org/tazz4843/whisper-rs) | Unlicense |
    | [cpal](https://github.com/RustAudio/cpal) (Mikrofon) | Apache 2.0 |

    Parakeet von Nvidia (CC BY 4.0) gilt als schneller, verlangt aber eine Namensnennung und eine
    zweite Laufzeit. Es wurde nicht gemessen und bleibt eine Möglichkeit für später.
  - **Zwei Modelle zur Wahl**, geladen von Hugging Face mit festem Stand und Prüfsumme im Quellcode.
    Gemessen auf 4 Kernen ohne Grafikkarte mit echten Aufnahmen (FLEURS):

    | Modell | Download | 11 Sekunden Deutsch |
    |---|---|---|
    | Schnell (`small`, q8_0), empfohlen | 264 MB | rund 2,5 s |
    | Genau (`large-v3-turbo`, q5_0) | 574 MB | rund 13 s |

  - **Die Aufnahme berührt nie die Festplatte.** Das Mikrofon schreibt in den Arbeitsspeicher, beim
    Umwandeln wird sie herausgenommen und danach verworfen. Aufgenommen wird im Rust-Teil, damit die Oberfläche
    keinen Zugriff auf das Mikrofon braucht.
  - **Erst Sprache suchen, dann verstehen.** Aus Rauschen macht Whisper ganze Sätze („Danke fürs
    Zusehen“). Silero VAD (0,9 MB, kommt mit dem Modell) lässt nur Abschnitte durch, in denen jemand
    spricht. Geschnitten wird in Pausen, und kurze Stücke rechnen nur ihren Teil der festen
    30 Sekunden. 105 Sekunden Deutsch brauchen so 31 statt 46 Sekunden.
  - **Nie von selbst abschicken.** Der Text landet an der Schreibmarke, abschicken muss der Mensch.
  - **Ein eigenes Crate** `devwerft-speech`, damit der Kern ohne C++-Compiler baut.
- **Folgen und Grenzen:**
  - Der Bau braucht CMake, einen C++-Compiler und unter Linux `libasound2-dev`. Die Pakete für Linux
    hängen von `libasound2` ab.
  - whisper.cpp wird für AVX2, FMA, F16C und BMI2 übersetzt, nicht für den Rechner, auf dem gebaut wird
    (`GGML_NATIVE` in `.cargo/config.toml`). Ältere Prozessoren bekommen eine Meldung statt eines
    Absturzes.
  - macOS braucht mindestens Version 10.15, dazu `NSMicrophoneUsageDescription` und die Berechtigung
    `audio-input` für signierte Fassungen.
  - Fachwörter erkennt das kleine Modell nicht immer. Ein kurzer Hinweistext bringt es auf Wörter wie
    „Pull Request“.
  - Die Grafikkarte wird nicht genutzt. Höchstens fünf Minuten je Aufnahme.
  - Am Handy gibt es keinen eigenen Knopf: Dort diktiert man mit der Tastatur des Geräts.
  - `set_abort_callback_safe` aus `whisper-rs` 0.16 deutet seinen Zeiger falsch. Zum Anhalten dient
    deshalb die unsichere Fassung mit eigenem Zeiger.
  - „Umwandeln abbrechen“ verwirft den Text sofort. whisper.cpp prüft den Abbruch aber erst nach dem
    Encoder-Durchgang eines Stücks und rechnet so lange weiter, mit `small` gemessen 1,4 Sekunden, mit
    `large-v3-turbo` auf 4 Kernen bis zu 40 Sekunden.
  - Das Bauskript von `whisper-rs-sys` meldet jeden Bauordner als Suchpfad. Unter Windows wird `PATH`
    dadurch bei `cargo test` und `tauri dev` zu lang für `cmd.exe`. `process::command` nimmt diese Ordner
    in Debug-Fassungen wieder heraus.
  - Neue Fassungen prüft `cargo run --release -p devwerft-speech --example erkennen` mit echten Dateien.
