//! Texte für Agenten. Englisch wie die übrigen Aufträge, kurz und ohne
//! Bezug auf ein bestimmtes Modell oder Werkzeug.

use std::path::Path;

use super::usage::Usage;
use super::{store, tokens};

const RULES: &str = "\
The look of this project must stay changeable at any time without touching its code.

- `design/design.json` holds the user's choices and is the only source. `design/tokens.css`
  (CSS variables) and `design/tokens.json` (W3C design tokens format) are generated from it.
  Do not edit the generated files.
- If the project has a user interface, load `design/tokens.css` before all other styles. Where
  CSS does not apply (native, desktop, terminal), read `design/tokens.json` instead.
- Never hard-code colors, fonts, font sizes, spacing, radii, shadows or durations. Use the
  variables: `--color-bg`, `-surface`, `-surface-muted`, `-border`, `-text`, `-text-muted`,
  `-primary`, `-primary-hover`, `-on-primary`, `-primary-soft`, `-primary-text`, `-success`,
  `-warning`, `-danger` (each with `-soft`), `-focus`; `--font-body`, `--font-heading`,
  `--font-mono`; `--text-xs` to `--text-3xl`; `--space-1` to `--space-8`; `--radius-sm`, `-md`,
  `-lg`, `-full`; `--shadow-sm`, `-md`, `-lg`; `--duration-fast`, `-normal`; `--control-height`;
  `--layout-width`.
- Pair colors as intended: `on-primary` text on `primary`, `primary-text` for links and accents
  on normal backgrounds. These pairs are checked for contrast.
- A framework with its own theme (Tailwind, Material, ...) must map its theme to these variables.
- Light and dark follow the device. Setting `data-theme=\"light\"` or `\"dark\"` on the root
  element overrides that.
- Keep content, behaviour and layout in separate components, so a layout can be swapped later.
- A value the choices cannot express goes into `overrides` in `design/design.json`: `all`,
  `light` or `dark`, with the variable name without `--`, for example
  `\"overrides\": { \"all\": { \"sidebar-width\": \"16rem\" } }`. DEVwerft regenerates the files.
  Without DEVwerft, make the same change in both generated files.";

pub(super) fn agents_section() -> String {
    format!("## Design\n\n{RULES}")
}

/// Kurzfassung für einzelne Aufträge. `None`, wenn das Projekt kein Design hat.
pub fn brief(root: &Path) -> Option<String> {
    let choice = store::load(root).ok().flatten()?;
    let own: Vec<String> = [
        &choice.overrides.all,
        &choice.overrides.light,
        &choice.overrides.dark,
    ]
    .into_iter()
    .flat_map(|m| m.keys())
    .filter(|name| {
        let set = tokens::derived(&choice);
        !set.base.contains_key(*name) && !set.light.contains_key(*name)
    })
    .map(|name| format!("`--{name}`"))
    .collect();
    let mut text = format!(
        "<design>\n{RULES}\n- Valid values in `design/design.json`, nothing else: {}.",
        super::choice::allowed_values()
    );
    if !own.is_empty() {
        text.push_str(&format!(
            "\n- Additional variables in this project: {}.",
            own.join(", ")
        ));
    }
    text.push_str("\n</design>");
    Some(text)
}

/// Auftrag, ein bestehendes Projekt auf die Variablen umzustellen.
pub fn migrate_brief(usage: &Usage) -> String {
    let mut text = String::from(
        "Move this project's user interface to its design variables, so the look can be changed \
         in one place. Read the section \"Design\" in AGENTS.md first.\n\n\
         1. Load `design/tokens.css` before all other styles (or map the existing theme to it).\n\
         2. Replace every hard-coded color, font, spacing, radius, shadow and duration with the \
         matching variable. Choose by meaning, not by the closest color.\n\
         3. Do not change content, behaviour or tests. Colors that belong to content (photos, \
         logos, chart data) stay.\n\
         4. Check light and dark mode, then run the project's checks.\n\n\
         Reply in German with a short summary and anything that could not be moved.",
    );
    if !usage.files.is_empty() {
        text.push_str("\n\nMost hard-coded colors:\n");
        for file in &usage.files {
            text.push_str(&format!("- {} ({})\n", file.path, file.count));
        }
    }
    text
}

/// Auftrag aus einem frei formulierten Wunsch, der über die Regler hinausgeht.
pub fn wish_brief(wish: &str) -> String {
    format!(
        "The user wants to change how their software looks:\n<wish>\n{}\n</wish>\n\n\
         Read the section \"Design\" in AGENTS.md and `design/design.json` first.\n\
         1. If choices or `overrides` in `design/design.json` can express the wish, change only \
         that file.\n\
         2. Otherwise change structure or layout in the components, still using only the design \
         variables.\n\
         3. Keep content, behaviour and accessibility. Text needs a contrast of at least 4.5:1.\n\
         4. Run the project's checks.\n\n\
         Reply in German with a short summary of what looks different now.",
        wish.trim()
    )
}
