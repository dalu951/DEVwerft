//! Farbrechnung für das Design (ADR-0041): OKLCH für gleichmäßige Abstufungen
//! und das Kontrastverhältnis nach WCAG, damit Text immer lesbar bleibt.
//! Umrechnung nach <https://bottosson.github.io/posts/oklab/>.

/// sRGB-Farbe mit 8 Bit je Kanal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// Helligkeit (0–1), Buntheit und Farbton in Grad.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

pub const WHITE: Rgb = Rgb(255, 255, 255);
pub const BLACK: Rgb = Rgb(0, 0, 0);

impl Rgb {
    /// Liest `#rgb` und `#rrggbb`.
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.trim().strip_prefix('#')?;
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let full: String = match hex.len() {
            3 => hex.chars().flat_map(|c| [c, c]).collect(),
            6 => hex.to_string(),
            _ => return None,
        };
        let channel = |at: usize| u8::from_str_radix(&full[at..at + 2], 16).ok();
        Some(Self(channel(0)?, channel(2)?, channel(4)?))
    }

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    fn linear(self) -> [f64; 3] {
        [self.0, self.1, self.2].map(|v| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
    }

    fn luminance(self) -> f64 {
        let [r, g, b] = self.linear();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    pub fn oklch(self) -> Oklch {
        let [r, g, b] = self.linear();
        let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_994_5 * b).cbrt();
        let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
        let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
        let a = 1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s;
        let bb = 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s;
        Oklch {
            l: 0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
            c: a.hypot(bb),
            h: bb.atan2(a).to_degrees().rem_euclid(360.0),
        }
    }
}

impl Oklch {
    pub fn new(l: f64, c: f64, h: f64) -> Self {
        Self { l, c, h }
    }

    pub fn with_l(self, l: f64) -> Self {
        Self {
            l: l.clamp(0.0, 1.0),
            ..self
        }
    }

    fn linear(self) -> [f64; 3] {
        let (a, b) = (
            self.c * self.h.to_radians().cos(),
            self.c * self.h.to_radians().sin(),
        );
        let l = (self.l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
        let m = (self.l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
        let s = (self.l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
        [
            4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
            -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
            -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s,
        ]
    }

    /// Nächste darstellbare Farbe: Die Buntheit sinkt, bis sie in sRGB passt.
    pub fn rgb(self) -> Rgb {
        let mut color = self;
        for _ in 0..60 {
            if color
                .linear()
                .iter()
                .all(|v| (-0.000_5..=1.000_5).contains(v))
            {
                break;
            }
            color.c *= 0.94;
        }
        let [r, g, b] = color.linear().map(|v| {
            let v = v.clamp(0.0, 1.0);
            let v = if v <= 0.003_130_8 {
                v * 12.92
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            };
            (v * 255.0).round() as u8
        });
        Rgb(r, g, b)
    }
}

/// Kontrastverhältnis nach WCAG 2 (1 bis 21).
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (a.luminance(), b.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Weiß oder Schwarz, je nachdem, was auf `background` lesbar ist. Eins von
/// beiden erreicht immer mindestens 4,5:1.
pub fn on(background: Rgb) -> Rgb {
    if contrast(WHITE, background) >= 4.5 {
        WHITE
    } else {
        BLACK
    }
}

/// Verschiebt nur die Helligkeit, bis `color` auf allen `backgrounds`
/// mindestens `ratio` erreicht.
pub fn readable(color: Oklch, backgrounds: &[Rgb], ratio: f64, darker: bool) -> Rgb {
    let step = if darker { -0.01 } else { 0.01 };
    let mut current = color;
    loop {
        let rgb = current.rgb();
        if backgrounds.iter().all(|b| contrast(rgb, *b) >= ratio) {
            return rgb;
        }
        if !(0.0..=1.0).contains(&(current.l + step)) {
            return if darker { BLACK } else { WHITE };
        }
        current = current.with_l(current.l + step);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liest_nur_gueltige_farben() {
        assert_eq!(Rgb::parse("#2563eb"), Some(Rgb(0x25, 0x63, 0xeb)));
        assert_eq!(Rgb::parse(" #FFF "), Some(WHITE));
        for bad in ["2563eb", "#12", "#12345g", "rot", "#ääa", ""] {
            assert_eq!(Rgb::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn umrechnung_kommt_wieder_bei_der_farbe_an() {
        for hex in [
            "#2563eb", "#facc15", "#000000", "#ffffff", "#d946ef", "#0f766e",
        ] {
            let rgb = Rgb::parse(hex).unwrap();
            let back = rgb.oklch().rgb();
            let near = |a: u8, b: u8| a.abs_diff(b) <= 1;
            assert!(
                near(rgb.0, back.0) && near(rgb.1, back.1) && near(rgb.2, back.2),
                "{hex} {back:?}"
            );
        }
    }

    #[test]
    fn kontrast_nach_wcag() {
        assert!((contrast(WHITE, BLACK) - 21.0).abs() < 0.01);
        // Bekannter Grenzfall: #767676 auf Weiß ergibt 4,54.
        assert!((contrast(Rgb::parse("#767676").unwrap(), WHITE) - 4.54).abs() < 0.01);
    }

    #[test]
    fn schrift_auf_jeder_farbe_lesbar() {
        for r in (0..=255).step_by(17) {
            for g in (0..=255).step_by(17) {
                for b in (0..=255).step_by(17) {
                    let bg = Rgb(r as u8, g as u8, b as u8);
                    assert!(contrast(on(bg), bg) >= 4.5, "{bg:?}");
                }
            }
        }
    }
}
