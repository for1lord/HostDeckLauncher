use crate::core::dirs::AppDirs;
use crate::core::fs_ops::sha1_file;
use crate::core::mc_meta::download_file_verified;
use crate::models::InstalledMod;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub categories: Vec<String>,
    pub project_type: String,
    pub server_side: String,
    pub client_side: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogVersion {
    pub id: String,
    pub name: String,
    pub version_number: String,
    pub loaders: Vec<String>,
    pub game_versions: Vec<String>,
    pub file_name: String,
    pub url: String,
    pub sha1: Option<String>,
    pub dependencies: Vec<ModDependency>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModDependency {
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    pub dependency_type: String, // "required" | "optional" | "incompatible"
}

pub fn content_subdir(project_type: &str) -> &'static str {
    match project_type {
        "plugin" => "plugins",
        "shader" => "shaderpacks",
        "resourcepack" => "resourcepacks",
        "datapack" => "datapacks",
        _ => "mods",
    }
}

pub async fn search_modrinth(
    query: &str,
    project_type: &str,
    loader: Option<&str>,
    mc_ver: Option<&str>,
    category: Option<&str>,
    sort: &str,
    server_only: bool,
    limit: usize,
) -> Result<(Vec<CatalogHit>, u64), String> {
    let mut facets: Vec<Vec<String>> = Vec::new();
    facets.push(vec![format!("project_type:{project_type}")]);

    if project_type == "mod" || project_type == "plugin" {
        if let Some(l) = loader.filter(|s| !s.trim().is_empty() && *s != "vanilla") {
            facets.push(vec![format!("categories:{}", l.to_lowercase())]);
        }
        if project_type == "mod" && server_only {
            facets.push(vec!["server_side:required".into(), "server_side:optional".into()]);
        }
    }
    if let Some(v) = mc_ver.filter(|s| !s.trim().is_empty()) {
        facets.push(vec![format!("versions:{v}")]);
    }
    if let Some(c) = category.filter(|s| !s.trim().is_empty()) {
        facets.push(vec![format!("categories:{c}")]);
    }

    let facets_json = serde_json::to_string(&facets).unwrap_or_else(|_| "[]".into());
    let index = match sort {
        "downloads" | "follows" | "newest" | "updated" => sort,
        _ => "relevance",
    };

    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let resp: Value = client
        .get("https://api.modrinth.com/v2/search")
        .query(&[
            ("query", query),
            ("facets", &facets_json),
            ("index", index),
            ("limit", &limit.clamp(1, 60).to_string()),
        ])
        .send()
        .await
        .map_err(|e| format!("Modrinth API error: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Modrinth HTTP error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Modrinth JSON error: {e}"))?;

    let total_hits = resp["total_hits"].as_u64().unwrap_or(0);
    let hits = resp["hits"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|h| CatalogHit {
            project_id: h["project_id"].as_str().unwrap_or("").to_owned(),
            slug: h["slug"].as_str().unwrap_or("").to_owned(),
            title: h["title"].as_str().unwrap_or("").to_owned(),
            description: h["description"].as_str().unwrap_or("").to_owned(),
            author: h["author"].as_str().unwrap_or("").to_owned(),
            icon_url: h["icon_url"].as_str().map(|s| s.to_owned()),
            downloads: h["downloads"].as_u64().unwrap_or(0),
            categories: h["categories"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().map(|s| s.to_owned()))
                .collect(),
            project_type: h["project_type"].as_str().unwrap_or(project_type).to_owned(),
            server_side: h["server_side"].as_str().unwrap_or("unknown").to_owned(),
            client_side: h["client_side"].as_str().unwrap_or("unknown").to_owned(),
        })
        .collect();

    Ok((hits, total_hits))
}

