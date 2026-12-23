//! Nachgebaute Paketverzeichnisse und Schwachstellen-Datenbank. Antwortet nach
//! Adresse, auch bei gleichzeitigen Anfragen.

use std::collections::BTreeMap;
use std::sync::Mutex;

use chrono::{DateTime, Duration, SecondsFormat, TimeZone, Utc};
use devwerft_core::forge::{ForgeError, HttpClient, HttpRequest, HttpResponse, Method};
use serde_json::{Value, json};

pub fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 23, 12, 0, 0).unwrap()
}

pub struct Hole {
    id: String,
    package: String,
    versions: Vec<String>,
    fixed: Option<String>,
}

#[derive(Default)]
pub struct Registry {
    /// Ökosystem und Name → Version und Alter in Stunden.
    pub packages: BTreeMap<(String, String), Vec<(String, i64)>>,
    pub holes: Vec<Hole>,
    pub offline: bool,
    pub requests: Mutex<Vec<String>>,
}

#[allow(dead_code)] // Nicht jede Testdatei braucht alles.
impl Registry {
    pub fn package(mut self, ecosystem: &str, name: &str, versions: &[(&str, i64)]) -> Self {
        self.packages.insert(
            (ecosystem.into(), name.into()),
            versions.iter().map(|(v, h)| (v.to_string(), *h)).collect(),
        );
        self
    }

    /// Lücke in `versions`, behoben mit `fixed`.
    pub fn hole(mut self, id: &str, package: &str, versions: &[&str], fixed: Option<&str>) -> Self {
        self.holes.push(Hole {
            id: id.into(),
            package: package.into(),
            versions: versions.iter().map(|v| v.to_string()).collect(),
            fixed: fixed.map(Into::into),
        });
        self
    }

    fn get(&self, ecosystem: &str, name: &str) -> Option<&Vec<(String, i64)>> {
        self.packages.get(&(ecosystem.into(), name.into()))
    }

    fn osv(&self, body: &str) -> Value {
        let body: Value = serde_json::from_str(body).unwrap();
        let results: Vec<Value> = body["queries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| {
                let vulns: Vec<Value> = self
                    .holes
                    .iter()
                    .filter(|h| q["package"]["name"] == h.package.as_str())
                    .filter(|h| h.versions.iter().any(|v| q["version"] == v.as_str()))
                    .map(|h| json!({"id": h.id}))
                    .collect();
                json!({ "vulns": vulns })
            })
            .collect();
        json!({ "results": results })
    }

    fn answer(&self, request: &HttpRequest) -> Option<String> {
        let at = |hours: &i64| {
            (now() - Duration::hours(*hours)).to_rfc3339_opts(SecondsFormat::Millis, true)
        };
        let url = request.url.as_str();
        if url.ends_with("/querybatch") {
            assert_eq!(request.method, Method::Post);
            return Some(self.osv(request.body.as_deref().unwrap()).to_string());
        }
        if let Some(id) = url.strip_prefix("https://api.osv.dev/v1/vulns/") {
            let hole = self.holes.iter().find(|h| h.id == id)?;
            let events = match &hole.fixed {
                Some(fixed) => json!([{"introduced": "0"}, {"fixed": fixed}]),
                None => json!([{"introduced": "0"}]),
            };
            return Some(
                json!({"id": id, "affected": [
                    {"package": {"name": hole.package}, "ranges": [{"events": events}]}
                ]})
                .to_string(),
            );
        }
        if let Some(name) = url.strip_prefix("https://registry.npmjs.org/") {
            let list = self.get("npm", &name.replace("%2f", "/"))?;
            let versions: BTreeMap<_, _> = list.iter().map(|(v, _)| (v, json!({}))).collect();
            let short = request
                .headers
                .iter()
                .any(|(k, v)| k == "Accept" && v.contains("install-v1"));
            let newest = list.iter().map(|(_, h)| h).min()?;
            return Some(if short {
                json!({"modified": at(newest), "versions": versions}).to_string()
            } else {
                let mut time: BTreeMap<_, _> = list
                    .iter()
                    .map(|(v, h)| (v.clone(), json!(at(h))))
                    .collect();
                time.insert("created".into(), json!(at(newest)));
                json!({"time": time, "versions": versions}).to_string()
            });
        }
        if let Some(path) = url.strip_prefix("https://index.crates.io/") {
            let name = path.rsplit('/').next()?;
            let lines: Vec<String> = self
                .get("crates.io", name)?
                .iter()
                .map(|(v, h)| json!({"name": name, "vers": v, "pubtime": at(h)}).to_string())
                .collect();
            return Some(lines.join("\n") + "\n");
        }
        if let Some(rest) = url.strip_prefix("https://pypi.org/pypi/") {
            let list = self.get("PyPI", rest.strip_suffix("/json")?)?;
            let releases: BTreeMap<_, _> = list
                .iter()
                .map(|(v, h)| (v, json!([{"upload_time_iso_8601": at(h), "yanked": false}])))
                .collect();
            return Some(json!({ "releases": releases }).to_string());
        }
        if let Some(rest) = url.strip_prefix("https://proxy.golang.org/") {
            let (name, file) = rest.split_once("/@v/")?;
            let list = self.get("Go", name)?;
            if file == "list" {
                return Some(list.iter().map(|(v, _)| format!("v{v}\n")).collect());
            }
            let version = file.strip_prefix('v')?.strip_suffix(".info")?;
            let (_, hours) = list.iter().find(|(v, _)| v == version)?;
            return Some(json!({"Version": version, "Time": at(hours)}).to_string());
        }
        if let Some(rest) = url.strip_prefix("https://repo.packagist.org/p2/") {
            let name = rest.strip_suffix(".json")?;
            let list: Vec<Value> = self
                .get("Packagist", name)?
                .iter()
                .map(|(v, h)| json!({"version": format!("v{v}"), "time": at(h)}))
                .collect();
            return Some(json!({"packages": {name: list}}).to_string());
        }
        if let Some(rest) = url.strip_prefix("https://rubygems.org/api/v1/versions/") {
            let list: Vec<Value> = self
                .get("RubyGems", rest.strip_suffix(".json")?)?
                .iter()
                .map(|(v, h)| json!({"number": v, "created_at": at(h)}))
                .collect();
            return Some(json!(list).to_string());
        }
        panic!("unerwartete Adresse {url}");
    }
}

impl HttpClient for Registry {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        self.requests.lock().unwrap().push(request.url.clone());
        if self.offline {
            return Err(ForgeError::Network("offline".into()));
        }
        Ok(match self.answer(&request) {
            Some(body) => HttpResponse { status: 200, body },
            None => HttpResponse {
                status: 404,
                body: "nicht gefunden".into(),
            },
        })
    }
}
