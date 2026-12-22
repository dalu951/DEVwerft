//! Befehle für das wandelbare Design eines Projekts (ADR-0041).

use std::collections::BTreeMap;
use std::path::PathBuf;

use devwerft_core::design::{
    self, ContrastProblem, DesignChoice, DesignError, DesignVersion, SaveResult, Style, Tokens,
    Usage,
};
use serde::Serialize;

use super::blocking;

#[derive(Debug, Serialize)]
pub struct DesignOverview {
    /// `None`, solange das Projekt noch kein Design hat.
    pub choice: Option<DesignChoice>,
    pub usage: Usage,
    pub history: Vec<DesignVersion>,
}

/// Fertige CSS-Werte für die Vorschau, ohne etwas zu speichern.
#[derive(Debug, Serialize)]
pub struct DesignPreview {
    pub light: BTreeMap<String, String>,
    pub dark: BTreeMap<String, String>,
    pub problems: Vec<ContrastProblem>,
}

fn preview(choice: &DesignChoice) -> Result<DesignPreview, DesignError> {
    choice.validate()?;
    let set = design::derive(choice);
    let css = |colors: &Tokens| {
        set.base
            .iter()
            .chain(colors)
            .map(|(name, value)| (format!("--{name}"), value.css()))
            .collect()
    };
    Ok(DesignPreview {
        light: css(&set.light),
        dark: css(&set.dark),
        problems: design::contrast_problems(&set),
    })
}

#[tauri::command]
pub fn design_styles() -> Vec<Style> {
    design::styles()
}

#[tauri::command]
pub fn design_preview(choice: DesignChoice) -> Result<DesignPreview, String> {
    preview(&choice).map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn design_overview(project: PathBuf) -> Result<DesignOverview, String> {
    blocking(move || {
        let choice = design::sync(&project)?;
        Ok::<_, DesignError>(DesignOverview {
            choice,
            usage: design::usage(&project),
            history: design::history(&project),
        })
    })
    .await
}

#[tauri::command]
pub async fn design_save(project: PathBuf, choice: DesignChoice) -> Result<SaveResult, String> {
    blocking(move || design::save(&project, &choice)).await
}

/// Auftrag an den Agenten, das Projekt auf die Design-Variablen umzustellen.
#[tauri::command]
pub async fn design_migrate_brief(project: PathBuf) -> Result<String, String> {
    blocking(move || Ok::<_, String>(design::migrate_brief(&design::usage(&project)))).await
}

/// Auftrag an den Agenten aus einem frei formulierten Wunsch.
#[tauri::command]
pub fn design_wish_brief(wish: String) -> String {
    design::wish_brief(&wish)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vorschau_liefert_beide_modi_und_prueft_die_wahl() {
        let mut choice = DesignChoice::default();
        let result = preview(&choice).unwrap();
        assert_eq!(result.light["--color-primary"], "#2563eb");
        assert_ne!(result.light["--color-bg"], result.dark["--color-bg"]);
        assert!(result.dark.contains_key("--space-1"));
        assert!(result.problems.is_empty());
        choice.primary = "blau".into();
        assert!(preview(&choice).is_err());
    }
}
