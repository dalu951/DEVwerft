//! Verlauf mit Zweigen (ADR-0080). Reihenfolge und Linien aller Commits werden
//! einmal berechnet, die Oberfläche holt sich nur den sichtbaren Ausschnitt.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use git2::{Oid, Sort};
use serde::{Deserialize, Serialize};

use super::error::GitError;
use super::repo::Repo;

/// Mehr Spuren nebeneinander zeichnet die Oberfläche nicht.
const MAX_LANES: usize = 12;
/// So viele Zeilen gibt es höchstens auf einmal.
const MAX_ROWS: usize = 500;
/// So viele Verläufe bleiben im Speicher, z. B. zwei Projekte.
const KEPT: usize = 2;

/// Welche Commits zu sehen sind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GraphScope {
    /// Alles, was von einem Branch oder Tag aus erreichbar ist.
    All,
    /// Nur der ausgecheckte Stand und seine Vorgänger.
    Head,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RefKind {
    Head,
    Branch,
    Remote,
    Tag,
}

/// Name, der auf einen Commit zeigt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RefLabel {
    pub name: String,
    pub kind: RefKind,
}

/// Linie von der Spur `from` dieser Zeile zur Spur `to` der nächsten.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Edge {
    pub from: u8,
    pub to: u8,
    /// Spur, deren Farbe die Linie trägt.
    pub color: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GraphRow {
    pub id: String,
    pub summary: String,
    pub author: String,
    /// Sekunden seit 1970-01-01 UTC.
    pub time: i64,
    pub lane: u8,
    pub edges: Vec<Edge>,
    pub merge: bool,
    pub refs: Vec<RefLabel>,
}

/// Ein Ausschnitt des Verlaufs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GraphPage {
    /// Ändert sich, sobald sich ein Branch oder Tag bewegt. Zeilen aus zwei
    /// Fassungen passen nicht zusammen.
    pub version: String,
    pub total: usize,
    /// So viele Spuren braucht der ganze Verlauf nebeneinander.
    pub lanes: usize,
    pub offset: usize,
    pub rows: Vec<GraphRow>,
}

struct Line {
    id: Oid,
    lane: u8,
    merge: bool,
    edges: Box<[Edge]>,
}

struct Graph {
    version: String,
    lanes: usize,
    lines: Vec<Line>,
    refs: HashMap<Oid, Vec<RefLabel>>,
}

/// Merkt sich die zuletzt berechneten Verläufe.
#[derive(Default)]
pub struct Graphs(Mutex<Vec<(PathBuf, GraphScope, Arc<Graph>)>>);

impl Graphs {
    /// Zeilen `offset..offset + count`, neueste zuerst.
    pub fn page(
        &self,
        repo: &Repo,
        scope: GraphScope,
        offset: usize,
        count: usize,
    ) -> Result<GraphPage, GitError> {
        let graph = self.graph(repo, scope)?;
        let start = offset.min(graph.lines.len());
        let end = start
            .saturating_add(count.min(MAX_ROWS))
            .min(graph.lines.len());
        let rows = graph.lines[start..end]
            .iter()
            .map(|line| {
                let commit = repo.inner.find_commit(line.id)?;
                Ok(GraphRow {
                    id: line.id.to_string(),
                    summary: commit
                        .summary_bytes()
                        .map(|s| String::from_utf8_lossy(s).into_owned())
                        .unwrap_or_default(),
                    author: String::from_utf8_lossy(commit.author().name_bytes()).into_owned(),
                    time: commit.time().seconds(),
                    lane: line.lane,
                    edges: line.edges.to_vec(),
                    merge: line.merge,
                    refs: graph.refs.get(&line.id).cloned().unwrap_or_default(),
                })
            })
            .collect::<Result<_, GitError>>()?;
        Ok(GraphPage {
            version: graph.version.clone(),
            total: graph.lines.len(),
            lanes: graph.lanes,
            offset: start,
            rows,
        })
    }

