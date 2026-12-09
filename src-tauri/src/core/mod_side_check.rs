//! Read-only side review. A catalog project flag is not a per-version guarantee.
use super::catalog::{fetch_modrinth_versions_by_hashes, load_content_meta, read_fabric_id_and_deps};
use super::fs_ops::sha1_file;
use super::mod_metadata::read_mod_json;
use serde::Serialize;
use serde_json::Value;
use std::{collections::{HashMap, HashSet}, fs, io::Read, path::Path};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SideReport {
    pub file: String,
    pub sha1: Option<String>,
    pub side: String,
    pub reason: String,
    pub warnings: Vec<String>,
}

fn jar_evidence(path: &Path) -> Option<(&'static str, &'static str)> {
    let mut jar = zip::ZipArchive::new(fs::File::open(path).ok()?).ok()?;
    for (name, pointer) in [("fabric.mod.json", "/environment"), ("quilt.mod.json", "/minecraft/environment")] {
        if let Ok(v) = read_mod_json(&mut jar, name) {
            match v.pointer(pointer).and_then(Value::as_str) {
                Some("client") => return Some(("client", "JAR: environment=client")),
                Some("server") => return Some(("server", "JAR: environment=server")),
                Some("*") => return Some(("both", "JAR: environment=*")),
                _ => {}
            }
        }
    }
    for name in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        if let Ok(entry) = jar.by_name(name) {
            if entry.size() > 1024 * 1024 { continue; }
            let mut text = String::new();
            if entry.take(1024 * 1024 + 1).read_to_string(&mut text).is_ok() {
                if let Ok(doc) = text.parse::<toml::Value>() {
                    match doc.get("clientSideOnly").and_then(toml::Value::as_bool) {
                        Some(true) => return Some(("client", "JAR: clientSideOnly=true")),
                        // false is not a declaration that the mod works on a server.
                        _ => {}
                    }
                }
            }
        }
    }
    None
}

// Only mandatory Forge dependencies applicable to a dedicated server are relevant here.
fn forge_ids_and_deps(path: &Path) -> Option<(Vec<String>, Vec<String>)> {
    let mut jar = zip::ZipArchive::new(fs::File::open(path).ok()?).ok()?;
    for name in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        if let Ok(entry) = jar.by_name(name) {
            if entry.size() > 1024 * 1024 { continue; }
            let mut text = String::new();
            if entry.take(1024 * 1024 + 1).read_to_string(&mut text).is_err() { continue; }
            let Ok(doc) = text.parse::<toml::Value>() else { continue };
            let ids = doc.get("mods").and_then(toml::Value::as_array).into_iter().flatten()
                .filter_map(|m| m.get("modId").and_then(toml::Value::as_str).map(str::to_owned)).collect();
            let mut deps = Vec::new();
            if let Some(groups) = doc.get("dependencies").and_then(toml::Value::as_table) {
                for entries in groups.values().filter_map(toml::Value::as_array) {
                    for d in entries {
                        let required = d.get("mandatory").and_then(toml::Value::as_bool) == Some(true)
                            || d.get("type").and_then(toml::Value::as_str) == Some("required");
                        let side = d.get("side").and_then(toml::Value::as_str).unwrap_or("BOTH");
                        if required && !side.eq_ignore_ascii_case("CLIENT") {
                            if let Some(id) = d.get("modId").and_then(toml::Value::as_str) { deps.push(id.to_owned()); }
                        }
                    }
                }
            }
            return Some((ids, deps));
        }
    }
    None
}

fn catalog_side(client: Option<&str>, server: Option<&str>) -> Option<&'static str> {
    match (client, server) {
        (_, Some("unsupported")) => Some("client"),
        (Some("unsupported"), Some("required" | "optional")) => Some("server"),
        (Some("required" | "optional"), Some("required")) => Some("both"),
        // optional server support is not client-only and does not guarantee server safety.
        _ => None,
    }
}

