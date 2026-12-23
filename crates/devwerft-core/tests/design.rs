//! Wandelbares Design je Projekt (ADR-0041).

use std::fs;
use std::path::Path;

use devwerft_core::design::{
    DesignChoice, DesignError, Mode, Tint, brief, contrast_problems, css, derive, dtcg, history,
    load, migrate_brief, save, styles, sync, usage, wish_brief, write,
};
use devwerft_core::git::Repo;
use tempfile::TempDir;

fn read(root: &Path, file: &str) -> String {
    fs::read_to_string(root.join(file)).unwrap()
}

fn put(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Projekt mit einem ersten Commit.
fn repo() -> (TempDir, Repo) {
    let dir = TempDir::new().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    repo.set_identity("Test", "test@example.com").unwrap();
    put(dir.path(), "README.md", "# Test\n");
    repo.stage(&["README.md"]).unwrap();
    repo.commit("chore: Start").unwrap();
    (dir, repo)
}

fn color(hex: &str) -> DesignChoice {
    DesignChoice {
        primary: hex.into(),
        ..DesignChoice::default()
    }
}

#[test]
fn jede_farbe_bleibt_in_jedem_stil_lesbar() {
    let primaries = [
        "#000000", "#ffffff", "#facc15", "#00ff00", "#1e1b4b", "#ff0000", "#808080", "#2563eb",
    ];
    for style in styles() {
        for primary in primaries {
            for tint in [Tint::Neutral, Tint::Cool, Tint::Warm, Tint::Brand] {
                for high_contrast in [false, true] {
                    let choice = DesignChoice {
                        primary: primary.into(),
                        tint,
                        high_contrast,
                        ..style.choice.clone()
                    };
                    let problems = contrast_problems(&derive(&choice));
                    assert!(
                        problems.is_empty(),
                        "{} {primary} {tint:?}: {problems:?}",
                        style.id
                    );
                }
            }
        }
    }
}

#[test]
fn stile_sind_gueltig_und_verschieden() {
    let all = styles();
    assert!(all.len() >= 6);
    for style in &all {
        style.choice.validate().unwrap();
        assert_eq!(style.choice.style, style.id);
    }
    let mut sheets: Vec<String> = all.iter().map(|s| css(&s.choice)).collect();
    sheets.sort();
    sheets.dedup();
    assert_eq!(sheets.len(), all.len());
}

#[test]
fn css_folgt_geraet_und_laesst_sich_umschalten() {
    let auto = css(&DesignChoice::default());
    assert!(auto.contains("--color-primary: #2563eb;"));
    assert!(auto.contains("@media (prefers-color-scheme: dark)"));
    assert!(auto.contains(":root[data-theme=\"dark\"]"));
    assert!(auto.contains("prefers-reduced-motion"));

    let dark = css(&DesignChoice {
        mode: Mode::Dark,
        ..DesignChoice::default()
    });
    assert!(!dark.contains("prefers-color-scheme"));
    assert!(dark.contains(":root[data-theme=\"light\"]"));
}

#[test]
fn json_folgt_dem_offenen_format() {
    let json: serde_json::Value = serde_json::from_str(&dtcg(&DesignChoice::default())).unwrap();
    let primary = &json["light"]["color-primary"];
    assert_eq!(primary["$type"], "color");
    assert_eq!(primary["$value"]["colorSpace"], "srgb");
    assert_eq!(primary["$value"]["hex"], "#2563eb");
    assert_eq!(json["base"]["text-md"]["$value"]["unit"], "rem");
    assert_eq!(json["base"]["shadow-md"]["$type"], "shadow");
    assert!(json["dark"]["color-primary"]["$value"].is_object());
}

#[test]
fn unvollstaendige_datei_nutzt_standards_und_schaedliche_wird_abgelehnt() {
    let dir = TempDir::new().unwrap();
    assert!(load(dir.path()).unwrap().is_none());
    put(
        dir.path(),
        "design/design.json",
        r##"{"primary":"#ff8800","radius":3}"##,
    );
    let choice = load(dir.path()).unwrap().unwrap();
    assert_eq!((choice.primary.as_str(), choice.radius), ("#ff8800", 3));

    for bad in [
        r##"{"primary":"red;} body{display:none"}"##,
        r##"{"radius":500}"##,
        r##"{"schema":9}"##,
        r##"{"overrides":{"all":{"x":"url(https://example.com/a.png)"}}}"##,
        r##"{"overrides":{"all":{"x":"1px;} * {color:red"}}}"##,
        r##"{"overrides":{"all":{"a b":"1px"}}}"##,
        "kein json",
    ] {
        put(dir.path(), "design/design.json", bad);
        assert!(
            matches!(load(dir.path()), Err(DesignError::Invalid(_))),
            "{bad}"
        );
    }
}

#[cfg(unix)]
#[test]
fn schreibt_nicht_durch_einen_verweis_nach_aussen() {
    let dir = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("design")).unwrap();
    assert!(matches!(
        write(dir.path(), &DesignChoice::default()),
        Err(DesignError::Outside)
    ));
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn speichern_committet_nur_das_design() {
    let (dir, repo) = repo();
    let root = dir.path();
    put(root, "offen.txt", "in Arbeit");
    put(root, "README.md", "# Bereitgestellt\n");
    repo.stage(&["README.md"]).unwrap();

    let result = save(root, &color("#15803d")).unwrap();
    let detail = repo.commit_detail(&result.commit.unwrap()).unwrap();
    let mut files: Vec<String> = detail.files.into_iter().map(|f| f.path).collect();
    files.sort();
    assert_eq!(
        files,
        [
            "AGENTS.md",
            "design/design.json",
            "design/tokens.css",
            "design/tokens.json"
        ]
    );
    // Die übrigen Änderungen sind genau so offen wie vorher.
    let status = repo.status().unwrap();
    assert_eq!(status.len(), 2, "{status:?}");
    assert!(
        status
            .iter()
            .any(|c| c.path == "README.md" && c.staged.is_some())
    );

    // Nochmal dasselbe speichern erzeugt keinen leeren Commit.
    assert_eq!(save(root, &color("#15803d")).unwrap().commit, None);
}

#[test]
fn offene_aenderungen_an_agents_md_bleiben_offen() {
    let (dir, repo) = repo();
    let root = dir.path();
    put(root, "AGENTS.md", "# Meine Regeln\n");
    let result = save(root, &DesignChoice::default()).unwrap();
    assert!(result.commit.is_some());
    let status = repo.status().unwrap();
    assert_eq!(status.len(), 1);
    assert_eq!(status[0].path, "AGENTS.md");
    let text = read(root, "AGENTS.md");
    assert!(text.starts_with("# Meine Regeln\n") && text.contains("## Design"));
}

#[test]
fn abschnitt_in_agents_md_steht_nur_einmal() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "AGENTS.md", "# Oben\n");
    put(dir.path(), "CLAUDE.md", "# Claude\n");
    write(dir.path(), &color("#111111")).unwrap();
    let first = read(dir.path(), "AGENTS.md");
    put(dir.path(), "AGENTS.md", &format!("{first}\n# Unten\n"));
    write(dir.path(), &color("#222222")).unwrap();
    let text = read(dir.path(), "AGENTS.md");
    assert_eq!(text.matches("## Design").count(), 1);
    assert!(text.starts_with("# Oben") && text.trim_end().ends_with("# Unten"));
    assert!(read(dir.path(), "CLAUDE.md").contains("@AGENTS.md"));
}

