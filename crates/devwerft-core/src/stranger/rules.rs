//! Liest aus den SQL-Dateien eines Projekts, wer welche Tabelle sehen darf.
//! Kein vollständiger SQL-Leser: Was er nicht versteht, gilt nie als offen
//! erlaubt, aber auch nie als Schutz, der nicht dasteht.

use std::collections::BTreeMap;
use std::iter::Peekable;
use std::str::Chars;

/// Wer an etwas herankommt, von niemandem bis zu jedem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Level {
    Nobody,
    /// Jeder, der sich ein Konto anlegt.
    Members,
    Everyone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Access {
    pub read: Level,
    /// Vorhandenes ändern oder löschen. Reines Hinzufügen zählt nicht, das ist
    /// bei Formularen gewollt.
    pub change: Level,
}

#[derive(Debug, Clone)]
struct Policy {
    command: String,
    roles: Vec<String>,
    using: Vec<String>,
}

#[derive(Debug, Clone, Default)]
struct Table {
    /// Sichten umgehen die Zeilenrechte, wenn nichts anderes dasteht.
    view: bool,
    protected: bool,
    policies: BTreeMap<String, Policy>,
    anon_denied: bool,
    members_denied: bool,
}

pub(super) const FILES: &str = "storage.objects";

/// Stand nach allen Dateien, in der übergebenen Reihenfolge.
#[derive(Debug, Default)]
pub(super) struct Rules {
    tables: BTreeMap<String, Table>,
}

