use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;

use devwerft_core::ecc::{CommandOutput, CommandRunner, RunError};
use devwerft_core::harness::HarnessKind;
use devwerft_core::mcp::{
    CatalogEntry, ConfigFiles, FieldPlace, McpError, McpScope, McpServer, Transport,
    builtin_catalog, overview, parse_catalog, remove_server, secret_vars, write_server,
};

#[derive(Default)]
struct FakeRunner {
    calls: RefCell<Vec<Vec<String>>>,
}

impl CommandRunner for FakeRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let mut call = vec![program.to_string()];
        call.extend(args.iter().map(|a| a.to_string()));
        self.calls.borrow_mut().push(call);
        Ok(CommandOutput {
            success: true,
            stdout: String::new(),
            stderr: String::new(),
        })
    }
}

fn github() -> McpServer {
    McpServer {
        name: "github".into(),
        transport: Transport::Stdio {
            command: "npx".into(),
            args: vec!["-y".into(), "@modelcontextprotocol/server-github".into()],
            env: BTreeMap::from([
                (
                    "GITHUB_PERSONAL_ACCESS_TOKEN".into(),
                    "${GITHUB_PERSONAL_ACCESS_TOKEN}".into(),
                ),
                ("LOG".into(), "info".into()),
            ]),
        },
    }
}

fn memxus() -> McpServer {
    McpServer {
        name: "memxus".into(),
        transport: Transport::Http {
            url: "https://mcp.memxus.com/mcp".into(),
            headers: BTreeMap::from([(
                "Authorization".into(),
                "Bearer ${DEVWERFT_MCP_MEMXUS_AUTHORIZATION}".into(),
            )]),
        },
    }
}

const CATALOG: &str = r#"{
  "mcpServers": {
    "github": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-github"],
      "env": { "GITHUB_PERSONAL_ACCESS_TOKEN": "YOUR_GITHUB_PAT_HERE" },
      "description": "GitHub operations - PRs, issues, repos"
    },
    "ito": { "command": "node", "args": ["/absolute/path/to/x.js"], "description": "x" },
    "filesystem": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/path/to/your/projects"],
      "description": "Filesystem operations (set your path)"
    },
    "memxus": {
      "type": "http",
      "url": "https://mcp.memxus.com/mcp",
      "headers": { "Authorization": "Bearer YOUR_MEMXUS_API_KEY_HERE" },
      "description": "Memory"
    },
    "context7": { "command": "npx", "args": ["-y", "@upstash/context7-mcp@latest"] }
  },
  "_comments": {}
}"#;

fn entry<'a>(catalog: &'a [CatalogEntry], id: &str) -> &'a CatalogEntry {
    catalog.iter().find(|e| e.id == id).unwrap()
}

#[test]
fn katalog_erkennt_felder() {
    let catalog = parse_catalog(CATALOG).unwrap();
    let mut ids: Vec<&str> = catalog.iter().map(|e| e.id.as_str()).collect();
    ids.sort();
    assert_eq!(ids, ["context7", "filesystem", "github", "memxus"]);

    let gh = entry(&catalog, "github");
    assert_eq!(gh.description, "GitHub operations - PRs, issues, repos");
    assert_eq!(gh.fields.len(), 1);
    assert_eq!(gh.fields[0].label, "GitHub PAT");
    assert!(gh.fields[0].secret);
    assert_eq!(
        gh.fields[0].place,
        FieldPlace::Env("GITHUB_PERSONAL_ACCESS_TOKEN".into())
    );

    let fs_entry = entry(&catalog, "filesystem");
    assert_eq!(fs_entry.fields[0].label, "Pfad");
    assert!(!fs_entry.fields[0].secret);
    assert_eq!(fs_entry.fields[0].place, FieldPlace::Arg(2));

    assert!(entry(&catalog, "context7").fields.is_empty());
}

