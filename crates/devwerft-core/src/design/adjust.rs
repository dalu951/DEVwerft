//! Ändert einen einzelnen Wert, den jemand in der Vorschau angeklickt hat
//! (ADR-0071), an der Stelle der Wahl, die ihn bestimmt.

use serde::Deserialize;

use super::DesignError;
use super::choice::{DesignChoice, Font};
use super::color::Rgb;
use super::tokens;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "knob", rename_all = "kebab-case")]
pub enum Knob {
    /// `token` ohne `--`, `value` als `#rrggbb`. `dark`: gemeint ist die dunkle
    /// Fassung.
    Color {
        token: String,
        value: String,
        dark: bool,
    },
    /// Rundung der Ecken in Pixeln.
    Corners {
        value: u32,
    },
    Font {
        heading: bool,
        value: Font,
    },
}

pub fn adjust(choice: &DesignChoice, knob: &Knob) -> Result<DesignChoice, DesignError> {
    let mut next = choice.clone();
    match knob {
        Knob::Color { token, value, dark } => {
            let color = Rgb::parse(value)
                .ok_or_else(|| DesignError::Invalid(format!("„{value}“ ist keine Farbe")))?;
            if !tokens::derive(choice).light.contains_key(token) {
                return Err(DesignError::Invalid(format!(
                    "die Farbe „{token}“ gibt es nicht"
                )));
            }
            let own = &mut next.overrides;
            if token == "color-primary" {
                // Die Hauptfarbe zieht Abstufungen und Schrift darauf mit.
                for map in [&mut own.all, &mut own.light, &mut own.dark] {
                    map.remove(token);
                }
                next.primary = color.hex();
            } else {
                let map = if *dark { &mut own.dark } else { &mut own.light };
                map.insert(token.clone(), color.hex());
            }
        }
        Knob::Corners { value } => {
            next.radius = *value;
            next.overrides
                .all
                .retain(|name, _| !name.starts_with("radius-"));
        }
        Knob::Font { heading, value } => {
            if *heading {
                next.heading_font = *value;
                next.overrides.all.remove("font-heading");
            } else {
                next.font = *value;
                next.overrides.all.remove("font-body");
            }
        }
    }
    next.validate()?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(token: &str, value: &str, dark: bool) -> Knob {
        Knob::Color {
            token: token.into(),
            value: value.into(),
            dark,
        }
    }

    #[test]
    fn hauptfarbe_zieht_ihre_abstufungen_mit() {
        let mut choice = DesignChoice::default();
        choice
            .overrides
            .light
            .insert("color-primary".into(), "#111111".into());
        let next = adjust(&choice, &color("color-primary", "#0F766E", false)).unwrap();
        assert_eq!(next.primary, "#0f766e");
        assert!(next.overrides.is_empty());
        let before = tokens::derive(&choice).light["color-primary-hover"].css();
        assert_ne!(
            tokens::derive(&next).light["color-primary-hover"].css(),
            before
        );
    }

    #[test]
    fn andere_farben_gelten_nur_fuer_die_gezeigte_fassung() {
        let choice = DesignChoice::default();
        let next = adjust(&choice, &color("color-surface", "#fff7ed", false)).unwrap();
        let (was, is) = (tokens::derive(&choice), tokens::derive(&next));
        assert_eq!(is.light["color-surface"].css(), "#fff7ed");
        assert_eq!(is.dark, was.dark);
        let next = adjust(&choice, &color("color-surface", "#1c1917", true)).unwrap();
        assert_eq!(tokens::derive(&next).light, was.light);
    }

    #[test]
    fn ecken_schrift_und_ungueltiges() {
        let choice = DesignChoice::default();
        assert_eq!(
            adjust(&choice, &Knob::Corners { value: 24 })
                .unwrap()
                .radius,
            24
        );
        assert!(adjust(&choice, &Knob::Corners { value: 99 }).is_err());
        let font = |heading| Knob::Font {
            heading,
            value: Font::Serif,
        };
        let next = adjust(&choice, &font(true)).unwrap();
        assert_eq!((next.heading_font, next.font), (Font::Serif, Font::Sans));
        assert_eq!(adjust(&choice, &font(false)).unwrap().font, Font::Serif);
        assert!(adjust(&choice, &color("color-gibtsnicht", "#fff", false)).is_err());
        assert!(adjust(&choice, &color("color-text", "rot;}", false)).is_err());
    }
}