    fn graph(&self, repo: &Repo, scope: GraphScope) -> Result<Arc<Graph>, GitError> {
        let (tips, refs) = repo.tips(scope)?;
        let version = version(&tips, &refs);
        let key = repo.inner.path();
        // Die Sperre bleibt beim Berechnen: Zwei Ausschnitte desselben Verlaufs
        // sollen nicht zweimal rechnen.
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let fits = |(path, of, graph): &(PathBuf, GraphScope, Arc<Graph>)| {
            path == key && *of == scope && graph.version == version
        };
        if let Some(found) = kept.iter().position(fits) {
            return Ok(Arc::clone(&kept[found].2));
        }
        let (lines, lanes) = repo.lines(&tips)?;
        let graph = Arc::new(Graph {
            version,
            lanes,
            lines,
            refs,
        });
        kept.retain(|(path, of, _)| path != key || *of != scope);
        kept.insert(0, (key.to_path_buf(), scope, Arc::clone(&graph)));
        kept.truncate(KEPT);
        Ok(graph)
    }
}

fn version(tips: &[Oid], refs: &HashMap<Oid, Vec<RefLabel>>) -> String {
    let mut names: Vec<String> = refs
        .iter()
        .flat_map(|(id, labels)| labels.iter().map(move |l| format!("{id} {}", l.name)))
        .chain(tips.iter().map(Oid::to_string))
        .collect();
    names.sort_unstable();
    super::repo::blob_id(names.join("\n").as_bytes()).unwrap_or_default()
}

impl Repo {
    /// Wo der Verlauf beginnt und welche Namen an den Commits stehen.
    #[allow(clippy::type_complexity)]
    fn tips(&self, scope: GraphScope) -> Result<(Vec<Oid>, HashMap<Oid, Vec<RefLabel>>), GitError> {
        let mut refs: HashMap<Oid, Vec<RefLabel>> = HashMap::new();
        let head = self.head_commit()?.map(|c| c.id());
        let current = self.head_branch_name();
        let detached = self.inner.head_detached().unwrap_or(false);
        if let Some(head) = head.filter(|_| detached) {
            refs.entry(head).or_default().push(RefLabel {
                name: "HEAD".into(),
                kind: RefKind::Head,
            });
        }
        for reference in self.inner.references()?.flatten() {
            let Ok(full) = reference.name() else { continue };
            let (kind, name) = if let Some(name) = full.strip_prefix("refs/heads/") {
                let own = !detached && current.as_deref() == Some(name);
                (if own { RefKind::Head } else { RefKind::Branch }, name)
            } else if let Some(name) = full.strip_prefix("refs/remotes/") {
                // `origin/HEAD` verweist nur auf einen anderen Branch.
                if name.ends_with("/HEAD") {
                    continue;
                }
                (RefKind::Remote, name)
            } else if let Some(name) = full.strip_prefix("refs/tags/") {
                (RefKind::Tag, name)
            } else {
                continue;
            };
            // Tags können auch auf Dateien zeigen.
            let Ok(commit) = reference.peel_to_commit() else {
                continue;
            };
            refs.entry(commit.id()).or_default().push(RefLabel {
                name: name.to_string(),
                kind,
            });
        }
        for labels in refs.values_mut() {
            labels.sort_by(|a, b| (a.kind as u8, &a.name).cmp(&(b.kind as u8, &b.name)));
        }
        let mut tips: Vec<Oid> = match scope {
            GraphScope::Head => head.into_iter().collect(),
            GraphScope::All => refs.keys().copied().chain(head).collect(),
        };
        tips.sort_unstable();
        tips.dedup();
        Ok((tips, refs))
    }

    fn lines(&self, tips: &[Oid]) -> Result<(Vec<Line>, usize), GitError> {
        let mut walk = self.inner.revwalk()?;
        walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
        for tip in tips {
            walk.push(*tip)?;
        }
        let ids = walk.collect::<Result<Vec<Oid>, _>>()?;
        // In flachen Klonen fehlen Eltern. Eine Linie dorthin endete nie.
        let known: HashSet<Oid> = ids.iter().copied().collect();
        let mut lanes = Lanes::default();
        let mut lines = Vec::with_capacity(ids.len());
        for id in ids {
            let commit = self.inner.find_commit(id)?;
            let parents: Vec<Oid> = commit.parent_ids().filter(|p| known.contains(p)).collect();
            let (lane, edges) = lanes.next(id, &parents);
            lines.push(Line {
                id,
                lane,
                merge: commit.parent_count() > 1,
                edges,
            });
        }
        Ok((lines, lanes.widest.min(MAX_LANES)))
    }
}