#[test]
fn katalog_fuellt_aus_und_trennt_geheimes() {
    let catalog = parse_catalog(CATALOG).unwrap();
    let values = BTreeMap::from([("env:GITHUB_PERSONAL_ACCESS_TOKEN".into(), "ghp_123".into())]);
    let (server, secrets) = entry(&catalog, "github").fill("github", &values).unwrap();
    assert_eq!(
        server.transport,
        Transport::Stdio {
            command: "npx".into(),
            args: vec!["-y".into(), "@modelcontextprotocol/server-github".into()],
            env: BTreeMap::from([(
                "GITHUB_PERSONAL_ACCESS_TOKEN".into(),
                "${GITHUB_PERSONAL_ACCESS_TOKEN}".into()
            )]),
        }
    );
    assert_eq!(
        secrets,
        vec![("GITHUB_PERSONAL_ACCESS_TOKEN".into(), "ghp_123".into())]
    );

    let values = BTreeMap::from([("header:Authorization".into(), "mx_1".into())]);
    let (server, secrets) = entry(&catalog, "memxus").fill("memxus", &values).unwrap();
    assert_eq!(server, memxus());
    assert_eq!(secrets[0].0, "DEVWERFT_MCP_MEMXUS_AUTHORIZATION");

    let values = BTreeMap::from([("arg:2".into(), "/home/a/code".into())]);
    let (server, secrets) = entry(&catalog, "filesystem")
        .fill("dateien", &values)
        .unwrap();
    assert!(secrets.is_empty());
    assert!(server.summary().ends_with("/home/a/code"));
    assert_eq!(server.name, "dateien");

    let err = entry(&catalog, "github")
        .fill("github", &BTreeMap::new())
        .unwrap_err();
    assert!(matches!(err, McpError::Invalid(m) if m.contains("ausfüllen")));
}

#[test]
fn geheime_variablen() {
    assert_eq!(secret_vars(&github()), ["GITHUB_PERSONAL_ACCESS_TOKEN"]);
    assert_eq!(
        secret_vars(&memxus()),
        ["DEVWERFT_MCP_MEMXUS_AUTHORIZATION"]
    );
}

#[test]
fn schreibt_und_liest_alle_dateiformate() {
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let files = ConfigFiles::new(home.path());
    let runner = FakeRunner::default();

    // Vorhandene Einstellungen bleiben stehen.
    fs::create_dir_all(home.path().join(".gemini")).unwrap();
    fs::write(
        home.path().join(".gemini/settings.json"),
        r#"{"theme":"Dark","general":{"vimMode":true}}"#,
    )
    .unwrap();
    fs::create_dir_all(home.path().join(".codex")).unwrap();
    fs::write(
        home.path().join(".codex/config.toml"),
        "# eigene Notiz\nmodel = \"gpt-5\"\n",
    )
    .unwrap();

    for harness in [
        HarnessKind::Codex,
        HarnessKind::Gemini,
        HarnessKind::Qwen,
        HarnessKind::OpenCode,
    ] {
        for server in [github(), memxus()] {
            write_server(&files, &runner, harness, McpScope::User, None, &server).unwrap();
        }
    }
    write_server(
        &files,
        &runner,
        HarnessKind::Claude,
        McpScope::Project,
        Some(project.path()),
        &github(),
    )
    .unwrap();

    let gemini = fs::read_to_string(home.path().join(".gemini/settings.json")).unwrap();
    assert!(gemini.contains("\"theme\": \"Dark\""));
    assert!(gemini.contains("\"httpUrl\": \"https://mcp.memxus.com/mcp\""));

    let codex = fs::read_to_string(home.path().join(".codex/config.toml")).unwrap();
    assert!(codex.starts_with("# eigene Notiz\nmodel = \"gpt-5\"\n"));
    assert!(codex.contains("env_vars = [\"GITHUB_PERSONAL_ACCESS_TOKEN\"]"));
    assert!(codex.contains("bearer_token_env_var = \"DEVWERFT_MCP_MEMXUS_AUTHORIZATION\""));
    assert!(!codex.contains("${"));

    let opencode = fs::read_to_string(home.path().join(".config/opencode/opencode.json")).unwrap();
    assert!(opencode.contains("{env:GITHUB_PERSONAL_ACCESS_TOKEN}"));
    assert!(opencode.contains("\"type\": \"local\""));

    let claude = fs::read_to_string(project.path().join(".mcp.json")).unwrap();
    assert!(claude.contains("${GITHUB_PERSONAL_ACCESS_TOKEN}"));

    // Rückweg: überall wieder dieselben Server.
    let list = overview(&files, Some(project.path())).unwrap();
    let names: Vec<&str> = list.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["github", "memxus"]);
    let gh = &list[0];
    assert_eq!(gh.server, github());
    assert_eq!(gh.placements.len(), 5);
    assert!(
        gh.placements
            .iter()
            .any(|p| p.harness == HarnessKind::Claude && p.scope == McpScope::Project)
    );
    assert_eq!(list[1].server, memxus());

    // Entfernen nimmt nur diesen Eintrag heraus.
    for harness in [HarnessKind::Codex, HarnessKind::Gemini] {
        remove_server(&files, &runner, harness, McpScope::User, None, "github").unwrap();
    }
    let gemini = fs::read_to_string(home.path().join(".gemini/settings.json")).unwrap();
    assert!(gemini.contains("\"vimMode\": true"));
    assert!(!gemini.contains("server-github"));
    let codex = fs::read_to_string(home.path().join(".codex/config.toml")).unwrap();
    assert!(!codex.contains("server-github"));
    assert!(codex.contains("[mcp_servers.memxus]"));
}

