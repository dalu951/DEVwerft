//! Netlify im eigenen Konto des Nutzers. Es werden nur Dateien übertragen, die
//! Netlify noch nicht kennt.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use super::draft::Draft;
use super::host::{Before, Host, PublishError};
use super::model::{Publication, Target};
use super::prepare::Site;
use crate::forge::limits::limited;
use crate::forge::{ForgeError, HttpClient, HttpRequest, HttpResponse, Method};

const API: &str = "https://api.netlify.com/api/v1";
const UPLOAD_TRIES: usize = 3;
const POLLS: usize = 150;
/// So viele Ausweichnamen werden versucht, wenn die Adresse vergeben ist.
const NAME_TRIES: usize = 4;

pub struct Netlify<'a, H: HttpClient> {
    http: &'a H,
    token: &'a str,
    api: String,
    pause: Duration,
}

#[derive(Deserialize)]
struct RemoteSite {
    id: String,
    name: String,
    #[serde(default)]
    ssl_url: Option<String>,
    #[serde(default)]
    url: Option<String>,
    /// Was gerade online ist.
    #[serde(default)]
    published_deploy: Option<Deploy>,
}

#[derive(Deserialize)]
struct Deploy {
    id: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    required: Option<Vec<String>>,
    #[serde(default)]
    error_message: Option<String>,
    /// Eigene Adresse dieser Fassung.
    #[serde(default)]
    deploy_ssl_url: Option<String>,
}

fn parse<T: serde::de::DeserializeOwned>(response: &HttpResponse) -> Result<T, PublishError> {
    serde_json::from_str(&response.body)
        .map_err(|e| ForgeError::InvalidResponse(e.to_string()).into())
}

fn message(response: &HttpResponse) -> String {
    let json: serde_json::Value = serde_json::from_str(&response.body).unwrap_or_default();
    match (&json["message"], &json["errors"]) {
        (serde_json::Value::String(text), _) => text.clone(),
        (_, errors) if !errors.is_null() => errors.to_string(),
        _ => format!("Fehler {}", response.status),
    }
}

/// Maskiert alles außer unverfänglichen Zeichen, Schrägstriche bleiben.
fn encode_path(path: &str) -> String {
    path.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Ein kurzer Zusatz, der von Versuch zu Versuch wechselt.
fn suffix(attempt: usize) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    format!("{:05x}", (nanos / 1000 + attempt as u128) % 0x10_0000)
}

impl<'a, H: HttpClient> Netlify<'a, H> {
    pub fn new(http: &'a H, token: &'a str) -> Self {
        Self {
            http,
            token,
            api: API.into(),
            pause: Duration::from_secs(2),
        }
    }

    /// Andere Wartezeit zwischen den Nachfragen, für Tests.
    pub fn with_pause(mut self, pause: Duration) -> Self {
        self.pause = pause;
        self
    }

    /// Anderer Dienst mit derselben Schnittstelle, für Tests.
    pub fn with_api(mut self, api: &str) -> Self {
        self.api = api.trim_end_matches('/').to_string();
        self
    }

    /// Prüft den Zugang und nennt das Konto dahinter.
    pub fn account(&self) -> Result<String, PublishError> {
        #[derive(Deserialize)]
        struct User {
            #[serde(default)]
            email: Option<String>,
            #[serde(default)]
            full_name: Option<String>,
        }
        let user: User = parse(&self.call(Method::Get, "/user", None)?)?;
        Ok(user
            .email
            .or(user.full_name)
            .unwrap_or_else(|| "Netlify".into()))
    }

    fn request(&self, method: Method, path: &str, content: &str) -> HttpRequest {
        HttpRequest {
            method,
            url: format!("{}{path}", self.api),
            headers: vec![
                ("Authorization".into(), format!("Bearer {}", self.token)),
                ("User-Agent".into(), "DEVwerft".into()),
                ("Content-Type".into(), content.into()),
            ],
            body: None,
        }
    }

