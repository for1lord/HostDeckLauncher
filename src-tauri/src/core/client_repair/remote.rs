use super::baseline::{sha1, Pin};
use crate::core::catalog::{fetch_modrinth_versions_by_hashes, ModrinthMatch};
use reqwest::{redirect::Policy, Client, Url};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    time::Duration,
};

fn public_https(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
}

// No arbitrary URL from a crash report or config is ever requested. The key
// goes only to the fixed CF API endpoint, in a client which cannot redirect.
fn pack_host(host: &str) -> bool {
    matches!(
        host,
        "cdn.modrinth.com"
            | "cdn-raw.modrinth.com"
            | "github.com"
            | "raw.githubusercontent.com"
            | "gitlab.com"
    )
}
pub(super) fn pack_url(s: &str) -> bool {
    Url::parse(s).is_ok_and(|u| public_https(&u) && u.host_str().is_some_and(pack_host))
}
fn cf_url(s: &str) -> bool {
    Url::parse(s).is_ok_and(|u| {
        public_https(&u) && u.host_str().is_some_and(|h| h.ends_with(".forgecdn.net"))
    })
}

pub(super) fn downloads_client() -> Result<Client, String> {
    Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(120))
        .redirect(Policy::custom(|a| {
            let url = a.url();
            if a.previous().len() < 5
                && public_https(url)
                && url.host_str().is_some_and(|h| {
                    pack_host(h)
                        || matches!(
                            h,
                            "release-assets.githubusercontent.com"
                                | "objects.githubusercontent.com"
                        )
                        || h.ends_with(".forgecdn.net")
                })
            {
                a.follow()
            } else {
                a.error("Недопустимое перенаправление загрузки мода")
            }
        }))
        .build()
        .map_err(|e| e.to_string())
}

#[derive(Default)]
pub(super) struct Sources {
    mr: HashMap<String, ModrinthMatch>,
    cf: HashMap<u32, Vec<Value>>,
    cf_error: Option<String>,
}