#[test]
fn claude_benutzerebene_ueber_das_eigene_werkzeug() {
    let home = tempfile::tempdir().unwrap();
    let files = ConfigFiles::new(home.path());
    let runner = FakeRunner::default();
    write_server(
        &files,
        &runner,
        HarnessKind::Claude,
        McpScope::User,
        None,
        &memxus(),
    )
    .unwrap();
    remove_server(
        &files,
        &runner,
        HarnessKind::Claude,
        McpScope::User,
        None,
        "memxus",
    )
    .unwrap();
    let calls = runner.calls.borrow();
    assert_eq!(
        calls[0],
        ["claude", "mcp", "remove", "-s", "user", "memxus"]
    );
    assert_eq!(
        calls[1][..6],
        ["claude", "mcp", "add-json", "-s", "user", "memxus"]
    );
    assert!(calls[1][6].contains("\"type\":\"http\""));
    assert_eq!(
        calls[2],
        ["claude", "mcp", "remove", "-s", "user", "memxus"]
    );
    assert!(!home.path().join(".claude.json").exists());
}

#[test]
fn opencode_2_mit_servers_objekt() {
    let project = tempfile::tempdir().unwrap();
    fs::write(
        project.path().join("opencode.json"),
        r#"{"mcp":{"servers":{"alt":{"type":"remote","url":"https://a"}}}}"#,
    )
    .unwrap();
    let files = ConfigFiles::new(project.path().join("home"));
    write_server(
        &files,
        &FakeRunner::default(),
        HarnessKind::OpenCode,
        McpScope::Project,
        Some(project.path()),
        &github(),
    )
    .unwrap();
    let text = fs::read_to_string(project.path().join("opencode.json")).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(value["mcp"]["servers"]["github"].is_object());
    assert!(value["mcp"]["github"].is_null());
}

#[test]
fn codex_lehnt_unpassende_geheimnisse_ab() {
    let home = tempfile::tempdir().unwrap();
    let files = ConfigFiles::new(home.path());
    let server = McpServer {
        name: "x".into(),
        transport: Transport::Stdio {
            command: "x".into(),
            args: vec![],
            env: BTreeMap::from([("TOKEN".into(), "${ANDERS}".into())]),
        },
    };
    let err = write_server(
        &files,
        &FakeRunner::default(),
        HarnessKind::Codex,
        McpScope::User,
        None,
        &server,
    )
    .unwrap_err();
    assert!(matches!(err, McpError::Unsupported("Codex", _)));
}

#[test]
fn ungueltige_namen_und_fehlendes_projekt() {
    let home = tempfile::tempdir().unwrap();
    let files = ConfigFiles::new(home.path());
    let mut server = github();
    server.name = "mit leerzeichen".into();
    assert!(
        write_server(
            &files,
            &FakeRunner::default(),
            HarnessKind::Gemini,
            McpScope::User,
            None,
            &server
        )
        .is_err()
    );
    assert!(
        write_server(
            &files,
            &FakeRunner::default(),
            HarnessKind::Gemini,
            McpScope::Project,
            None,
            &github()
        )
        .is_err()
    );
    // Kein Projekt: nur Benutzerebene in der Übersicht, kein Fehler.
    assert!(overview(&files, None).unwrap().is_empty());
    assert_eq!(
        files.path(HarnessKind::Kimi, McpScope::User, None),
        Some(home.path().join(".kimi-code/mcp.json"))
    );
}

#[test]
fn kaputte_datei_meldet_sich_verstaendlich() {
    let home = tempfile::tempdir().unwrap();
    fs::create_dir_all(home.path().join(".qwen")).unwrap();
    fs::write(home.path().join(".qwen/settings.json"), "{ // Kommentar\n}").unwrap();
    let err = overview(&ConfigFiles::new(home.path()), None).unwrap_err();
    assert!(matches!(err, McpError::Invalid(m) if m.contains("settings.json")));
}

