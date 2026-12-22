//! Leitet aus der Wahl alle Werte ab und schreibt sie als CSS-Variablen und im
//! offenen Format der Design Tokens Community Group (Fassung 2025.10).

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value as Json, json};

use super::choice::{
    Density, DesignChoice, Font, Mode, Motion, Shadow, TextSize, Tint, Width, valid_name,
};
use super::color::{Oklch, Rgb, contrast, on, readable};

pub(super) const START: &str = "/* devwerft:design:start";
pub(super) const END: &str = "/* devwerft:design:end */";

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Color(Rgb),
    Rem(f64),
    Px(u32),
    Ms(u32),
    Font(Vec<&'static str>),
    /// Versatz nach unten, Weichzeichnung (px) und Deckkraft (%).
    Shadow(u32, u32, u32),
    /// Eigener Wert, unverändert übernommen.
    Raw(String),
}

impl Value {
    pub fn css(&self) -> String {
        match self {
            Value::Color(c) => c.hex(),
            Value::Rem(v) => format!("{}rem", round(*v)),
            Value::Px(v) => format!("{v}px"),
            Value::Ms(v) => format!("{v}ms"),
            Value::Font(names) => names
                .iter()
                .map(|n| {
                    if n.contains(' ') {
                        format!("\"{n}\"")
                    } else {
                        (*n).to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(", "),
            Value::Shadow(_, _, 0) => "none".into(),
            Value::Shadow(y, blur, alpha) => format!("0 {y}px {blur}px rgb(0 0 0 / {alpha}%)"),
            Value::Raw(text) => text.clone(),
        }
    }

    fn dtcg(&self) -> Option<Json> {
        let token = |kind: &str, value: Json| Some(json!({ "$type": kind, "$value": value }));
        match self {
            Value::Color(c) => token("color", color_json(*c, 1.0)),
            Value::Rem(v) => token("dimension", json!({ "value": round(*v), "unit": "rem" })),
            Value::Px(v) => token("dimension", json!({ "value": v, "unit": "px" })),
            Value::Ms(v) => token("duration", json!({ "value": v, "unit": "ms" })),
            Value::Font(names) => token("fontFamily", json!(names)),
            Value::Shadow(y, blur, alpha) => {
                let px = |v: u32| json!({ "value": v, "unit": "px" });
                token(
                    "shadow",
                    json!({
                        "color": color_json(Rgb(0, 0, 0), f64::from(*alpha) / 100.0),
                        "offsetX": px(0), "offsetY": px(*y), "blur": px(*blur), "spread": px(0),
                    }),
                )
            }
            Value::Raw(text) => Rgb::parse(text).and_then(|c| Value::Color(c).dtcg()),
        }
    }
}

fn color_json(c: Rgb, alpha: f64) -> Json {
    let part = |v: u8| (f64::from(v) / 255.0 * 10_000.0).round() / 10_000.0;
    let mut value = json!({
        "colorSpace": "srgb",
        "components": [part(c.0), part(c.1), part(c.2)],
        "hex": c.hex(),
    });
    if alpha < 1.0 {
        value["alpha"] = json!(alpha);
    }
    value
}

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub type Tokens = BTreeMap<String, Value>;

/// Alle Werte eines Designs. `base` gilt immer, `light` und `dark` je Modus.
#[derive(Debug, Clone, PartialEq)]
pub struct TokenSet {
    pub base: Tokens,
    pub light: Tokens,
    pub dark: Tokens,
    pub mode: Mode,
}

pub fn derive(choice: &DesignChoice) -> TokenSet {
    let mut set = derived(choice);
    let raw = |v: &String| {
        Rgb::parse(v)
            .map(Value::Color)
            .unwrap_or_else(|| Value::Raw(v.trim().to_string()))
    };
    for (name, value) in &choice.overrides.all {
        // Farben stehen je Modus; ein Wert für alle ersetzt beide.
        if set.light.contains_key(name) {
            set.light.insert(name.clone(), raw(value));
            set.dark.insert(name.clone(), raw(value));
        } else {
            set.base.insert(name.clone(), raw(value));
        }
    }
    let mut per_mode = |overrides: &BTreeMap<String, String>, dark: bool| {
        let (own, other) = if dark {
            (&mut set.dark, &mut set.light)
        } else {
            (&mut set.light, &mut set.dark)
        };
        for (name, value) in overrides {
            own.insert(name.clone(), raw(value));
            // Ein neuer Name muss in beiden Modi einen Wert haben.
            other.entry(name.clone()).or_insert_with(|| raw(value));
        }
    };
    per_mode(&choice.overrides.light, false);
    per_mode(&choice.overrides.dark, true);
    set
}

/// Nur die abgeleiteten Werte, ohne eigene.
pub(super) fn derived(choice: &DesignChoice) -> TokenSet {
    let primary = Rgb::parse(&choice.primary).unwrap_or(Rgb(0x25, 0x63, 0xeb));
    TokenSet {
        base: base_tokens(choice),
        light: colors(choice, primary, false),
        dark: colors(choice, primary, true),
        mode: choice.mode,
    }
}

fn colors(choice: &DesignChoice, primary: Rgb, dark: bool) -> Tokens {
    let brand = primary.oklch();
    let (tint_c, tint_h) = match choice.tint {
        Tint::Neutral => (0.0, 0.0),
        Tint::Cool => (0.010, 255.0),
        Tint::Warm => (0.012, 70.0),
        Tint::Brand => (0.018, brand.h),
    };
    let gray = |l: f64, strength: f64| Oklch::new(l, tint_c * strength, tint_h);
    let high = choice.high_contrast;
    let (bg, surface, muted) = if dark {
        (
            gray(0.17, 1.0).rgb(),
            gray(0.21, 1.0).rgb(),
            gray(0.26, 1.0).rgb(),
        )
    } else {
        (
            gray(0.985, 0.6).rgb(),
            Rgb(255, 255, 255),
            gray(0.955, 1.0).rgb(),
        )
    };
    let areas = [bg, surface, muted];
    let (text_ratio, soft_ratio) = if high { (12.0, 7.0) } else { (10.0, 4.5) };
    let line_ratio = if high { 3.0 } else { 1.2 };
    let text = readable(
        gray(if dark { 0.95 } else { 0.22 }, 1.0),
        &areas,
        text_ratio,
        !dark,
    );
    let text_muted = readable(
        gray(if dark { 0.75 } else { 0.50 }, 1.6),
        &areas,
        soft_ratio,
        !dark,
    );
    let border = readable(
        gray(if dark { 0.35 } else { 0.89 }, 1.0),
        &[surface],
        line_ratio,
        !dark,
    );

    // Dunkle Hauptfarben gehen im Dunkelmodus sonst im Hintergrund unter.
    let main = if dark {
        readable(brand, &[bg, surface], 3.0, false)
    } else {
        primary
    };
    let on_main = on(main);
    let away = if on_main == Rgb(255, 255, 255) {
        -0.06
    } else {
        0.06
    };
    let main_lch = main.oklch();
    let hover = main_lch.with_l(main_lch.l + away).rgb();

    let mut out = Tokens::new();
    let mut put = |name: &str, color: Rgb| {
        out.insert(format!("color-{name}"), Value::Color(color));
    };
    put("bg", bg);
    put("surface", surface);
    put("surface-muted", muted);
    put("border", border);
    put("text", text);
    put("text-muted", text_muted);
    put("primary", main);
    put("primary-hover", hover);
    put("on-primary", on_main);
    // Je Signalfarbe eine kräftige Fassung für Text und eine zarte Fläche.
    let tones = [
        ("primary", brand.c, brand.h),
        ("success", 0.14, 150.0),
        ("warning", 0.12, 75.0),
        ("danger", 0.19, 27.0),
    ];
    for (name, c, h) in tones {
        let soft = if dark {
            Oklch::new(0.28, c.min(0.06), h)
        } else {
            Oklch::new(0.955, c.min(0.03), h)
        }
        .rgb();
        let start = Oklch::new(if dark { 0.72 } else { 0.55 }, c, h);
        let strong = readable(start, &[bg, surface, muted, soft], soft_ratio, !dark);
        put(&format!("{name}-soft"), soft);
        if name == "primary" {
            put("primary-text", strong);
            put("focus", strong);
        } else {
            put(name, strong);
        }
    }
    out
}

fn base_tokens(choice: &DesignChoice) -> Tokens {
    let mut out = Tokens::new();
    let mut put = |name: String, value: Value| {
        out.insert(name, value);
    };
    put("font-body".into(), Value::Font(stack(choice.font)));
    put(
        "font-heading".into(),
        Value::Font(stack(choice.heading_font)),
    );
    put("font-mono".into(), Value::Font(stack(Font::Mono)));

    let text = match choice.text_size {
        TextSize::Small => 0.9375,
        TextSize::Normal => 1.0,
        TextSize::Large => 1.125,
    };
    for (name, size) in [
        ("xs", 0.75),
        ("sm", 0.875),
        ("md", 1.0),
        ("lg", 1.25),
        ("xl", 1.5),
        ("2xl", 2.0),
        ("3xl", 2.75),
    ] {
        put(format!("text-{name}"), Value::Rem(size * text));
    }
    let space = match choice.density {
        Density::Compact => 0.75,
        Density::Normal => 1.0,
        Density::Airy => 1.35,
    };
    for (step, size) in [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.5]
        .iter()
        .enumerate()
    {
        put(format!("space-{}", step + 1), Value::Rem(size * space));
    }
    // Bedienelemente bleiben auch dicht gepackt gut antippbar.
    put(
        "control-height".into(),
        Value::Rem((2.75 * space.sqrt() * text).max(2.25)),
    );

    let r = choice.radius;
    put("radius-sm".into(), Value::Px(r / 2));
    put("radius-md".into(), Value::Px(r));
    put("radius-lg".into(), Value::Px(r * 3 / 2));
    put(
        "radius-full".into(),
        Value::Px(if r == 0 { 0 } else { 9999 }),
    );

    let alpha = match choice.shadow {
        Shadow::None => 0,
        Shadow::Soft => 8,
        Shadow::Strong => 18,
    };
    put("shadow-sm".into(), Value::Shadow(1, 3, alpha));
    put("shadow-md".into(), Value::Shadow(4, 14, alpha));
    put("shadow-lg".into(), Value::Shadow(12, 36, alpha));

    let (fast, normal) = match choice.motion {
        Motion::None => (0, 0),
        Motion::Calm => (120, 200),
        Motion::Lively => (180, 360),
    };
    put("duration-fast".into(), Value::Ms(fast));
    put("duration-normal".into(), Value::Ms(normal));
    put(
        "layout-width".into(),
        Value::Rem(match choice.width {
            Width::Narrow => 45.0,
            Width::Normal => 68.0,
            Width::Wide => 90.0,
        }),
    );
    out
}

/// Systemschriften nach Charakter, angelehnt an modernfontstacks.com.
fn stack(font: Font) -> Vec<&'static str> {
    match font {
        Font::Sans => vec![
            "system-ui",
            "-apple-system",
            "Segoe UI",
            "Roboto",
            "sans-serif",
        ],
        Font::Humanist => vec![
            "Seravek",
            "Gill Sans Nova",
            "Ubuntu",
            "Calibri",
            "DejaVu Sans",
            "sans-serif",
        ],
        Font::Geometric => vec!["Avenir", "Montserrat", "Corbel", "URW Gothic", "sans-serif"],
        Font::Rounded => vec![
            "ui-rounded",
            "Hiragino Maru Gothic ProN",
            "Quicksand",
            "Comfortaa",
            "Arial Rounded MT Bold",
            "Nunito",
            "sans-serif",
        ],
        Font::Serif => vec![
            "Iowan Old Style",
            "Palatino Linotype",
            "URW Palladio L",
            "Georgia",
            "serif",
        ],
        Font::Mono => vec![
            "ui-monospace",
            "Cascadia Code",
            "Source Code Pro",
            "Menlo",
            "Consolas",
            "DejaVu Sans Mono",
            "monospace",
        ],
    }
}

/// Stabiler Fingerabdruck (FNV-1a), unabhängig von Zeilenenden.
pub(super) fn fingerprint(text: &str) -> String {
    let hash = text
        .bytes()
        .filter(|b| *b != b'\r')
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("{hash:016x}")
}

pub(super) fn choice_fingerprint(choice: &DesignChoice) -> String {
    fingerprint(&serde_json::to_string(choice).unwrap_or_default())
}

fn block(selector: &str, indent: &str, scheme: &str, sets: &[&Tokens]) -> String {
    let mut text = format!("{indent}{selector} {{\n{indent}  color-scheme: {scheme};\n");
    for (name, value) in sets.iter().flat_map(|s| s.iter()) {
        text.push_str(&format!("{indent}  --{name}: {};\n", value.css()));
    }
    text.push_str(&format!("{indent}}}\n"));
    text
}

/// Der erzeugte Abschnitt der `tokens.css` samt Marken.
pub fn css(choice: &DesignChoice) -> String {
    let set = derive(choice);
    let mut body = String::new();
    match set.mode {
        Mode::Dark => {
            body.push_str(&block(":root", "", "dark", &[&set.base, &set.dark]));
            body.push_str(&block(
                ":root[data-theme=\"light\"]",
                "",
                "light",
                &[&set.light],
            ));
        }
        mode => {
            body.push_str(&block(":root", "", "light", &[&set.base, &set.light]));
            body.push_str(&block(
                ":root[data-theme=\"dark\"]",
                "",
                "dark",
                &[&set.dark],
            ));
            if mode == Mode::Auto {
                body.push_str("@media (prefers-color-scheme: dark) {\n");
                body.push_str(&block(
                    ":root:not([data-theme=\"light\"])",
                    "  ",
                    "dark",
                    &[&set.dark],
                ));
                body.push_str("}\n");
            }
        }
    }
    body.push_str(
        "@media (prefers-reduced-motion: reduce) {\n  :root {\n    --duration-fast: 0ms;\n    --duration-normal: 0ms;\n  }\n}\n",
    );
    format!(
        "{START} source={} body={}\n   Generated by DEVwerft from design/design.json. Change values there, not here. */\n{body}{END}\n",
        choice_fingerprint(choice),
        fingerprint(&body),
    )
}

/// Dieselben Werte im DTCG-Format, für alles, was kein CSS versteht.
pub fn dtcg(choice: &DesignChoice) -> String {
    let set = derive(choice);
    let mut skipped = Map::new();
    let mut group = |name: &str, tokens: &Tokens| {
        let mut out = Map::new();
        for (key, value) in tokens {
            match value.dtcg() {
                Some(token) => {
                    out.insert(key.clone(), token);
                }
                None => {
                    skipped.insert(format!("{name}.{key}"), json!(value.css()));
                }
            }
        }
        Json::Object(out)
    };
    let mut root = json!({
        "$description": "Generated by DEVwerft from design/design.json. Change values there, not here.",
        "base": group("base", &set.base),
        "light": group("light", &set.light),
        "dark": group("dark", &set.dark),
    });
    root["$extensions"] = json!({ "dev.devwerft": { "mode": set.mode, "raw": skipped } });
    serde_json::to_string_pretty(&root).unwrap_or_default() + "\n"
}

/// Ein Farbpaar, das schlecht lesbar ist.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ContrastProblem {
    pub text: String,
    pub background: String,
    pub dark: bool,
    pub ratio: f64,
    pub needed: f64,
}

/// Abgeleitete Farben sind immer lesbar; eigene Werte können das brechen.
pub fn contrast_problems(set: &TokenSet) -> Vec<ContrastProblem> {
    const PAIRS: [(&str, &str); 14] = [
        ("text", "bg"),
        ("text", "surface"),
        ("text", "surface-muted"),
        ("text-muted", "bg"),
        ("text-muted", "surface"),
        ("text-muted", "surface-muted"),
        ("on-primary", "primary"),
        ("on-primary", "primary-hover"),
        ("primary-text", "bg"),
        ("primary-text", "surface"),
        ("primary-text", "primary-soft"),
        ("success", "success-soft"),
        ("warning", "warning-soft"),
        ("danger", "danger-soft"),
    ];
    let needed = 4.5;
    let mut out = Vec::new();
    for (tokens, dark) in [(&set.light, false), (&set.dark, true)] {
        let color = |name: &str| match tokens.get(&format!("color-{name}")) {
            Some(Value::Color(c)) => Some(*c),
            _ => None,
        };
        for (text, background) in PAIRS {
            if let (Some(a), Some(b)) = (color(text), color(background)) {
                let ratio = (contrast(a, b) * 100.0).round() / 100.0;
                if ratio < needed {
                    out.push(ContrastProblem {
                        text: format!("color-{text}"),
                        background: format!("color-{background}"),
                        dark,
                        ratio,
                        needed,
                    });
                }
            }
        }
    }
    out
}

/// Variablen aus einem (vielleicht von Hand geänderten) CSS-Abschnitt.
#[derive(Debug, Default, PartialEq)]
pub(super) struct ParsedCss {
    pub root: BTreeMap<String, String>,
    pub light: BTreeMap<String, String>,
    pub dark: BTreeMap<String, String>,
}

/// Liest die drei Blöcke auf oberster Ebene, unempfindlich gegen Umbrüche
/// durch Formatierer. `Err` nennt, was hier niemand übernehmen kann.
pub(super) fn parse(body: &str) -> Result<ParsedCss, String> {
    let mut out = ParsedCss::default();
    let body = without_comments(body);
    let mut rest = body.as_str();
    while let Some(open) = rest.find('{') {
        let selector = normalize(&rest[..open]).replace('\'', "\"");
        let close = matching_brace(&rest[open..]).ok_or("Klammer fehlt")? + open;
        let inner = &rest[open + 1..close];
        rest = &rest[close + 1..];
        let target = match selector.as_str() {
            ":root" => &mut out.root,
            ":root[data-theme=\"light\"]" => &mut out.light,
            ":root[data-theme=\"dark\"]" => &mut out.dark,
            // Wiederholt nur die Werte von oben.
            s if s.starts_with("@media") => continue,
            other => return Err(other.to_string()),
        };
        for declaration in inner.split(';').map(normalize).filter(|d| !d.is_empty()) {
            let (name, value) = declaration.split_once(':').ok_or(declaration.clone())?;
            let (name, value) = (name.trim(), value.trim());
            if name == "color-scheme" {
                continue;
            }
            match name.strip_prefix("--") {
                Some(name) if valid_name(name) && super::choice::valid_value(value) => {
                    target.insert(name.to_string(), value.to_string());
                }
                _ => return Err(name.to_string()),
            }
        }
    }
    let trailing = normalize(rest);
    if trailing.is_empty() {
        Ok(out)
    } else {
        Err(trailing)
    }
}

fn without_comments(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start..].split_once("*/").map_or("", |(_, r)| r);
    }
    out + rest
}

fn matching_brace(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

pub(super) fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