/// Spuren nebeneinander. Jede wartet auf genau einen Commit.
#[derive(Default)]
struct Lanes {
    waiting: Vec<Option<Oid>>,
    widest: usize,
}

impl Lanes {
    fn place(&mut self, id: Oid) -> usize {
        let place = self
            .waiting
            .iter()
            .position(|w| *w == Some(id))
            .or_else(|| self.waiting.iter().position(Option::is_none))
            .unwrap_or(self.waiting.len());
        if place == self.waiting.len() {
            self.waiting.push(None);
            self.widest = self.widest.max(place + 1);
        }
        place
    }

    /// Setzt den nächsten Commit in seine Spur und führt die Linien weiter.
    fn next(&mut self, id: Oid, parents: &[Oid]) -> (u8, Box<[Edge]>) {
        let lane = self.place(id);
        self.waiting[lane] = None;
        let mut edges: Vec<Edge> = Vec::new();
        for (i, _) in self.waiting.iter().enumerate().filter(|(_, w)| w.is_some()) {
            push(&mut edges, i, i, i);
        }
        for (n, parent) in parents.iter().enumerate() {
            let known = self.waiting.iter().position(|w| *w == Some(*parent));
            let to = match known {
                Some(to) => to,
                // Der erste Vorgänger setzt die eigene Spur fort.
                None if n == 0 => lane,
                None => {
                    // Die eigene Spur gehört dem ersten Vorgänger, auch wenn er
                    // schon woanders erwartet wird: Sonst kreuzen sich Linien.
                    let free =
                        (0..self.waiting.len()).find(|i| *i != lane && self.waiting[*i].is_none());
                    free.unwrap_or_else(|| {
                        self.waiting.push(None);
                        self.widest = self.widest.max(self.waiting.len());
                        self.waiting.len() - 1
                    })
                }
            };
            self.waiting[to] = Some(*parent);
            push(&mut edges, lane, to, if n == 0 { lane } else { to });
        }
        while self.waiting.last().is_some_and(Option::is_none) {
            self.waiting.pop();
        }
        (clamp(lane), edges.into())
    }
}

fn clamp(lane: usize) -> u8 {
    lane.min(MAX_LANES) as u8
}

/// Was ganz außerhalb des gezeichneten Bereichs liegt, fällt weg.
fn push(edges: &mut Vec<Edge>, from: usize, to: usize, color: usize) {
    if from < MAX_LANES || to < MAX_LANES {
        edges.push(Edge {
            from: clamp(from),
            to: clamp(to),
            color: clamp(color),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> Oid {
        Oid::from_bytes(&[n; 20]).unwrap()
    }

    fn drawn(rows: &[(u8, &[u8])]) -> Vec<(u8, Vec<(u8, u8)>)> {
        let mut lanes = Lanes::default();
        rows.iter()
            .map(|(commit, parents)| {
                let parents: Vec<Oid> = parents.iter().map(|p| id(*p)).collect();
                let (lane, edges) = lanes.next(id(*commit), &parents);
                (lane, edges.iter().map(|e| (e.from, e.to)).collect())
            })
            .collect()
    }

    #[test]
    fn gerader_verlauf_bleibt_in_einer_spur() {
        assert_eq!(
            drawn(&[(3, &[2]), (2, &[1]), (1, &[])]),
            [(0, vec![(0, 0)]), (0, vec![(0, 0)]), (0, vec![])]
        );
    }

    #[test]
    fn zusammenfuehrung_oeffnet_und_schliesst_eine_spur() {
        // 4 führt 2 und 3 zusammen, beide stammen von 1.
        assert_eq!(
            drawn(&[(4, &[2, 3]), (3, &[1]), (2, &[1]), (1, &[])]),
            [
                (0, vec![(0, 0), (0, 1)]),
                (1, vec![(0, 0), (1, 1)]),
                (0, vec![(1, 1), (0, 1)]),
                (1, vec![]),
            ]
        );
    }

    #[test]
    fn sehr_viele_spuren_bleiben_am_rand() {
        let mut lanes = Lanes::default();
        for n in 1..=40 {
            let (lane, edges) = lanes.next(id(n), &[id(n + 100)]);
            assert!(usize::from(lane) <= MAX_LANES);
            assert!(edges.len() <= MAX_LANES);
        }
        assert_eq!(lanes.widest, 40);
    }
}