pub async fn get_modrinth_versions(
    project_id_or_slug: &str,
    loader: Option<&str>,
    mc_ver: Option<&str>,
) -> Result<Vec<CatalogVersion>, String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let mut req = client.get(format!("https://api.modrinth.com/v2/project/{project_id_or_slug}/version"));
    let mut qp: Vec<(&str, String)> = Vec::new();
    if let Some(l) = loader.filter(|s| !s.trim().is_empty() && *s != "vanilla") {
        qp.push(("loaders", serde_json::to_string(&vec![l.to_lowercase()]).unwrap()));
    }
    if let Some(v) = mc_ver.filter(|s| !s.trim().is_empty()) {
        qp.push(("game_versions", serde_json::to_string(&vec![v]).unwrap()));
    }
    if !qp.is_empty() {
        req = req.query(&qp);
    }

    let arr: Vec<Value> = req
        .send()
        .await
        .map_err(|e| format!("Modrinth versions: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Modrinth versions HTTP: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Modrinth versions JSON: {e}"))?;

    Ok(arr.into_iter().filter_map(parse_version_obj).collect())
}

/// One specific Modrinth version by its id.
pub async fn get_modrinth_version(version_id: &str) -> Result<CatalogVersion, String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let v: Value = client
        .get(format!("https://api.modrinth.com/v2/version/{version_id}"))
        .send()
        .await
        .map_err(|e| format!("Modrinth version: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Modrinth version HTTP: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Modrinth version JSON: {e}"))?;

    parse_version_obj(v).ok_or_else(|| "Версия не содержит файлов".to_owned())
}

fn parse_version_obj(v: Value) -> Option<CatalogVersion> {
    let files = v["files"].as_array()?;
    let primary = files
        .iter()
        .find(|f| f["primary"].as_bool() == Some(true))
        .or_else(|| files.first())?;
    let url = primary["url"].as_str()?.to_owned();
    let file_name = primary["filename"].as_str()?.to_owned();
    let sha1 = primary.pointer("/hashes/sha1").and_then(|s| s.as_str()).map(|s| s.to_owned());

    let deps = v["dependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|d| ModDependency {
            project_id: d["project_id"].as_str().map(|s| s.to_owned()),
            version_id: d["version_id"].as_str().map(|s| s.to_owned()),
            dependency_type: d["dependency_type"].as_str().unwrap_or("optional").to_owned(),
        })
        .collect();

    Some(CatalogVersion {
        id: v["id"].as_str().unwrap_or("").to_owned(),
        name: v["name"].as_str().unwrap_or("").to_owned(),
        version_number: v["version_number"].as_str().unwrap_or("").to_owned(),
        loaders: v["loaders"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(|s| s.to_owned()))
            .collect(),
        game_versions: v["game_versions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(|s| s.to_owned()))
            .collect(),
        file_name,
        url,
        sha1,
        dependencies: deps,
    })
}

pub async fn install_modrinth_item(
    _dirs: &AppDirs,
    target_root: &Path,
    project_id_or_slug: &str,
    project_type: &str,
    version_id: Option<&str>,
    loader: Option<&str>,
    mc_ver: Option<&str>,
    install_deps: bool,
) -> Result<Vec<String>, String> {
    if project_type == "modpack" {
        return Err("Сборка скачивается как отдельный профиль — используйте «Скачать сборку» в каталоге".to_owned());
    }
    let sub = content_subdir(project_type);
    let dest_dir = target_root.join(sub);
    fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;

    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let mut installed_files = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut meta = load_content_meta(target_root);

    install_recursive(
        &client,
        target_root,
        &dest_dir,
        project_id_or_slug,
        version_id,
        loader,
        mc_ver,
        install_deps,
        &mut visited,
        &mut installed_files,
        &mut meta,
    )
    .await?;

    save_content_meta(target_root, &meta);
    Ok(installed_files)
}

