use super::{catalog_client, check_cf_status, require_cf_key, CURSEFORGE_API_BASE, MR_BASE};
use crate::models::CatalogProvider;
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackRef {
    pub project_id: String,
    pub version_id: Option<String>,
}

/// Resolve a browser drop through the official API, not by downloading the
/// dropped URL. Never send a CurseForge key to a user-selected host or redirect.
pub async fn resolve(
    provider: CatalogProvider,
    project: &str,
    version: Option<&str>,
    by_id: bool,
    key: &str,
) -> Result<PackRef, String> {
    if !safe_segment(project) || version.is_some_and(|v| !safe_segment(v)) {
        return Err("Некорректный адрес сборки".into());
    }
    let client = catalog_client()?;
    let network = |e: reqwest::Error| format!("{provider:?}: {e}");
    match provider {
        CatalogProvider::Modrinth => {
            let pack: Value = client
                .get(mr_endpoint(&["project", project])?)
                .send()
                .await
                .map_err(network)?
                .error_for_status()
                .map_err(network)?
                .json()
                .await
                .map_err(network)?;
            let id = mr_pack_id(&pack)?;
            let version_id = if let Some(want) = version {
                let endpoint = mr_endpoint(&["project", id, "version", want])?;
                let file: Value = client
                    .get(endpoint)
                    .send()
                    .await
                    .map_err(network)?
                    .error_for_status()
                    .map_err(network)?
                    .json()
                    .await
                    .map_err(network)?;
                Some(mr_version_id(&file, id)?.into())
            } else {
                None
            };
            Ok(PackRef {
                project_id: id.into(),
                version_id,
            })
        }
        CatalogProvider::CurseForge => {
            let key = require_cf_key(key)?;
            let request = if by_id {
                let id = cf_id(project)?;
                client.get(format!("{CURSEFORGE_API_BASE}/mods/{id}"))
            } else {
                client.get(format!("{CURSEFORGE_API_BASE}/mods/search")).query(&[
                    ("gameId", "432"),
                    ("classId", "4471"),
                    ("slug", project),
                ])
            };
            let raw = request.header("x-api-key", key).send().await.map_err(network)?;
            let body: Value = check_cf_status(raw, "modpack")?.json().await.map_err(network)?;
            let id = cf_pack_id(&body, project, by_id)?;
            Ok(PackRef {
                project_id: id.to_string(),
                version_id: version.map(cf_id).transpose()?.map(|id| id.to_string()),
            })
        }
    }
}

fn mr_id(value: &Value) -> Result<&str, String> {
    value
        .as_str()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
        .ok_or_else(|| "Нет корректного ID Modrinth".into())
}

fn mr_pack_id(project: &Value) -> Result<&str, String> {
    if project["project_type"] != "modpack" {
        return Err("По ссылке Modrinth находится не сборка".into());
    }
    mr_id(&project["id"])
}

fn mr_version_id<'a>(file: &'a Value, project: &str) -> Result<&'a str, String> {
    if file["project_id"].as_str() != Some(project) {
        return Err("Версия не принадлежит указанной сборке".into());
    }
    mr_id(&file["id"])
}

fn cf_id(s: &str) -> Result<u32, String> {
    s.parse::<u32>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| "Некорректный ID CurseForge".into())
}

fn safe_segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s != "."
        && s != ".."
        && !s.chars().any(|c| c.is_control() || matches!(c, '/' | '\\'))
}

fn mr_endpoint(segments: &[&str]) -> Result<reqwest::Url, String> {
    let mut url = reqwest::Url::parse(MR_BASE).map_err(|e| e.to_string())?;
    url.path_segments_mut()
        .map_err(|_| "Некорректный адрес API")?
        .extend(segments.iter().copied());
    Ok(url)
}

fn cf_pack_id(body: &Value, project: &str, by_id: bool) -> Result<u64, String> {
    let pack = if by_id {
        &body["data"]
    } else {
        body["data"]
            .as_array()
            .and_then(|a| a.iter().find(|p| p["slug"].as_str() == Some(project)))
            .ok_or("Сборка CurseForge не найдена")?
    };
    if pack["gameId"].as_u64() != Some(432) || pack["classId"].as_u64() != Some(4471) {
        return Err("По ссылке CurseForge находится не сборка Minecraft".into());
    }
    let id = pack["id"].as_u64().ok_or("Нет ID сборки CurseForge")?;
    if by_id && u64::from(cf_id(project)?) != id {
        return Err("CurseForge вернул другой проект".into());
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn dropped_modrinth_link_must_resolve_to_a_pack_and_its_own_version() {
        assert!(mr_pack_id(&json!({"id":"Abc1", "project_type":"mod"})).is_err());
        assert_eq!(
            mr_pack_id(&json!({"id":"Abc1", "project_type":"modpack"})).unwrap(),
            "Abc1"
        );
        assert!(mr_version_id(&json!({"id":"Ver2", "project_id":"Other"}), "Abc1").is_err());
        assert_eq!(
            mr_version_id(&json!({"id":"Ver2", "project_id":"Abc1"}), "Abc1").unwrap(),
            "Ver2"
        );
    }
    #[test]
    fn dropped_curseforge_slug_matches_the_exact_minecraft_modpack() {
        let pack = json!({"id": 42, "slug": "my-pack", "classId": 4471, "gameId": 432});
        let other = json!({"id": 41, "slug": "my-pack-extra", "classId": 4471, "gameId": 432});
        assert_eq!(
            cf_pack_id(&json!({"data": [other, pack]}), "my-pack", false).unwrap(),
            42
        );
        assert!(cf_pack_id(&json!({"data": pack}), "43", true).is_err());
        assert!(cf_pack_id(
            &json!({"data": [{"id":42,"slug":"my-pack","classId":6,"gameId":432}]}),
            "my-pack",
            false
        )
        .is_err());
    }
}
