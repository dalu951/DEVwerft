//! Seit dem 18. Juni 2026 bedient Google Gemini CLI mit privaten Google-Konten
//! nicht mehr, auch nicht mit Google AI Pro oder Ultra (ADR-0093). Seine Meldung
//! dazu endet mit Hinweisen zu Cloud-Projekten, die dabei nicht helfen. Hier
//! steht stattdessen, was geht.

/// So beginnt der Fehler, belegt mit Gemini CLI 0.74.1.
const RETIRED: &str = "no longer supported for gemini code assist for individuals";

const WAY_OUT: &str = "Google lässt Gemini CLI mit einem privaten Google-Konto nicht mehr \
     arbeiten, auch nicht mit Google AI Pro oder Ultra. Nimm stattdessen Antigravity CLI oder \
     melde Gemini CLI mit einem API-Schlüssel an. Wie beides geht, steht unter „Einrichtung“.";

/// Der Ausweg, wenn `message` von diesem Ende spricht.
pub(super) fn way_out(message: &str) -> Option<String> {
    let text = message.split_whitespace().collect::<Vec<_>>().join(" ");
    text.to_lowercase()
        .contains(RETIRED)
        .then(|| WAY_OUT.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nur_das_ende_fuer_privatkonten_wird_ersetzt() {
        let told = "IneligibleTierError: This client is no longer supported for Gemini Code \
                    Assist\nfor individuals. To continue using Gemini, please migrate to the \
                    Antigravity suite of products.";
        assert!(way_out(told).unwrap().contains("Antigravity CLI"));
        for other in [
            "",
            "IneligibleTierError: Your current account is not eligible.",
            "Gemini Code Assist for individuals",
        ] {
            assert_eq!(way_out(other), None, "{other}");
        }
    }
}
