//! Die Wahl des Nutzers: wenige verständliche Regler statt Dutzender Werte.
//! Alles Weitere (Abstufungen, Dunkelmodus, Kontraste) leitet [`super::tokens`] ab.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::DesignError;
use super::color::Rgb;

macro_rules! options {
    ($(#[$doc:meta])* $name:ident { $first:ident, $($other:ident),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $name { #[default] $first, $($other),* }

        impl $name {
            const ALL: &[Self] = &[Self::$first, $(Self::$other),*];
        }
    };
}

options!(
    /// Färbung der Flächen und Grautöne.
    Tint {
        Neutral,
        Cool,
        Warm,
        Brand
    }
);
options!(
    /// Schriftfamilie. Nur Schriften, die auf den Systemen schon vorhanden
    /// sind: kein Download, keine Anfrage an fremde Server.
    Font {
        Sans,
        Humanist,
        Geometric,
        Rounded,
        Serif,
        Mono
    }
);
options!(TextSize {
    Normal,
    Small,
    Large
});
options!(Density {
    Normal,
    Compact,
    Airy
});
options!(Shadow { Soft, None, Strong });
options!(Motion { Calm, None, Lively });
options!(
    /// `Auto` folgt dem Gerät.
    Mode { Auto, Light, Dark }
);
options!(Width {
    Normal,
    Narrow,
    Wide
});

/// Einzelwerte, die Vorrang vor allem Abgeleiteten haben. Schlüssel sind
/// Token-Namen ohne `--`, z. B. `color-primary`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overrides {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub all: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub light: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub dark: BTreeMap<String, String>,
}

impl Overrides {
    pub fn is_empty(&self) -> bool {
        self.all.is_empty() && self.light.is_empty() && self.dark.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DesignChoice {
    pub schema: u32,
    /// Kennung des Stils, von dem die Wahl ausging.
    pub style: String,
    /// Hauptfarbe als `#rrggbb`.
    pub primary: String,
    pub tint: Tint,
    pub font: Font,
    pub heading_font: Font,
    pub text_size: TextSize,
    /// Rundung der Ecken in Pixeln (0–32).
    pub radius: u32,
    pub density: Density,
    pub shadow: Shadow,
    pub motion: Motion,
    pub mode: Mode,
    pub width: Width,
    pub high_contrast: bool,
    #[serde(skip_serializing_if = "Overrides::is_empty")]
    pub overrides: Overrides,
}

pub const MAX_RADIUS: u32 = 32;

impl Default for DesignChoice {
    fn default() -> Self {
        Self {
            schema: 1,
            style: "clear".into(),
            primary: "#2563eb".into(),
            tint: Tint::Cool,
            font: Font::Sans,
            heading_font: Font::Sans,
            text_size: TextSize::Normal,
            radius: 10,
            density: Density::Normal,
            shadow: Shadow::Soft,
            motion: Motion::Calm,
            mode: Mode::Auto,
            width: Width::Normal,
            high_contrast: false,
            overrides: Overrides::default(),
        }
    }
}

/// Aufbau der Datei in einer Zeile, für Fehlermeldungen und Aufträge. Agenten
/// raten sonst, welche Werte es gibt.
pub(super) fn allowed_values() -> String {
    fn list<T: Serialize>(all: &[T]) -> String {
        all.iter()
            .filter_map(|v| serde_json::to_string(v).ok())
            .collect::<Vec<_>>()
            .join("|")
    }
    let font = list(Font::ALL);
    format!(
        "schema: 1; style: \"…\"; primary: \"#rrggbb\"; tint: {}; font: {font}; \
         headingFont: {font}; textSize: {}; radius: 0-{MAX_RADIUS}; density: {}; shadow: {}; \
         motion: {}; mode: {}; width: {}; highContrast: true|false; \
         overrides: {{\"all\"|\"light\"|\"dark\": {{\"name\": \"…\"}}}}",
        list(Tint::ALL),
        list(TextSize::ALL),
        list(Density::ALL),
        list(Shadow::ALL),
        list(Motion::ALL),
        list(Mode::ALL),
        list(Width::ALL),
    )
}

impl DesignChoice {
    /// Prüft alles, was später ungefiltert in CSS steht. Die Datei kann aus
    /// einem fremden Repository stammen.
    pub fn validate(&self) -> Result<(), DesignError> {
        if self.schema != 1 {
            return Err(DesignError::Invalid(format!(
                "schema {} ist unbekannt",
                self.schema
            )));
        }
        if Rgb::parse(&self.primary).is_none() {
            return Err(DesignError::Invalid(format!(
                "„{}“ ist keine Farbe wie #2563eb",
                self.primary
            )));
        }
        if self.radius > MAX_RADIUS {
            return Err(DesignError::Invalid(format!(
                "die Rundung darf höchstens {MAX_RADIUS} sein"
            )));
        }
        let o = &self.overrides;
        for (name, value) in o.all.iter().chain(&o.light).chain(&o.dark) {
            if !valid_name(name) || !valid_value(value) {
                return Err(DesignError::Invalid(format!(
                    "der eigene Wert „{name}“ ist nicht erlaubt"
                )));
            }
        }
        Ok(())
    }
}

pub(super) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 60
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Nur einfache Werte: nichts, was die Regel beendet oder etwas nachlädt.
pub(super) fn valid_value(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    !value.trim().is_empty()
        && value.len() <= 300
        && !value
            .chars()
            .any(|c| c.is_control() || "{};<>\\@".contains(c))
        && !["/*", "*/", "url(", "image-set(", "expression("]
            .iter()
            .any(|bad| lower.contains(bad))
}

/// Ein fertiger Stil als Startpunkt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Style {
    pub id: &'static str,
    pub choice: DesignChoice,
}

pub fn styles() -> Vec<Style> {
    let base = DesignChoice::default();
    let style = |id: &'static str, choice: DesignChoice| Style {
        id,
        choice: DesignChoice {
            style: id.into(),
            ..choice
        },
    };
    vec![
        style("clear", base.clone()),
        style(
            "warm",
            DesignChoice {
                primary: "#b4532a".into(),
                tint: Tint::Warm,
                font: Font::Humanist,
                heading_font: Font::Serif,
                radius: 14,
                density: Density::Airy,
                ..base.clone()
            },
        ),
        style(
            "playful",
            DesignChoice {
                primary: "#c026d3".into(),
                tint: Tint::Brand,
                font: Font::Rounded,
                heading_font: Font::Rounded,
                radius: 24,
                shadow: Shadow::Strong,
                motion: Motion::Lively,
                ..base.clone()
            },
        ),
        style(
            "technical",
            DesignChoice {
                primary: "#14b8a6".into(),
                tint: Tint::Cool,
                heading_font: Font::Mono,
                radius: 4,
                density: Density::Compact,
                shadow: Shadow::None,
                mode: Mode::Dark,
                width: Width::Wide,
                ..base.clone()
            },
        ),
        style(
            "elegant",
            DesignChoice {
                primary: "#7a5c2e".into(),
                tint: Tint::Warm,
                font: Font::Geometric,
                heading_font: Font::Serif,
                radius: 0,
                density: Density::Airy,
                shadow: Shadow::None,
                width: Width::Narrow,
                ..base.clone()
            },
        ),
        style(
            "accessible",
            DesignChoice {
                primary: "#1d4ed8".into(),
                tint: Tint::Neutral,
                text_size: TextSize::Large,
                radius: 6,
                shadow: Shadow::None,
                motion: Motion::None,
                high_contrast: true,
                ..base
            },
        ),
    ]
}