#[test]
fn projekt_im_unterordner_und_ohne_git() {
    let (dir, repo) = repo();
    let app = dir.path().join("apps/web");
    fs::create_dir_all(&app).unwrap();
    assert!(save(&app, &color("#15803d")).unwrap().commit.is_some());
    save(&app, &color("#b91c1c")).unwrap();
    assert!(repo.status().unwrap().is_empty());
    assert_eq!(history(&app).len(), 1);

    let plain = TempDir::new().unwrap();
    assert_eq!(save(plain.path(), &color("#15803d")).unwrap().commit, None);
    assert!(plain.path().join("design/tokens.css").is_file());
    assert!(history(plain.path()).is_empty());
}

#[test]
fn fruehere_designs_lassen_sich_zurueckholen() {
    let (dir, _repo) = repo();
    let root = dir.path();
    for hex in ["#111111", "#222222", "#111111", "#333333"] {
        save(root, &color(hex)).unwrap();
    }
    let old: Vec<String> = history(root)
        .into_iter()
        .map(|v| v.choice.primary)
        .collect();
    // Ohne das aktuelle, jedes nur einmal, neuestes zuerst.
    assert_eq!(old, ["#111111", "#222222"]);
    let back = history(root).pop().unwrap().choice;
    save(root, &back).unwrap();
    assert_eq!(load(root).unwrap().unwrap().primary, "#222222");
}

#[test]
fn sync_zieht_nach_wenn_ein_agent_die_wahl_aendert() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), &DesignChoice::default()).unwrap();
    let json = read(dir.path(), "design/design.json").replace("#2563eb", "#15803d");
    put(dir.path(), "design/design.json", &json);
    let choice = sync(dir.path()).unwrap().unwrap();
    assert!(choice.overrides.is_empty(), "{:?}", choice.overrides);
    let css = read(dir.path(), "design/tokens.css");
    assert!(css.contains("--color-primary: #15803d;"));
    assert!(!css.contains("#2563eb"));
}