#[test]
fn ludmanager_ist_mitgebracht() {
    let catalog = builtin_catalog();
    let lm = entry(&catalog, "ludmanager");
    assert!(lm.builtin);
    assert_eq!(lm.fields.len(), 1);
    assert_eq!(lm.fields[0].label, "Ludmanager API Key");
    assert!(lm.fields[0].secret);
    let values = BTreeMap::from([("header:Authorization".into(), "lm_live_x".into())]);
    let (server, secrets) = lm.fill("ludmanager", &values).unwrap();
    assert_eq!(
        server.transport,
        Transport::Http {
            url: "https://ludmanager.de/api/proxy/mcp".into(),
            headers: BTreeMap::from([(
                "Authorization".into(),
                "Bearer ${DEVWERFT_MCP_LUDMANAGER_AUTHORIZATION}".into()
            )]),
        }
    );
    assert_eq!(
        secrets,
        vec![(
            "DEVWERFT_MCP_LUDMANAGER_AUTHORIZATION".into(),
            "lm_live_x".into()
        )]
    );
}

#[test]
fn kimi_bekommt_geheime_werte_ueber_umgebung_statt_platzhalter() {
    let home = tempfile::tempdir().unwrap();
    let files = ConfigFiles::new(home.path());
    for server in [github(), memxus()] {
        write_server(
            &files,
            &FakeRunner::default(),
            HarnessKind::Kimi,
            McpScope::User,
            None,
            &server,
        )
        .unwrap();
    }
    let text = fs::read_to_string(home.path().join(".kimi-code/mcp.json")).unwrap();
    // Kimi ersetzt keine Platzhalter, sie kämen wörtlich beim Server an.
    assert!(!text.contains("${"), "{text}");
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["mcpServers"]["github"]["env"]["LOG"], "info");
    assert_eq!(
        json["mcpServers"]["memxus"]["bearerTokenEnvVar"],
        "DEVWERFT_MCP_MEMXUS_AUTHORIZATION"
    );

    // Beim Lesen sind die Verweise wieder da, sonst fehlt der Wert beim Sitzungsstart.
    let servers = overview(&files, None).unwrap();
    assert_eq!(servers[0].server, github());
    assert_eq!(servers[1].server, memxus());
}

#[test]
fn kimi_lehnt_verweise_ab_die_es_nicht_aufloesen_kann() {
    let home = tempfile::tempdir().unwrap();
    let files = ConfigFiles::new(home.path());
    let stdio = |args: &[&str], env: &[(&str, &str)]| Transport::Stdio {
        command: "npx".into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        env: env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    };
    let http = |url: &str, header: &str| Transport::Http {
        url: url.into(),
        headers: BTreeMap::from([("X-Key".into(), header.into())]),
    };
    for transport in [
        stdio(&["--key", "${KEY}"], &[]),
        stdio(&[], &[("A", "${B}")]),
        http("https://example.com/${KEY}", "x"),
        http("https://example.com", "${KEY}"),
    ] {
        let server = McpServer {
            name: "x".into(),
            transport,
        };
        let result = write_server(
            &files,
            &FakeRunner::default(),
            HarnessKind::Kimi,
            McpScope::User,
            None,
            &server,
        );
        assert!(matches!(result, Err(McpError::Unsupported("Kimi Code", _))));
    }
    assert!(!home.path().join(".kimi-code/mcp.json").exists());
}

/// Antigravity CLI ersetzt keine `${VAR}`-Verweise, Programme erben aber die
/// Umgebung der Sitzung (nachgestellt mit 1.6.4).
#[test]
fn antigravity_bekommt_nie_einen_offenen_schluessel() {
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let files = ConfigFiles::new(home.path());
    let write = |server: &McpServer| {
        write_server(
            &files,
            &FakeRunner::default(),
            HarnessKind::Antigravity,
            McpScope::Project,
            Some(project.path()),
            server,
        )
    };
    write(&github()).unwrap();
    let open = McpServer {
        name: "offen".into(),
        transport: Transport::Http {
            url: "https://mcp.example.org/mcp".into(),
            headers: Default::default(),
        },
    };
    write(&open).unwrap();
    let text = fs::read_to_string(project.path().join(".agents/mcp_config.json")).unwrap();
    assert!(text.contains("\"serverUrl\": \"https://mcp.example.org/mcp\""));
    assert!(!text.contains("${"));

    let list = overview(&files, Some(project.path())).unwrap();
    let servers: Vec<_> = list.iter().map(|s| s.server.clone()).collect();
    assert_eq!(servers, [github(), open]);

    let err = write(&memxus()).unwrap_err();
    assert!(matches!(err, McpError::Unsupported("Antigravity CLI", _)));
}