impl Rules {
    pub fn read<'a>(files: impl IntoIterator<Item = &'a str>) -> Self {
        let mut rules = Self::default();
        rules.tables.insert(
            FILES.into(),
            Table {
                protected: true,
                ..Table::default()
            },
        );
        for sql in files {
            for statement in statements(sql) {
                rules.apply(&statement);
            }
        }
        rules
    }

    pub fn access(&self) -> impl Iterator<Item = (&str, Access)> {
        self.tables
            .iter()
            .map(|(name, table)| (name.as_str(), table.access()))
    }

    fn apply(&mut self, tokens: &[String]) {
        let mut at = Cursor { tokens, pos: 0 };
        match at.next() {
            // In `do $$ … $$` stehen oft Regeln mit einer Bedingung davor.
            "do" => {
                for body in tokens.iter().filter_map(|t| t.strip_prefix(BODY)) {
                    for inner in statements(body) {
                        let start = inner.iter().position(|t| {
                            ["create", "alter", "drop", "grant", "revoke"].contains(&t.as_str())
                        });
                        if let Some(start) = start {
                            self.apply(&inner[start..]);
                        }
                    }
                }
            }
            "create" => self.create(at),
            "alter" => self.alter(at),
            "drop" => match at.next() {
                "policy" => {
                    at.skip(&["if", "exists"]);
                    let policy = at.next().to_string();
                    at.skip(&["on"]);
                    if let Some(table) = at.name().and_then(|n| self.tables.get_mut(&n)) {
                        table.policies.remove(&policy);
                    }
                }
                "table" | "view" | "materialized" | "foreign" => {
                    at.skip(&["table", "view", "if", "exists"]);
                    while let Some(name) = at.name() {
                        self.tables.remove(&name);
                        if !at.skip(&[","]) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            "grant" => self.privileges(tokens, false),
            "revoke" => self.privileges(tokens, true),
            _ => {}
        }
    }

    fn create(&mut self, mut at: Cursor) {
        at.skip(&["or", "replace", "unlogged", "foreign", "recursive"]);
        match at.next() {
            "table" => {
                let known = at.skip(&["if", "not", "exists"]);
                let Some(name) = at.name() else { return };
                if !(known && self.tables.contains_key(&name)) {
                    self.tables.insert(name, Table::default());
                }
            }
            kind @ ("view" | "materialized") => {
                if kind == "materialized" {
                    at.skip(&["view"]);
                }
                at.skip(&["if", "not", "exists"]);
                let Some(name) = at.name() else { return };
                let rest = at.rest();
                let split = rest.iter().position(|t| t == "as").unwrap_or(rest.len());
                let own_check = rest[split..].windows(3).any(|w| w == ["auth", ".", "uid"]);
                self.tables.insert(
                    name,
                    Table {
                        view: true,
                        protected: invoker(&rest[..split]) || own_check,
                        ..Table::default()
                    },
                );
            }
            "policy" => {
                let name = at.next().to_string();
                at.skip(&["on"]);
                let Some(table) = at.name() else { return };
                let mut policy = Policy {
                    command: "all".into(),
                    roles: vec!["public".into()],
                    using: Vec::new(),
                };
                if policy.clauses(at) {
                    self.tables
                        .entry(table)
                        .or_default()
                        .policies
                        .insert(name, policy);
                }
            }
            _ => {}
        }
    }

    fn alter(&mut self, mut at: Cursor) {
        match at.next() {
            "policy" => {
                let name = at.next().to_string();
                at.skip(&["on"]);
                if let Some(policy) = at
                    .name()
                    .and_then(|n| self.tables.get_mut(&n))
                    .and_then(|t| t.policies.get_mut(&name))
                {
                    policy.clauses(at);
                }
            }
            kind @ ("table" | "view") => {
                at.skip(&["if", "exists", "only"]);
                let Some(name) = at.name() else { return };
                let rest = at.rest();
                let says = |words: &[&str]| rest.windows(words.len()).any(|w| w == words);
                if kind == "view" {
                    if let Some(table) = self.tables.get_mut(&name)
                        && rest.iter().any(|t| t == "security_invoker")
                    {
                        table.protected = invoker(rest);
                    }
                    return;
                }
                if says(&["enable", "row", "level", "security"]) {
                    // Auch Tabellen, die woanders angelegt wurden, zählen.
                    self.tables.entry(name.clone()).or_default().protected = true;
                } else if says(&["disable", "row", "level", "security"]) {
                    self.tables.entry(name.clone()).or_default().protected = false;
                }
                match rest {
                    [a, b, new] if a == "rename" && b == "to" => {
                        if let Some(table) = self.tables.remove(&name) {
                            self.tables.insert(new.clone(), table);
                        }
                    }
                    [a, b, schema] if a == "set" && b == "schema" && schema != "public" => {
                        self.tables.remove(&name);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn privileges(&mut self, tokens: &[String], revoke: bool) {
        let to = if revoke { "from" } else { "to" };
        let (Some(on), Some(split)) = (
            tokens.iter().position(|t| t == "on"),
            tokens.iter().rposition(|t| t == to),
        ) else {
            return;
        };
        if on > split || !tokens[..on].iter().any(|t| t == "all" || t == "select") {
            return;
        }
        let roles = &tokens[split..];
        let anon = roles.iter().any(|r| r == "anon");
        let members = roles.iter().any(|r| r == "authenticated");
        let set = |table: &mut Table| {
            if anon {
                table.anon_denied = revoke;
            }
            if members {
                table.members_denied = revoke;
            }
        };
        let mut at = Cursor {
            tokens: &tokens[..split],
            pos: on + 1,
        };
        if at.rest().starts_with(&["all".into(), "tables".into()]) {
            if at.rest().last().is_some_and(|s| s == "public") {
                self.tables
                    .iter_mut()
                    .filter(|(name, _)| *name != FILES)
                    .for_each(|(_, table)| set(table));
            }
            return;
        }
        at.skip(&["table"]);
        while let Some(name) = at.name() {
            if let Some(table) = self.tables.get_mut(&name) {
                set(table);
            }
            if !at.skip(&[","]) {
                break;
            }
        }
    }
}

fn invoker(options: &[String]) -> bool {
    options
        .iter()
        .position(|t| t == "security_invoker")
        .is_some_and(|i| match options.get(i + 1).map(String::as_str) {
            Some("=") => options
                .get(i + 2)
                .is_some_and(|v| ["true", "on", "1", "yes"].contains(&v.trim_matches('\''))),
            _ => true,
        })
}

impl Table {
    fn access(&self) -> Access {
        let policies = |wanted: &[&str]| {
            self.policies
                .values()
                .filter(|p| p.command == "all" || wanted.contains(&p.command.as_str()))
                .map(Policy::level)
                .max()
                .unwrap_or(Level::Nobody)
        };
        let (read, change) = match (self.protected, self.view) {
            (false, true) => (Level::Everyone, Level::Nobody),
            (true, true) => (Level::Nobody, Level::Nobody),
            (false, false) => (Level::Everyone, Level::Everyone),
            (true, false) => (policies(&["select"]), policies(&["update", "delete"])),
        };
        let cap = |level| match level {
            Level::Everyone if !self.anon_denied => Level::Everyone,
            Level::Nobody => Level::Nobody,
            _ if self.members_denied => Level::Nobody,
            _ => Level::Members,
        };
        Access {
            read: cap(read),
            change: cap(change),
        }
    }
}

impl Policy {
    /// Liest `for`, `to`, `using`. `false` bei einschränkenden Regeln: Sie
    /// erlauben für sich genommen nichts.
    fn clauses(&mut self, mut at: Cursor) -> bool {
        loop {
            match at.next() {
                "" => return true,
                "as" => {
                    if at.next() == "restrictive" {
                        return false;
                    }
                }
                "for" => self.command = at.next().to_string(),
                "to" => {
                    self.roles = vec![at.next().to_string()];
                    while at.skip(&[","]) {
                        self.roles.push(at.next().to_string());
                    }
                }
                "using" => self.using = at.group().to_vec(),
                "with" => {
                    at.skip(&["check"]);
                    at.group();
                }
                _ => {}
            }
        }
    }

    fn level(&self) -> Level {
        let who = self
            .roles
            .iter()
            .map(|role| match role.as_str() {
                "public" | "anon" => Level::Everyone,
                "authenticated" => Level::Members,
                _ => Level::Nobody,
            })
            .max()
            .unwrap_or(Level::Nobody);
        who.min(condition(&self.using))
    }
}

/// Für wen ist die Bedingung immer erfüllt? Alles, was von der Zeile abhängt,
/// zählt als Schutz.
fn condition(tokens: &[String]) -> Level {
    let tokens = peel(tokens);
    for (word, pick) in [
        ("or", Level::max as fn(Level, Level) -> Level),
        ("and", Level::min),
    ] {
        let parts = split(tokens, word);
        if parts.len() > 1 {
            return parts
                .into_iter()
                .map(condition)
                .reduce(pick)
                .unwrap_or(Level::Nobody);
        }
    }
    // `(select auth.uid())` ist die schnellere Schreibweise von `auth.uid()`.
    let mut words: Vec<&str> = tokens
        .iter()
        .map(String::as_str)
        .filter(|t| !["(", ")", "select"].contains(t))
        .collect();
    // Umwandlungen wie `'x'::text` ändern nichts an der Aussage.
    while let Some(cast) = words.windows(2).position(|w| w == [":", ":"]) {
        words.drain(cast..(cast + 3).min(words.len()));
    }
    let flat = words.join(" ");
    match flat.as_str() {
        "true" | "1 = 1" | "auth . uid is null" | "auth . role = 'anon'" => Level::Everyone,
        "auth . uid is not null" | "auth . role = 'authenticated'" | "auth . jwt is not null" => {
            Level::Members
        }
        // Welcher Ordner gemeint ist, schützt nicht vor fremden Augen.
        other if other.starts_with("bucket_id = '") && !other.contains(" . ") => Level::Everyone,
        _ => Level::Nobody,
    }
}

/// Entfernt Klammern, die den ganzen Ausdruck umschließen.
fn peel(mut tokens: &[String]) -> &[String] {
    while tokens.first().is_some_and(|t| t == "(") && closing(tokens) == Some(tokens.len() - 1) {
        tokens = &tokens[1..tokens.len() - 1];
    }
    tokens
}

/// Stelle der Klammer, die zur ersten gehört.
fn closing(tokens: &[String]) -> Option<usize> {
    let mut depth = 0usize;
    for (i, token) in tokens.iter().enumerate() {
        match token.as_str() {
            "(" => depth += 1,
            ")" => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn split<'a>(tokens: &'a [String], word: &str) -> Vec<&'a [String]> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (i, token) in tokens.iter().enumerate() {
        match token.as_str() {
            "(" => depth += 1,
            ")" => depth -= 1,
            t if depth == 0 && t == word => {
                parts.push(&tokens[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&tokens[start..]);
    parts
}

#[derive(Clone, Copy)]
struct Cursor<'a> {
    tokens: &'a [String],
    pos: usize,
}

impl<'a> Cursor<'a> {
    /// Das nächste Wort, am Ende leer.
    fn next(&mut self) -> &'a str {
        let token = self.tokens.get(self.pos).map_or("", String::as_str);
        self.pos += 1;
        token
    }

    /// Überspringt die genannten Wörter, soweit sie dastehen.
    fn skip(&mut self, words: &[&str]) -> bool {
        let start = self.pos;
        while self
            .tokens
            .get(self.pos)
            .is_some_and(|t| words.contains(&t.as_str()))
        {
            self.pos += 1;
        }
        self.pos > start
    }

    fn rest(&self) -> &'a [String] {
        self.tokens.get(self.pos..).unwrap_or_default()
    }

    /// Ein Name im öffentlichen Bereich ohne Zusatz. Andere Bereiche sind von
    /// außen nicht erreichbar und behalten ihren Zusatz.
    fn name(&mut self) -> Option<String> {
        let first = self.next();
        if first.is_empty() {
            return None;
        }
        if !self.skip(&["."]) {
            return Some(first.to_string());
        }
        let second = self.next();
        Some(if first == "public" {
            second.to_string()
        } else {
            format!("{first}.{second}")
        })
    }

    /// Der Inhalt der folgenden Klammer.
    fn group(&mut self) -> &'a [String] {
        let rest = self.rest();
        let end = closing(rest).unwrap_or(rest.len());
        self.pos += end + 1;
        rest.get(1..end).unwrap_or_default()
    }
}

/// Kennzeichnet den Inhalt von `$$ … $$`.
const BODY: &str = "$$";

/// Zerlegt SQL in Anweisungen aus Wörtern und Zeichen. Wörter stehen klein,
/// Zeichenketten behalten ihre Anführungszeichen, Kommentare fallen weg.
fn statements(sql: &str) -> Vec<Vec<String>> {
    let mut out = vec![Vec::new()];
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        let current = out.last_mut().expect("nie leer");
        match c {
            ';' => out.push(Vec::new()),
            '-' if chars.peek() == Some(&'-') => {
                chars.by_ref().find(|c| *c == '\n');
            }
            '/' if chars.peek() == Some(&'*') => comment(&mut chars),
            '\'' => current.push(format!("'{}'", quoted(&mut chars, '\''))),
            '"' => current.push(quoted(&mut chars, '"')),
            '$' => {
                let mut tag = String::from("$");
                while let Some(c) = chars.next_if(|c| c.is_alphanumeric() || *c == '_') {
                    tag.push(c);
                }
                if chars.next_if_eq(&'$').is_some() {
                    tag.push('$');
                    let mut body = String::new();
                    while !body.ends_with(&tag) {
                        let Some(c) = chars.next() else { break };
                        body.push(c);
                    }
                    let inner = body.strip_suffix(&tag).unwrap_or(&body);
                    current.push(format!("{BODY}{inner}"));
                }
            }
            c if c.is_alphanumeric() || c == '_' => {
                let mut word = String::from(c);
                while let Some(c) = chars.next_if(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
                {
                    word.push(c);
                }
                current.push(word.to_lowercase());
            }
            c if c.is_whitespace() => {}
            c => current.push(c.to_string()),
        }
    }
    out.retain(|s| !s.is_empty());
    out
}

fn comment(chars: &mut Peekable<Chars>) {
    let mut depth = 0;
    let mut before = '/';
    while let Some(c) = chars.next() {
        match (before, c) {
            ('/', '*') => depth += 1,
            ('*', '/') => depth -= 1,
            _ => {
                before = c;
                continue;
            }
        }
        if depth == 0 {
            return;
        }
        before = ' ';
    }
}

/// Bis zum schließenden Zeichen; verdoppelt steht es für sich selbst.
fn quoted(chars: &mut Peekable<Chars>, end: char) -> String {
    let mut text = String::new();
    while let Some(c) = chars.next() {
        if c == end && chars.next_if_eq(&end).is_none() {
            break;
        }
        text.push(c);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn access(sql: &str, table: &str) -> (Level, Level) {
        let rules = Rules::read([sql]);
        let found = rules.access().find(|(name, _)| *name == table);
        let (_, access) = found.unwrap_or_else(|| panic!("{table} fehlt"));
        (access.read, access.change)
    }

    use Level::{Everyone, Members, Nobody};

    #[test]
    fn ohne_zeilenrechte_steht_alles_offen() {
        let sql = "CREATE TABLE IF NOT EXISTS public.notes (id int, t text default ';');";
        assert_eq!(access(sql, "notes"), (Everyone, Everyone));
        for on in [
            "alter table notes enable row level security;",
            "ALTER TABLE ONLY \"public\".\"notes\" ENABLE ROW LEVEL SECURITY;",
        ] {
            let sql = format!("{sql} {on}");
            assert_eq!(access(&sql, "notes"), (Nobody, Nobody));
            let off = format!("{sql} alter table notes disable row level security;");
            assert_eq!(access(&off, "notes"), (Everyone, Everyone));
        }
        let commented = format!("{sql} -- alter table notes enable row level security;\n");
        assert_eq!(access(&commented, "notes"), (Everyone, Everyone));
        let nested = format!("{sql} /* a /* b */ alter table notes enable row level security; */");
        assert_eq!(access(&nested, "notes"), (Everyone, Everyone));
    }

    fn policy(rest: &str) -> (Level, Level) {
        let sql = format!(
            "create table n (id int); alter table n enable row level security;
             create policy \"Jeder; darf\" on public.n {rest};"
        );
        access(&sql, "n")
    }

    #[test]
    fn regeln_fuer_jeden_und_fuer_angemeldete() {
        for (rest, expected) in [
            ("using (true)", (Everyone, Everyone)),
            ("for select using (true)", (Everyone, Nobody)),
            (
                "for select to anon, authenticated using ((true))",
                (Everyone, Nobody),
            ),
            (
                "for select to authenticated using (true)",
                (Members, Nobody),
            ),
            ("for select to service_role using (true)", (Nobody, Nobody)),
            (
                "for select using (auth.role() = 'authenticated')",
                (Members, Nobody),
            ),
            (
                "for select using ((auth.role() = 'authenticated'::text))",
                (Members, Nobody),
            ),
            (
                "for select using ((select auth.uid()) is not null)",
                (Members, Nobody),
            ),
            (
                "for select using ((select auth.uid()) = user_id)",
                (Nobody, Nobody),
            ),
            (
                "for select using (auth.uid() = user_id or true)",
                (Everyone, Nobody),
            ),
            (
                "for select using (auth.uid() = user_id and true)",
                (Nobody, Nobody),
            ),
            (
                "for delete to authenticated using (true)",
                (Nobody, Members),
            ),
            ("for insert to anon with check (true)", (Nobody, Nobody)),
            ("as restrictive for select using (true)", (Nobody, Nobody)),
            (
                "for select using (exists (select 1 from m where m.a = auth.uid() or true))",
                (Nobody, Nobody),
            ),
        ] {
            assert_eq!(policy(rest), expected, "{rest}");
        }
    }

    #[test]
    fn spaetere_aenderungen_zaehlen() {
        let open = "create table n (id int); alter table n enable row level security;
             create policy p on n for select using (true);";
        let after = |more: &str| access(&format!("{open} {more}"), "n").0;
        assert_eq!(after("drop policy if exists p on n;"), Nobody);
        assert_eq!(
            after("alter policy p on n using (auth.uid() = owner);"),
            Nobody
        );
        assert_eq!(after("alter policy p on n to authenticated;"), Members);
        assert_eq!(after("revoke all on table n from anon;"), Members);
        assert_eq!(after("revoke all on n from anon, authenticated;"), Nobody);
        assert_eq!(
            after(
                "revoke select on all tables in schema public from anon; grant select on n to anon;"
            ),
            Everyone
        );
        let gone = Rules::read([open, "drop table if exists n cascade;"]);
        assert!(gone.access().all(|(name, _)| name != "n"));
        assert_eq!(
            access(&format!("{open} alter table n rename to m;"), "m").0,
            Everyone
        );
        let moved = Rules::read([open, "alter table n set schema private;"]);
        assert!(moved.access().all(|(name, _)| name != "n"));
    }

    #[test]
    fn regeln_in_bedingten_bloecken_gelten_in_funktionen_nicht() {
        let sql = "create table n (id int); alter table n enable row level security;
            do $$ begin if not exists (select 1 from pg_policies) then
              create policy p on n for select using (true); end if; end $$;";
        assert_eq!(access(sql, "n").0, Everyone);
        let function = "create table n (id int);
            create function f() returns void as $x$ begin
              alter table n enable row level security; end $x$ language plpgsql;";
        assert_eq!(access(function, "n").0, Everyone);
    }

    #[test]
    fn sichten_umgehen_die_zeilenrechte() {
        let read = |sql: &str| access(sql, "v");
        assert_eq!(
            read("create view v as select * from n;"),
            (Everyone, Nobody)
        );
        let safe = "create or replace view public.v with (security_invoker = true) as select 1;";
        assert_eq!(read(safe), (Nobody, Nobody));
        assert_eq!(
            read("create view v with (security_invoker=off) as select 1;").0,
            Everyone
        );
        assert_eq!(
            read("create view v as select * from n where o = auth.uid();").0,
            Nobody
        );
        let later = "create view v as select 1; alter view v set (security_invoker = on);";
        assert_eq!(read(later).0, Nobody);
        assert_eq!(read("create materialized view v as select 1;").0, Everyone);
    }

    #[test]
    fn dateiablage_mit_ordnername_ist_offen() {
        let read = |using: &str| {
            let sql = format!("create policy p on storage.objects for select using ({using});");
            access(&sql, FILES).0
        };
        assert_eq!(read("bucket_id = 'belege'"), Everyone);
        assert_eq!(
            read("bucket_id = 'belege' and auth.role() = 'authenticated'"),
            Members
        );
        assert_eq!(read("bucket_id = 'belege' and owner = auth.uid()"), Nobody);
        assert_eq!(access("", FILES), (Nobody, Nobody));
    }

    #[test]
    fn unvollstaendiges_bringt_nichts_durcheinander() {
        for sql in [
            "create",
            "create table",
            "create policy p",
            "create policy p on n using (",
            "alter",
            "alter table",
            "drop policy",
            "grant select",
            "revoke on from",
            "do $$ create",
            "$",
            "'",
            "\"",
            "/*",
            "--",
            ")",
            "grant select on n, to anon",
        ] {
            Rules::read([sql]);
        }
    }
}
