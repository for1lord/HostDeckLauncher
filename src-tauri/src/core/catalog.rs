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
            if let Ok(mut ent) = za.by_name("fabric.mod.json") {
                use std::io::Read;
                let mut s = String::new();
                if ent.read_to_string(&mut s).is_ok() {
                    if let Ok(v) = serde_json::from_str::<Value>(&s) {
                        if v.get("environment").and_then(|e| e.as_str()) == Some("client") {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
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