impl Sources {
    pub async fn lookup(files: &BTreeMap<String, Pin>, cf_key: &str) -> Result<Self, String> {
        let client = Client::builder()
            .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
            .redirect(Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        let fps: BTreeSet<_> = files.values().filter_map(|p| p.fingerprint).collect();
        let mut sources = Self::default();
        if cf_key.is_empty() {
            sources.cf_error =
                Some("для поиска в CurseForge укажите API-ключ в настройках лаунчера".into());
        } else {
            for chunk in fps.into_iter().collect::<Vec<_>>().chunks(100) {
                let result = async {
                    client
                        .post("https://api.curseforge.com/v1/fingerprints/432")
                        .header("x-api-key", cf_key)
                        .json(&serde_json::json!({ "fingerprints": chunk }))
                        .send()
                        .await?
                        .error_for_status()?
                        .json::<Value>()
                        .await
                }
                .await;
                match result {
                    Ok(v) => sources.add_matches(&v),
                    Err(e) => {
                        sources.cf_error = Some(format!("не удалось проверить CurseForge: {e}"));
                        break;
                    }
                }
            }
        }
        // A legacy pack may have only the CF fingerprint. If CF restricts direct
        // downloads, its exact file can still supply a SHA-1 for an official MR mirror.
        let hashes: BTreeSet<_> = files
            .iter()
            .filter_map(|(n, p)| sources.for_file(n, p).0)
            .collect();
        sources.mr =
            fetch_modrinth_versions_by_hashes(&client, &hashes.into_iter().collect::<Vec<_>>())
                .await;
        Ok(sources)
    }

    fn add_matches(&mut self, data: &Value) {
        for item in data
            .pointer("/data/exactMatches")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let f = &item["file"];
            if let Some(fp) = f["fileFingerprint"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
            {
                self.cf.entry(fp).or_default().push(f.clone());
            }
        }
    }

    /// Only the file with the matching SHA-1, not the primary file of that
    /// version. Murmur2 alone is not a cryptographic identity: also require the
    /// expected filename and an unambiguous official SHA-1 before publication.
    pub fn for_file(&self, name: &str, pin: &Pin) -> (Option<String>, Vec<String>, String) {
        let mut hash = pin.sha1.clone();
        let mut urls = Vec::new();
        let mut why = "в каталоге не найден точный файл или нет связи".to_owned();
        if let Some(fp) = pin.fingerprint {
            if let Some(err) = &self.cf_error {
                why = err.clone();
            }
            for f in self.cf.get(&fp).into_iter().flatten() {
                let Some(h) = f["hashes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|h| h["algo"].as_u64() == Some(1))
                    .and_then(|h| h["value"].as_str())
                    .and_then(sha1)
                else {
                    continue;
                };
                if let Some(want) = &pin.sha1 {
                    if *want != h {
                        continue;
                    }
                } else if f["fileName"].as_str() != Some(name) {
                    continue;
                }
                if hash.as_ref().is_some_and(|old| old != &h) {
                    return (
                        None,
                        Vec::new(),
                        "неоднозначный отпечаток CurseForge".into(),
                    );
                }
                hash = Some(h);
                if let Some(url) = f["downloadUrl"].as_str().filter(|s| cf_url(s)) {
                    urls.push(url.to_owned());
                } else {
                    why = format!(
                        "CurseForge не предоставил прямую загрузку (проект {}, файл {})",
                        f["modId"], f["id"]
                    );
                }
            }
        }
        if let Some(m) = hash.as_ref().and_then(|h| self.mr.get(h)) {
            if m.sha1.as_deref().and_then(sha1) == hash && pack_url(&m.url) {
                urls.insert(0, m.url.clone());
            }
        }
        (hash, urls, why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_official_exact_matches_and_no_synthesized_restricted_url() {
        let h = "a".repeat(40);
        let f = json!({"fileFingerprint":42,"fileName":"lib.jar","id":123,"modId":456,"hashes":[{"algo":1,"value":h}], "downloadUrl":null});
        let mut s = Sources::default();
        s.add_matches(&json!({"data":{"partialMatches":[{"file":f}]}}));
        let p = Pin {
            fingerprint: Some(42),
            ..Pin::default()
        };
        assert!(s.for_file("lib.jar", &p).0.is_none());
        s.add_matches(&json!({"data":{"exactMatches":[{"file":f}]}}));
        assert!(s.for_file("other.jar", &p).0.is_none());
        let (hash, urls, why) = s.for_file("lib.jar", &p);
        assert_eq!(hash.as_deref(), Some(h.as_str()));
        assert!(urls.is_empty());
        assert!(why.contains("123"));
        let other = Pin {
            sha1: Some("b".repeat(40)),
            ..p.clone()
        };
        assert!(s.for_file("lib.jar", &other).1.is_empty());
        let mut allowed = f.clone();
        allowed["downloadUrl"] = json!("https://edge.forgecdn.net/files/1/2/lib.jar");
        s.add_matches(&json!({"data":{"exactMatches":[{"file":allowed}]}}));
        assert_eq!(
            s.for_file("lib.jar", &p).1,
            ["https://edge.forgecdn.net/files/1/2/lib.jar"]
        );
        assert!(s.for_file("lib.jar", &other).1.is_empty());
        let mut another = f;
        another["hashes"][0]["value"] = json!("b".repeat(40));
        s.add_matches(&json!({"data":{"exactMatches":[{"file":another}]}}));
        assert!(s.for_file("lib.jar", &p).0.is_none());
    }
    #[test]
    fn only_https_provider_or_pack_mirrors() {
        assert!(pack_url(
            "https://cdn.modrinth.com/data/abc/versions/1/mod.jar"
        ));
        for s in [
            "file:///tmp/mod.jar",
            "https://user@github.com/a/b",
            "http://github.com/a",
            "https://cdn.modrinth.com.example/a",
            "https://localhost/a",
        ] {
            assert!(!pack_url(s));
        }
    }
}