#[test]
fn werte_direkt_im_css_gehen_nicht_verloren() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    write(root, &DesignChoice::default()).unwrap();
    let css = read(root, "design/tokens.css")
        .replacen(
            "--color-primary: #2563eb;",
            "--color-primary: #FF0000; /* rot */\n  --sidebar-width: 16rem;",
            1,
        )
        .replacen("--radius-md: 10px;", "--radius-md:\n    12px;", 1);
    put(
        root,
        "design/tokens.css",
        &format!("{css}\n.eigenes {{ color: red; }}\n"),
    );

    let choice = sync(root).unwrap().unwrap();
    assert_eq!(choice.overrides.light["color-primary"], "#FF0000");
    assert_eq!(choice.overrides.all["sidebar-width"], "16rem");
    assert_eq!(choice.overrides.all["radius-md"], "12px");
    assert_eq!(choice.overrides.all.len(), 2, "{:?}", choice.overrides);
    assert!(choice.overrides.dark.is_empty());

    let after = read(root, "design/tokens.css");
    assert!(after.contains("--color-primary: #ff0000;") && after.contains(".eigenes"));
    assert!(brief(root).unwrap().contains("`--sidebar-width`"));
    // Danach ist Ruhe.
    assert_eq!(sync(root).unwrap().unwrap(), choice);
    assert_eq!(read(root, "design/tokens.css"), after);
}

#[test]
fn umformatiertes_css_ist_keine_aenderung() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), &DesignChoice::default()).unwrap();
    let css = read(dir.path(), "design/tokens.css")
        .replace("  --", "\t--")
        .replace('\n', "\r\n")
        .replace("\"Segoe UI\"", "'Segoe UI'");
    put(dir.path(), "design/tokens.css", &css);
    assert!(sync(dir.path()).unwrap().unwrap().overrides.is_empty());
}

#[test]
fn unbekanntes_im_abschnitt_wird_nicht_ueberschrieben() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), &DesignChoice::default()).unwrap();
    let css = read(dir.path(), "design/tokens.css").replacen(
        "/* devwerft:design:end */",
        "body { margin: 0 }\n/* devwerft:design:end */",
        1,
    );
    put(dir.path(), "design/tokens.css", &css);
    assert!(matches!(sync(dir.path()), Err(DesignError::HandEdited(_))));
    assert_eq!(read(dir.path(), "design/tokens.css"), css);
}

#[test]
fn eigene_werte_mit_schlechtem_kontrast_fallen_auf() {
    let mut choice = DesignChoice::default();
    choice
        .overrides
        .light
        .insert("color-text".into(), "#eeeeee".into());
    let problems = contrast_problems(&derive(&choice));
    assert!(!problems.is_empty());
    assert!(problems.iter().all(|p| p.text == "color-text" && !p.dark));
}

#[test]
fn nutzung_zaehlt_feste_farben_ausserhalb_des_designs() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    write(root, &DesignChoice::default()).unwrap();
    assert_eq!(usage(root).ui_files, 0);
    put(
        root,
        "src/a.css",
        "a { color: #fff; background: #000; }\nb { color: var(--color-text); }\n",
    );
    put(
        root,
        "src/App.tsx",
        "export const A = () => <b style={{ color: '#123456' }} />;\n",
    );
    put(root, "node_modules/x/y.css", "a { color: #fff; }\n");
    let before = usage(root);
    assert_eq!(
        (before.ui_files, before.hardcoded, before.linked),
        (2, 3, false)
    );
    assert_eq!(before.files[0].path, "src/a.css");
    assert!(migrate_brief(&before).contains("src/a.css (2)"));
    put(root, "src/main.ts", "import '../design/tokens.css';\n");
    assert!(usage(root).linked);
}

#[test]
fn auftraege_nennen_regeln_und_wunsch() {
    let dir = TempDir::new().unwrap();
    assert_eq!(brief(dir.path()), None);
    write(dir.path(), &DesignChoice::default()).unwrap();
    assert!(
        brief(dir.path())
            .unwrap()
            .contains("Never hard-code colors")
    );
    assert!(wish_brief("  Menü links ").contains("<wish>\nMenü links\n</wish>"));
}

#[test]
fn ungueltige_wahl_nennt_die_erlaubten_werte() {
    let dir = TempDir::new().unwrap();
    put(
        dir.path(),
        "design/design.json",
        r#"{"schema":1,"tint":{"warm":{}}}"#,
    );
    let err = load(dir.path()).unwrap_err().to_string();
    for part in [
        r#"tint: "neutral"|"cool"|"warm"|"brand""#,
        r#"textSize: "normal"|"small"|"large""#,
        "radius: 0-32",
    ] {
        assert!(err.contains(part), "{part} fehlt in {err}");
    }

    write(dir.path(), &DesignChoice::default()).unwrap();
    let text = brief(dir.path()).unwrap();
    assert!(text.contains(r#"headingFont: "sans"|"humanist""#), "{text}");
}
