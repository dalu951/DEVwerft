//! Listen Seite für Seite laden, bis alles da oder die Obergrenze erreicht ist.
//! Jeder Dienst blättert anders, das Einsammeln ist überall gleich.

use std::collections::HashSet;
use std::hash::Hash;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::error::ForgeError;
use super::http::{HttpClient, HttpResponse};
use super::rest::Rest;
use super::types::Listing;

/// So viele Einträge lädt eine Liste, wenn niemand mehr verlangt.
pub const LIST_LIMIT: usize = 1_000;
/// Mehr lädt die App auch auf Wunsch nicht.
pub const MAX_LIST_LIMIT: usize = 10_000;

/// Ruft `fetch` auf, bis es keine nächste Seite nennt. Verschiebt sich die Liste
/// beim Blättern, kommen Einträge doppelt an; `key` sortiert sie aus.
fn collect<T, K: Hash + Eq, C>(
    limit: usize,
    key: impl Fn(&T) -> K,
    first: C,
    mut fetch: impl FnMut(C) -> Result<(Vec<T>, Option<C>), ForgeError>,
) -> Result<Listing<T>, ForgeError> {
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    let mut cursor = first;
    loop {
        let (page, next) = fetch(cursor)?;
        let before = items.len();
        items.extend(page.into_iter().filter(|item| seen.insert(key(item))));
        let Some(next) = next else {
            let truncated = items.len() > limit;
            items.truncate(limit);
            return Ok(Listing { items, truncated });
        };
        // Ohne neue Einträge käme der Dienst nie ans Ende.
        if items.len() >= limit || items.len() == before {
            items.truncate(limit);
            return Ok(Listing {
                items,
                truncated: true,
            });
        }
        cursor = next;
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ValuesPage<T> {
    #[serde(default = "Vec::new")]
    values: Vec<T>,
    /// Bitbucket Cloud: vollständige Adresse der nächsten Seite.
    #[serde(default)]
    next: Option<String>,
    /// Bitbucket Data Center.
    #[serde(default)]
    is_last_page: Option<bool>,
    #[serde(default)]
    next_page_start: Option<u64>,
}

#[derive(Deserialize)]
struct ValueList<T> {
    #[serde(default = "Vec::new")]
    value: Vec<T>,
}

impl<H: HttpClient> Rest<'_, H> {
    /// GitHub, Gitea und GitLab: `page=2`, `page=3` … Der `Link`-Header sagt, ob
    /// noch etwas kommt. `path` enthält schon die Seitengröße `size`. `field` nennt
    /// das Feld mit der Liste, leer steht für eine Liste ohne Umschlag.
    pub(crate) fn numbered<T: DeserializeOwned, K: Hash + Eq>(
        &self,
        path: &str,
        size: usize,
        field: &str,
        limit: usize,
        key: impl Fn(&T) -> K,
    ) -> Result<Listing<T>, ForgeError> {
        collect(limit, key, 1u32, |page| {
            let url = if page == 1 {
                path.to_string()
            } else {
                format!("{path}&page={page}")
            };
            let (mut body, response): (Value, _) = self.get_page(&url)?;
            let list = if field.is_empty() {
                body
            } else {
                // Kein Zugriff per Index: Eine unerwartete Antwort ist ein Fehler, kein Absturz.
                match body.as_object_mut() {
                    Some(object) => object.remove(field).unwrap_or(Value::Null),
                    None => {
                        return Err(ForgeError::InvalidResponse(format!(
                            "Feld „{field}“ fehlt in der Antwort"
                        )));
                    }
                }
            };
            let items: Vec<T> = match list {
                Value::Null => Vec::new(),
                list => serde_json::from_value(list)
                    .map_err(|e| ForgeError::InvalidResponse(e.to_string()))?,
            };
            let more = has_next(&response).unwrap_or(items.len() >= size);
            Ok((items, more.then_some(page + 1)))
        })
    }

    /// Bitbucket Cloud nennt die Adresse der nächsten Seite in der Antwort.
    pub(crate) fn linked<T: DeserializeOwned, K: Hash + Eq>(
        &self,
        path: &str,
        limit: usize,
        key: impl Fn(&T) -> K,
    ) -> Result<Listing<T>, ForgeError> {
        collect(limit, key, path.to_string(), |path| {
            let page: ValuesPage<T> = self.get(&path)?;
            let next = page.next.map(|url| self.own_path(&url)).transpose()?;
            Ok((page.values, next))
        })
    }

    /// Bitbucket Data Center nennt den Anfang der nächsten Seite.
    pub(crate) fn started<T: DeserializeOwned, K: Hash + Eq>(
        &self,
        path: &str,
        limit: usize,
        key: impl Fn(&T) -> K,
    ) -> Result<Listing<T>, ForgeError> {
        collect(limit, key, 0u64, |start| {
            let url = if start == 0 {
                path.to_string()
            } else {
                format!("{path}&start={start}")
            };
            let page: ValuesPage<T> = self.get(&url)?;
            let next = page
                .next_page_start
                .filter(|_| page.is_last_page == Some(false));
            Ok((page.values, next))
        })
    }

    /// Azure DevOps überspringt mit `$skip`, was schon da ist.
    pub(crate) fn skipped<T: DeserializeOwned, K: Hash + Eq>(
        &self,
        path: &str,
        size: usize,
        limit: usize,
        key: impl Fn(&T) -> K,
    ) -> Result<Listing<T>, ForgeError> {
        collect(limit, key, 0usize, |skip| {
            let url = if skip == 0 {
                path.to_string()
            } else {
                format!("{path}&$skip={skip}")
            };
            let page: ValueList<T> = self.get(&url)?;
            let next = (page.value.len() >= size).then_some(skip + size);
            Ok((page.value, next))
        })
    }
}

/// `None`, wenn der Dienst keinen `Link`-Header schickt. Seine Adressen werden
/// nicht benutzt, damit das Token nie an einen fremden Host geht.
fn has_next(response: &HttpResponse) -> Option<bool> {
    let link = response.header("link")?;
    Some(link.split(',').any(|part| {
        part.split(';')
            .skip(1)
            .any(|p| matches!(p.trim(), "rel=\"next\"" | "rel=next"))
    }))
}