#[allow(clippy::too_many_arguments)]
async fn install_recursive(
    client: &reqwest::Client,
    _target_root: &Path,
    dest_dir: &Path,
    proj: &str,
    ver_id: Option<&str>,
    loader: Option<&str>,
    mc_ver: Option<&str>,
    install_deps: bool,
    visited: &mut HashSet<String>,
    installed_files: &mut Vec<String>,
    meta: &mut HashMap<String, InstalledModMeta>,
) -> Result<(), String> {
    if !visited.insert(proj.to_owned()) {
        return Ok(());
    }

    let proj_info: Value = client
        .get(format!("https://api.modrinth.com/v2/project/{proj}"))
        .send()
        .await
        .map_err(|e| format!("Modrinth project {proj}: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Modrinth project HTTP: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Modrinth project JSON: {e}"))?;

    let chosen_ver = if let Some(vid) = ver_id {
        get_modrinth_version(vid).await?
    } else {
        let vers = get_modrinth_versions(proj, loader, mc_ver).await?;
        vers.into_iter()
            .next()
            .ok_or_else(|| format!("Нет совместимой версии для {proj}"))?
    };

    let safe_fname = sanitize_filename(&chosen_ver.file_name);
    let dest_path = dest_dir.join(&safe_fname);
    download_file_verified(client, &chosen_ver.url, &dest_path, chosen_ver.sha1.as_deref()).await?;
    installed_files.push(safe_fname.clone());

    meta.insert(
        safe_fname.clone(),
        InstalledModMeta {
            project_id: proj_info["id"].as_str().map(|s| s.to_owned()),
            slug: proj_info["slug"].as_str().map(|s| s.to_owned()),
            title: proj_info["title"].as_str().map(|s| s.to_owned()),
            version_id: Some(chosen_ver.id.clone()),
            version_number: Some(chosen_ver.version_number.clone()),
            server_side: proj_info["server_side"].as_str().map(|s| s.to_owned()),
            client_side: proj_info["client_side"].as_str().map(|s| s.to_owned()),
        },
    );

    if install_deps {
        for dep in &chosen_ver.dependencies {
            if dep.dependency_type != "required" {
                continue;
            }
            if let Some(ref dproj) = dep.project_id {
                let _ = Box::pin(install_recursive(
                    client,
                    _target_root,
                    dest_dir,
                    dproj,
                    dep.version_id.as_deref(),
                    loader,
                    mc_ver,
                    false,
                    visited,
                    installed_files,
                    meta,
                ))
                .await;
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InstalledModMeta {
    pub project_id: Option<String>,
    pub slug: Option<String>,
    pub title: Option<String>,
    pub version_id: Option<String>,
    pub version_number: Option<String>,
    pub server_side: Option<String>,
    pub client_side: Option<String>,
}

pub fn load_content_meta(root: &Path) -> HashMap<String, InstalledModMeta> {
    let p = root.join(".hostdeck-mods.json");
    match fs::read_to_string(p) {
        Ok(txt) => serde_json::from_str(&txt).unwrap_or_default(),
        Err(_) => HashMap::new(),
    }
}

pub fn save_content_meta(root: &Path, meta: &HashMap<String, InstalledModMeta>) {
    let p = root.join(".hostdeck-mods.json");
    if let Ok(txt) = serde_json::to_string_pretty(meta) {
        let _ = fs::write(p, txt);
    }
}

pub fn list_installed_content(root: &Path, project_type: &str) -> Vec<InstalledMod> {
    let dir = root.join(content_subdir(project_type));
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let meta = load_content_meta(root);
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_file() {
            continue;
        }
        let fname = ent.file_name().to_string_lossy().into_owned();
        if fname.starts_with('.') {
            continue;
        }
        let enabled = !fname.ends_with(".disabled");
        let base_name = fname.strip_suffix(".disabled").unwrap_or(&fname);
        let rec = meta.get(base_name).or_else(|| meta.get(&fname));
        let size_bytes = ent.metadata().map(|m| m.len()).unwrap_or(0);
        let sha1 = sha1_file(&p).ok();

        out.push(InstalledMod {
            file: fname,
            size_bytes,
            enabled,
            sha1,
            project_id: rec.and_then(|r| r.project_id.clone()),
            slug: rec.and_then(|r| r.slug.clone()),
            title: rec.and_then(|r| r.title.clone()),
            version_id: rec.and_then(|r| r.version_id.clone()),
            version_number: rec.and_then(|r| r.version_number.clone()),
            server_side: rec.and_then(|r| r.server_side.clone()),
            client_side: rec.and_then(|r| r.client_side.clone()),
        });
    }
    out.sort_by(|a, b| a.file.to_lowercase().cmp(&b.file.to_lowercase()));
    out
}

pub fn toggle_installed_file(root: &Path, project_type: &str, file: &str) -> Result<bool, String> {
    let dir = root.join(content_subdir(project_type));
    let safe = sanitize_filename(file);
    let path = dir.join(&safe);
    if !path.is_file() {
        return Err("Файл не найден".to_owned());
    }
    if safe.ends_with(".disabled") {
        let new_name = safe.strip_suffix(".disabled").unwrap();
        fs::rename(&path, dir.join(new_name)).map_err(|e| e.to_string())?;
        Ok(true)
    } else {
        fs::rename(&path, dir.join(format!("{safe}.disabled"))).map_err(|e| e.to_string())?;
        Ok(false)
    }
}

pub fn delete_installed_file(root: &Path, project_type: &str, file: &str) -> Result<(), String> {
    let dir = root.join(content_subdir(project_type));
    let safe = sanitize_filename(file);
    let path = dir.join(&safe);
    if path.is_file() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Checks whether a mod JAR is client-only (so companion server sync can automatically skip Sodium/Iris/etc.).
pub fn is_client_only_mod(root: &Path, file: &str) -> bool {
    let meta = load_content_meta(root);
    let base = file.strip_suffix(".disabled").unwrap_or(file);
    if let Some(rec) = meta.get(base) {
        if rec.server_side.as_deref() == Some("unsupported") {
            return true;
        }
    }
    let path = root.join("mods").join(file);
    if let Ok(f) = fs::File::open(&path) {
        if let Ok(mut za) = zip::ZipArchive::new(f) {
            use std::io::Read;
            if let Ok(mut ent) = za.by_name("fabric.mod.json") {
                let mut s = String::new();
                if ent.read_to_string(&mut s).is_ok() {
                    if let Ok(v) = serde_json::from_str::<Value>(&s) {
                        if v.get("environment")
                            .and_then(|e| e.as_str())
                            .map(|e| e.eq_ignore_ascii_case("client"))
                            .unwrap_or(false)
                        {
                            return true;
                        }
                        if let Some(ep) = v.get("entrypoints").and_then(|e| e.as_object()) {
                            let has_client = ep
                                .get("client")
                                .and_then(|a| a.as_array())
                                .map(|a| !a.is_empty())
                                .unwrap_or(false);
                            let has_main = ep
                                .get("main")
                                .and_then(|a| a.as_array())
                                .map(|a| !a.is_empty())
                                .unwrap_or(false);
                            let has_server = ep
                                .get("server")
                                .and_then(|a| a.as_array())
                                .map(|a| !a.is_empty())
                                .unwrap_or(false);
                            if has_client && !has_main && !has_server {
                                return true;
                            }
                        }
                    }
                }
            }
            if let Ok(mut ent) = za.by_name("quilt.mod.json") {
                let mut s = String::new();
                if ent.read_to_string(&mut s).is_ok() {
                    if let Ok(v) = serde_json::from_str::<Value>(&s) {
                        if v.pointer("/minecraft/environment")
                            .and_then(|e| e.as_str())
                            .map(|e| e.eq_ignore_ascii_case("client"))
                            .unwrap_or(false)
                        {
                            return true;
                        }
                    }
                }
            }
            for toml_name in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
                if let Ok(mut ent) = za.by_name(toml_name) {
                    let mut s = String::new();
                    if ent.read_to_string(&mut s).is_ok() {
                        let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
                        if compact.contains("clientSideOnly=true") {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// Reads `(mod_id, required_dependency_ids)` from `fabric.mod.json` inside a mod JAR, if present.
pub fn read_fabric_id_and_deps(jar_path: &Path) -> Option<(String, Vec<String>)> {
    let f = fs::File::open(jar_path).ok()?;
    let mut za = zip::ZipArchive::new(f).ok()?;
    let mut ent = za.by_name("fabric.mod.json").ok()?;
    use std::io::Read;
    let mut s = String::new();
    ent.read_to_string(&mut s).ok()?;
    let v: Value = serde_json::from_str(&s).ok()?;
    let id = v.get("id")?.as_str()?.to_owned();
    let deps = v
        .get("depends")
        .and_then(|d| d.as_object())
        .map(|obj| obj.keys().cloned().collect())
        .unwrap_or_default();
    Some((id, deps))
}

pub fn sanitize_filename(raw: &str) -> String {
    let name = Path::new(raw)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "mod.jar".to_owned());
    let clean: String = name
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c })
        .collect();
    let trimmed = clean.trim_start_matches('.');
    if trimmed.is_empty() {
        "mod.jar".to_owned()
    } else {
        trimmed.to_owned()
    }
}

// ---------------------------------------------------------------- CurseForge Core API v1

const CURSEFORGE_API_BASE: &str = "https://api.curseforge.com/v1";
const MINECRAFT_GAME_ID: &str = "432";

fn require_cf_key(api_key: &str) -> Result<&str, String> {
    let k = api_key.trim();
    if k.is_empty() {
        Err("Не указан API-ключ CurseForge. Откройте «Лаунчер» или вкладку CurseForge в «Каталоге» и вставьте ваш ключ из console.curseforge.com.".to_owned())
    } else {
        Ok(k)
    }
}

fn cf_class_id(project_type: &str) -> u32 {
    match project_type {
        "plugin" => 5,
        "mod" => 6,
        "resourcepack" => 12,
        "modpack" => 4471,
        "shader" => 6552,
        "datapack" => 6945,
        _ => 6,
    }
}

fn cf_loader_type(loader: Option<&str>) -> Option<u32> {
    match loader.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("forge") => Some(1),
        Some("fabric") => Some(4),
        Some("quilt") => Some(5),
        Some("neoforge") => Some(6),
        _ => None,
    }
}

fn cf_sort_field(sort: &str) -> &'static str {
    match sort {
        "downloads" => "6",
        "updated" | "newest" => "3",
        _ => "2",
    }
}

fn check_cf_status(resp: reqwest::Response, context: &str) -> Result<reqwest::Response, String> {
    let status = resp.status();
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(format!(
            "CurseForge API отклонил ключ ({status}). Проверьте правильность ключа API в настройках."
        ));
    }
    resp.error_for_status()
        .map_err(|e| format!("CurseForge {context} HTTP: {e}"))
}

pub async fn search_curseforge(
    api_key: &str,
    query: &str,
    project_type: &str,
    loader: Option<&str>,
    mc_ver: Option<&str>,
    sort: &str,
    limit: usize,
) -> Result<(Vec<CatalogHit>, u64), String> {
    let key = require_cf_key(api_key)?;
    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let mut qp: Vec<(&str, String)> = vec![
        ("gameId", MINECRAFT_GAME_ID.to_owned()),
        ("classId", cf_class_id(project_type).to_string()),
        ("sortField", cf_sort_field(sort).to_owned()),
        ("sortOrder", "desc".to_owned()),
        ("pageSize", limit.clamp(1, 50).to_string()),
    ];
    if !query.trim().is_empty() {
        qp.push(("searchFilter", query.trim().to_owned()));
    }
    if let Some(v) = mc_ver.map(str::trim).filter(|s| !s.is_empty()) {
        qp.push(("gameVersion", v.to_owned()));
    }
    if project_type == "mod" || project_type == "modpack" {
        if let Some(lt) = cf_loader_type(loader) {
            qp.push(("modLoaderType", lt.to_string()));
        }
    }

    let raw_resp = client
        .get(format!("{CURSEFORGE_API_BASE}/mods/search"))
        .header("x-api-key", key)
        .header("Accept", "application/json")
        .query(&qp)
        .send()
        .await
        .map_err(|e| format!("CurseForge API error: {e}"))?;
    let resp: Value = check_cf_status(raw_resp, "search")?
        .json()
        .await
        .map_err(|e| format!("CurseForge JSON error: {e}"))?;

    let total_hits = resp
        .pointer("/pagination/totalCount")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    let hits = resp["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| {
            let id = h["id"].as_u64()?.to_string();
            let author = h["authors"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|x| x["name"].as_str())
                .unwrap_or("CurseForge")
                .to_owned();
            let icon_url = h
                .pointer("/logo/thumbnailUrl")
                .or_else(|| h.pointer("/logo/url"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let categories = h["categories"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c["name"].as_str().map(str::to_owned))
                .collect();

            Some(CatalogHit {
                project_id: id,
                slug: h["slug"].as_str().unwrap_or("").to_owned(),
                title: h["name"].as_str().unwrap_or("").to_owned(),
                description: h["summary"].as_str().unwrap_or("").to_owned(),
                author,
                icon_url,
                downloads: h["downloadCount"].as_u64().unwrap_or(0),
                categories,
                project_type: project_type.to_owned(),
                server_side: "unknown".to_owned(),
                client_side: "unknown".to_owned(),
            })
        })
        .collect();

    Ok((hits, total_hits))
}

pub fn parse_cf_file(f: &Value) -> Option<CatalogVersion> {
    let file_id = f["id"].as_u64()?;
    let file_name = f["fileName"].as_str()?.to_owned();
    let display_name = f["displayName"].as_str().unwrap_or(&file_name).to_owned();

    let mut loaders = Vec::new();
    let mut game_versions = Vec::new();
    for gv in f["gameVersions"].as_array().into_iter().flatten() {
        let Some(s) = gv.as_str() else { continue };
        match s.to_ascii_lowercase().as_str() {
            "forge" | "fabric" | "quilt" | "neoforge" | "liteloader" | "cauldron" => {
                loaders.push(s.to_ascii_lowercase());
            }
            "client" | "server" => {}
            _ => game_versions.push(s.to_owned()),
        }
    }

    let sha1 = f["hashes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|h| h["algo"].as_u64() == Some(1))
        .and_then(|h| h["value"].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    // Per CurseForge Core API Terms of Service, downloadUrl is null when a creator disables
    // 3rd-party launcher distribution; keep it empty rather than guessing a CDN URL so the
    // launcher's Organization API key stays compliant.
    let url = f["downloadUrl"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.replace(' ', "%20"))
        .unwrap_or_default();

    let dependencies = f["dependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let dep_mod = d["modId"].as_u64()?.to_string();
            let rel = match d["relationType"].as_u64().unwrap_or(0) {
                3 => "required",
                5 => "incompatible",
                _ => "optional",
            };
            Some(ModDependency {
                project_id: Some(dep_mod),
                version_id: None,
                dependency_type: rel.to_owned(),
            })
        })
        .collect();

    Some(CatalogVersion {
        id: file_id.to_string(),
        name: display_name.clone(),
        version_number: display_name,
        loaders,
        game_versions,
        file_name,
        url,
        sha1,
        dependencies,
    })
}

pub async fn get_curseforge_versions(
    api_key: &str,
    mod_id: &str,
    project_type: Option<&str>,
    loader: Option<&str>,
    mc_ver: Option<&str>,
) -> Result<Vec<CatalogVersion>, String> {
    let key = require_cf_key(api_key)?;
    let mid: u64 = mod_id
        .trim()
        .parse()
        .map_err(|_| format!("Некорректный ID проекта CurseForge: {mod_id}"))?;

    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let mut qp: Vec<(&str, String)> = vec![("pageSize", "50".to_owned())];
    if let Some(v) = mc_ver.map(str::trim).filter(|s| !s.is_empty()) {
        qp.push(("gameVersion", v.to_owned()));
    }
    let pt = project_type.unwrap_or("mod");
    if pt == "mod" || pt == "modpack" {
        if let Some(lt) = cf_loader_type(loader) {
            qp.push(("modLoaderType", lt.to_string()));
        }
    }

    let raw_resp = client
        .get(format!("{CURSEFORGE_API_BASE}/mods/{mid}/files"))
        .header("x-api-key", key)
        .header("Accept", "application/json")
        .query(&qp)
        .send()
        .await
        .map_err(|e| format!("CurseForge files error: {e}"))?;
    let resp: Value = check_cf_status(raw_resp, "files")?
        .json()
        .await
        .map_err(|e| format!("CurseForge files JSON: {e}"))?;

    let raw_items: Vec<&Value> = resp["data"]
        .as_array()
        .into_iter()
        .flatten()
        .collect();
    let filtered: Vec<CatalogVersion> = raw_items
        .iter()
        .copied()
        .filter(|f| pt != "modpack" || f["isServerPack"].as_bool() != Some(true))
        .filter_map(parse_cf_file)
        .collect();
    if !filtered.is_empty() || pt != "modpack" {
        Ok(filtered)
    } else {
        Ok(raw_items.into_iter().filter_map(parse_cf_file).collect())
    }
}

pub async fn get_curseforge_file(
    api_key: &str,
    mod_id: &str,
    file_id: &str,
) -> Result<CatalogVersion, String> {
    let key = require_cf_key(api_key)?;
    let mid: u64 = mod_id
        .trim()
        .parse()
        .map_err(|_| format!("Некорректный ID проекта CurseForge: {mod_id}"))?;
    let fid: u64 = file_id
        .trim()
        .parse()
        .map_err(|_| format!("Некорректный ID файла CurseForge: {file_id}"))?;

    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let raw_resp = client
        .get(format!("{CURSEFORGE_API_BASE}/mods/{mid}/files/{fid}"))
        .header("x-api-key", key)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("CurseForge file error: {e}"))?;
    let resp: Value = check_cf_status(raw_resp, "file")?
        .json()
        .await
        .map_err(|e| format!("CurseForge file JSON: {e}"))?;

    parse_cf_file(&resp["data"]).ok_or_else(|| "Файл CurseForge не найден".to_owned())
}

pub async fn install_curseforge_item(
    api_key: &str,
    target_root: &Path,
    mod_id: &str,
    project_type: &str,
    version_id: Option<&str>,
    loader: Option<&str>,
    mc_ver: Option<&str>,
    install_deps: bool,
) -> Result<Vec<String>, String> {
    let key = require_cf_key(api_key)?;
    if project_type == "modpack" {
        return Err("Сборка скачивается как отдельный профиль — используйте «Скачать сборку» в каталоге".to_owned());
    }
    let sub = content_subdir(project_type);
    let dest_dir = target_root.join(sub);
    fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;

    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let mut installed_files = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut meta = load_content_meta(target_root);

    install_cf_recursive(
        &client,
        key,
        &dest_dir,
        mod_id,
        project_type,
        version_id,
        loader,
        mc_ver,
        install_deps,
        &mut visited,
        &mut installed_files,
        &mut meta,
    )
    .await?;

    save_content_meta(target_root, &meta);
    Ok(installed_files)
}

#[allow(clippy::too_many_arguments)]
async fn install_cf_recursive(
    client: &reqwest::Client,
    api_key: &str,
    dest_dir: &Path,
    mod_id: &str,
    project_type: &str,
    ver_id: Option<&str>,
    loader: Option<&str>,
    mc_ver: Option<&str>,
    install_deps: bool,
    visited: &mut HashSet<String>,
    installed_files: &mut Vec<String>,
    meta: &mut HashMap<String, InstalledModMeta>,
) -> Result<(), String> {
    if !visited.insert(mod_id.to_owned()) {
        return Ok(());
    }

    let proj_raw = client
        .get(format!("{CURSEFORGE_API_BASE}/mods/{mod_id}"))
        .header("x-api-key", api_key)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("CurseForge mod {mod_id}: {e}"))?;
    let proj_resp: Value = check_cf_status(proj_raw, "mod")?
        .json()
        .await
        .map_err(|e| format!("CurseForge mod JSON: {e}"))?;
    let proj_info = &proj_resp["data"];

    let chosen_ver = if let Some(fid) = ver_id.map(str::trim).filter(|s| !s.is_empty()) {
        get_curseforge_file(api_key, mod_id, fid).await?
    } else {
        let vers = get_curseforge_versions(api_key, mod_id, Some(project_type), loader, mc_ver).await?;
        vers.into_iter()
            .next()
            .ok_or_else(|| format!("Нет совместимой версии CurseForge для проекта {mod_id}"))?
    };

    let safe_fname = sanitize_filename(&chosen_ver.file_name);
    let mod_title = proj_info["name"].as_str().unwrap_or(&safe_fname);
    if chosen_ver.url.is_empty() {
        return Err(format!(
            "Автор «{mod_title}» отключил скачивание через сторонние лаунчеры на CurseForge — скачайте файл вручную с curseforge.com или установите аналог из Modrinth"
        ));
    }
    let dest_path = dest_dir.join(&safe_fname);
    download_file_verified(client, &chosen_ver.url, &dest_path, chosen_ver.sha1.as_deref())
        .await
        .map_err(|e| format!("Не удалось скачать {mod_title}: {e}"))?;
    installed_files.push(safe_fname.clone());

    meta.insert(
        safe_fname,
        InstalledModMeta {
            project_id: Some(mod_id.to_owned()),
            slug: proj_info["slug"].as_str().map(str::to_owned),
            title: proj_info["name"].as_str().map(str::to_owned),
            version_id: Some(chosen_ver.id.clone()),
            version_number: Some(chosen_ver.version_number.clone()),
            server_side: None,
            client_side: None,
        },
    );

    if install_deps && project_type == "mod" {
        for dep in &chosen_ver.dependencies {
            if dep.dependency_type != "required" {
                continue;
            }
            if let Some(ref dproj) = dep.project_id {
                let _ = Box::pin(install_cf_recursive(
                    client,
                    api_key,
                    dest_dir,
                    dproj,
                    "mod",
                    None,
                    loader,
                    mc_ver,
                    false,
                    visited,
                    installed_files,
                    meta,
                ))
                .await;
            }
        }
    }
    Ok(())
}

pub async fn fetch_curseforge_files_batch(
    api_key: &str,
    file_ids: &[u64],
) -> Result<HashMap<u64, Value>, String> {
    let key = require_cf_key(api_key)?;
    if file_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let mut out = HashMap::new();
    for chunk in file_ids.chunks(200) {
        let raw_resp = client
            .post(format!("{CURSEFORGE_API_BASE}/mods/files"))
            .header("x-api-key", key)
            .header("Accept", "application/json")
            .json(&serde_json::json!({ "fileIds": chunk }))
            .send()
            .await
            .map_err(|e| format!("CurseForge batch files: {e}"))?;
        let resp: Value = check_cf_status(raw_resp, "mods/files")?
            .json()
            .await
            .map_err(|e| format!("CurseForge batch JSON: {e}"))?;
        for item in resp["data"].as_array().into_iter().flatten() {
            if let Some(fid) = item["id"].as_u64() {
                out.insert(fid, item.clone());
            }
        }
    }
    Ok(out)
}