    fn checked(response: HttpResponse) -> Result<HttpResponse, PublishError> {
        match response.status {
            200..=299 => Ok(response),
            401 => Err(PublishError::NetlifyAccess),
            404 => Err(PublishError::NetlifyGone),
            429 => Err(ForgeError::RateLimited {
                until: limited(&response, chrono::Utc::now().timestamp()).and_then(|l| l.until),
            }
            .into()),
            _ => Err(PublishError::Netlify(message(&response))),
        }
    }

    fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<HttpResponse, PublishError> {
        let mut request = self.request(method, path, "application/json");
        request.body = body.map(|b| b.to_string());
        Self::checked(self.http.send(request)?)
    }

    /// Legt die Seite an. Ist der Name vergeben, bekommt er einen Zusatz.
    fn create(&self, name: &str) -> Result<RemoteSite, PublishError> {
        let mut wanted = name.to_string();
        for attempt in 0..NAME_TRIES {
            let mut request = self.request(Method::Post, "/sites", "application/json");
            request.body = Some(json!({ "name": wanted }).to_string());
            let response = self.http.send(request)?;
            if response.status == 422 && attempt + 1 < NAME_TRIES {
                wanted = format!("{name}-{}", suffix(attempt));
                continue;
            }
            return parse(&Self::checked(response)?);
        }
        unreachable!("der letzte Versuch kehrt immer zurück")
    }

    fn put_file(&self, deploy: &str, path: &str, content: &[u8]) -> Result<(), PublishError> {
        let target = format!("/deploys/{deploy}/files/{}", encode_path(path));
        for last in (0..UPLOAD_TRIES).map(|n| n + 1 == UPLOAD_TRIES) {
            let request = self.request(Method::Put, &target, "application/octet-stream");
            match self.http.upload(request, content) {
                Ok(response) if last || response.status < 500 => {
                    return Self::checked(response).map(|_| ());
                }
                Err(err) if last => return Err(err.into()),
                _ => std::thread::sleep(self.pause),
            }
        }
        unreachable!("der letzte Versuch kehrt immer zurück")
    }