pub async fn check(root: &Path) -> Result<(Vec<SideReport>, bool), String> {
    let meta = load_content_meta(root);
    let mut files = Vec::new();
    if let Ok(entries) = fs::read_dir(root.join("mods")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_file() && (name.ends_with(".jar") || name.ends_with(".jar.disabled")) {
                let hash = sha1_file(&entry.path()).ok();
                files.push((name, entry.path(), hash));
            }
        }
    }
    files.sort_by(|a,b| a.0.cmp(&b.0));
    let hashes: Vec<String> = files.iter().filter_map(|(_,_,h)| h.clone()).collect();
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(15))
        .build().map_err(|e| e.to_string())?;
    // Probe explicitly so a network failure is not mistaken for an unmatched hash.
    let online = client.get("https://api.modrinth.com/v2/tag/game_version")
        .timeout(std::time::Duration::from_secs(8)).send().await.map(|r| r.status().is_success()).unwrap_or(false);
    let matches = if online { fetch_modrinth_versions_by_hashes(&client, &hashes).await } else { HashMap::new() };
    let ids: HashSet<String> = matches.values().filter_map(|m| m.project_id.clone()).collect();
    let mut projects = HashMap::new();
    for chunk in ids.into_iter().collect::<Vec<_>>().chunks(100) {
        if let Ok(resp) = client.get("https://api.modrinth.com/v2/projects")
            .query(&[("ids", serde_json::to_string(chunk).unwrap_or_default())])
            .timeout(std::time::Duration::from_secs(10)).send().await {
            if let Ok(list) = resp.json::<Vec<Value>>().await {
                for p in list { if let Some(id) = p["id"].as_str() { projects.insert(id.to_owned(), p.clone()); } }
            }
        }
    }
    let mut reports = Vec::new();
    let mut fabric = Vec::new();
    for (name, path, hash) in &files {
        let record = meta.get(name.strip_suffix(".disabled").unwrap_or(name)).or_else(|| meta.get(name));
        let jar = jar_evidence(path);
        let project = hash.as_ref().and_then(|h| matches.get(h)).and_then(|m| m.project_id.as_ref()).and_then(|id| projects.get(id));
        let remote = project.and_then(|p| catalog_side(p["client_side"].as_str(), p["server_side"].as_str()));
        let saved = record.and_then(|r| catalog_side(r.client_side.as_deref(), r.server_side.as_deref()));
        let override_side = record.and_then(|r| r.side_override.as_deref()).filter(|s| matches!(*s, "client" | "server" | "both"));
        let mut warnings = Vec::new();
        if let (Some((a,_)), Some(b)) = (jar, remote.or(saved)) {
            if a != b { warnings.push("Метаданные JAR и каталога расходятся; проверьте вручную".into()); }
        }
        let (side, reason) = if let Some(s) = override_side { (s, "Выбрано пользователем") }
            else if !warnings.is_empty() { ("unknown", "Противоречивые данные") }
            else if let Some((s, why)) = jar { (s, why) }
            else if let Some(s) = remote { (s, "Modrinth: проект найден по SHA-1; метка проекта может не подходить версии") }
            else if let Some(s) = saved { (s, "Сохранённые метаданные каталога; проверьте версию") }
            else { ("unknown", "Недостаточно данных; optional не означает клиентский мод") };
        fabric.push(read_fabric_id_and_deps(path).or_else(|| forge_ids_and_deps(path)));
        reports.push(SideReport { file: name.clone(), sha1: hash.clone(), side: side.into(), reason: reason.into(), warnings });
    }
    let client_ids: HashSet<String> = reports.iter().zip(&fabric).filter(|(r,_)| r.side == "client" && !r.file.ends_with(".disabled"))
        .flat_map(|(_, info)| info.as_ref().into_iter().flat_map(|(ids,_)| ids.iter().cloned())).collect();
    for (report, info) in reports.iter_mut().zip(&fabric) {
        if let Some((_, deps)) = info {
            let conflicts: Vec<_> = deps.iter().filter(|d| client_ids.contains(*d)).cloned().collect();
            if !conflicts.is_empty() { report.warnings.push(format!("Обязательные зависимости отмечены клиентскими: {}. Проверьте перед синхронизацией", conflicts.join(", "))); }
        }
    }
    Ok((reports, online))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn optional_is_not_client_only() {
        assert_eq!(catalog_side(Some("required"), Some("optional")), None);
        assert_eq!(catalog_side(Some("required"), Some("unsupported")), Some("client"));
        assert_eq!(catalog_side(Some("unsupported"), Some("required")), Some("server"));
    }
}