    /// Die Seite bei Netlify. Beim ersten Mal entsteht sie dabei.
    fn place(
        &self,
        publication: &mut Publication,
        saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<String, PublishError> {
        let Target::Netlify { name, site_id } = &mut publication.target else {
            return Err(PublishError::Local("Falsches Ziel.".into()));
        };
        if let Some(id) = site_id {
            return Ok(id.clone());
        }
        let made = self.create(name)?;
        *name = made.name;
        *site_id = Some(made.id.clone());
        publication.url = made.ssl_url.or(made.url);
        // Sonst entstünde nach einem Abbruch beim nächsten Mal eine zweite Seite.
        saved(publication)?;
        Ok(made.id)
    }

    /// Meldet eine Fassung an. Ein Entwurf ersetzt nicht, was online ist.
    fn announce(&self, id: &str, site: &Site, draft: bool) -> Result<Deploy, PublishError> {
        let digest: BTreeMap<String, &str> = site
            .files
            .iter()
            .map(|f| (format!("/{}", f.path), f.sha1.as_str()))
            .collect();
        let mut body = json!({ "files": digest });
        if draft {
            body["draft"] = true.into();
        }
        let path = format!("/sites/{id}/deploys");
        parse(&self.call(Method::Post, &path, Some(body))?)
    }

    /// Überträgt, was Netlify noch nicht kennt, und wartet, bis alles bereit ist.
    fn fill(
        &self,
        deploy: Deploy,
        site: &Site,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<(), PublishError> {
        let required = deploy.required.clone().unwrap_or_default();
        progress(0, required.len());
        for (done, sha1) in required.iter().enumerate() {
            let file =
                site.files.iter().find(|f| &f.sha1 == sha1).ok_or_else(|| {
                    ForgeError::InvalidResponse(format!("unbekannte Datei {sha1}"))
                })?;
            self.put_file(&deploy.id, &file.path, &site.read(&file.path)?)?;
            progress(done + 1, required.len());
        }
        self.wait_until_live(deploy)
    }

    fn wait_until_live(&self, mut deploy: Deploy) -> Result<(), PublishError> {
        for _ in 0..POLLS {
            match deploy.state.as_str() {
                "ready" => return Ok(()),
                "error" | "rejected" => {
                    return Err(PublishError::Netlify(
                        deploy.error_message.unwrap_or_else(|| "Fehler".into()),
                    ));
                }
                _ => {}
            }
            std::thread::sleep(self.pause);
            deploy = parse(&self.call(Method::Get, &format!("/deploys/{}", deploy.id), None)?)?;
        }
        Err(PublishError::Netlify(
            "Netlify braucht ungewöhnlich lange. Sieh in ein paar Minuten noch einmal nach.".into(),
        ))
    }
}

impl<H: HttpClient> Host for Netlify<'_, H> {
    /// Jede Seite hat bei Netlify ihren eigenen Platz.
    fn conflicts(&self, _: &Site, _: &Publication) -> Result<Vec<String>, PublishError> {
        Ok(Vec::new())
    }

    /// Der gewünschte Name kann vergeben sein, sicher ist die Adresse erst, wenn es
    /// die Seite gibt.
    fn address(
        &self,
        publication: &mut Publication,
        saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<Option<String>, PublishError> {
        self.place(publication, saved)?;
        Ok(publication.url.clone())
    }

    fn upload(
        &self,
        site: &Site,
        publication: &mut Publication,
        _replace: bool,
        progress: &mut dyn FnMut(usize, usize),
        saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError> {
        let id = self.place(publication, saved)?;
        if !publication.online && !publication.releases.is_empty() {
            self.call(Method::Put, &format!("/sites/{id}/enable"), None)?;
        }
        let deploy = self.announce(&id, site, false)?;
        self.fill(deploy, site, progress)
    }

    /// Netlify hebt jede Fassung auf. Zurückholen kostet kein Guthaben.
    fn before(&self, _: &Site, publication: &Publication) -> Result<Option<Before>, PublishError> {
        let Target::Netlify {
            site_id: Some(id), ..
        } = &publication.target
        else {
            return Ok(None);
        };
        let site: RemoteSite = parse(&self.call(Method::Get, &format!("/sites/{id}"), None)?)?;
        Ok(site.published_deploy.map(|d| Before::Deploy(d.id)))
    }

    fn restore(
        &self,
        before: &Before,
        publication: &mut Publication,
        _: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError> {
        let (
            Before::Deploy(deploy),
            Target::Netlify {
                site_id: Some(id), ..
            },
        ) = (before, &publication.target)
        else {
            return Err(PublishError::Local("Falsches Ziel.".into()));
        };
        let path = format!("/sites/{id}/deploys/{deploy}/restore");
        self.call(Method::Post, &path, None).map(drop)
    }

    /// Entwürfe zählen bei Netlify nicht als Veröffentlichung und kosten kein Guthaben.
    fn show(
        &self,
        site: &Site,
        publication: &mut Publication,
        progress: &mut dyn FnMut(usize, usize),
        saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError> {
        let id = self.place(publication, saved)?;
        let deploy = self.announce(&id, site, true)?;
        let url = deploy.deploy_ssl_url.clone();
        let known = url.is_some();
        publication.draft = Some(Draft::new(&site.commit, deploy.id.clone(), url));
        saved(publication)?;
        if !known {
            return Err(ForgeError::InvalidResponse("Adresse des Entwurfs fehlt".into()).into());
        }
        self.fill(deploy, site, progress)
    }

    fn withdraw(&self, draft: &Draft, _: &Publication) -> Result<(), PublishError> {
        match self.call(Method::Delete, &format!("/deploys/{}", draft.place), None) {
            // Nach 30 Tagen räumt Netlify Entwürfe selbst weg.
            Ok(_) | Err(PublishError::NetlifyGone) => Ok(()),
            Err(err) => Err(err),
        }
    }

    fn take_offline(&self, publication: &mut Publication) -> Result<(), PublishError> {
        if let Target::Netlify {
            site_id: Some(id), ..
        } = &publication.target
        {
            self.call(
                Method::Put,
                &format!("/sites/{id}/disable?reason=DEVwerft"),
                None,
            )?;
        }
        publication.online = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pfade_werden_maskiert() {
        assert_eq!(encode_path("bilder/Käse 1.png"), "bilder/K%C3%A4se%201.png");
        assert_eq!(encode_path("100%.html"), "100%25.html");
    }
}
