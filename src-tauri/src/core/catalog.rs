mod browse;
mod description;
pub mod pack_links;
pub mod repair;
pub(crate) mod mod_versions;
#[cfg(test)]
mod installed_tests;

use browse::{cf_class_id, cf_loader_type, MINECRAFT_GAME_ID};
pub use browse::{CatalogCategory, CatalogQuery};

use crate::core::catalog_progress::CatalogProgress;
use crate::core::dirs::AppDirs;
use crate::core::fs_ops::sha1_file;
use crate::core::mod_metadata::read_mod_json;
use crate::models::{CatalogProvider, InstalledMod};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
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
    #[serde(default)]
    pub date_published: Option<String>,
    #[serde(default)]
    pub version_type: Option<String>,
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

pub(crate) fn catalog_client() -> Result<reqwest::Client, String> {
    // These JSON endpoints are fixed. Don't forward the CurseForge API key to a redirect.
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

pub async fn search_modrinth(q: &CatalogQuery<'_>) -> Result<(Vec<CatalogHit>, u64), String> {
    let resp: Value = catalog_client()?
        .get("https://api.modrinth.com/v2/search")
        .query(&q.modrinth_params())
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
            project_type: h["project_type"].as_str().unwrap_or(q.project_type).to_owned(),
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
        date_published: v["date_published"].as_str().map(str::to_owned),
        version_type: v["version_type"].as_str().map(str::to_owned),
    })
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogInstallReport {
    pub installed_files: Vec<String>,
    pub skipped_warnings: Vec<String>,
}

impl CatalogInstallReport {
    fn record_files(&mut self, root: &Path, added: HashMap<String, InstalledModMeta>) {
        // Do not save a pre-download snapshot over pins or side overrides the
        // user changed on other mods while this installation was in the queue.
        if let Err(e) = merge_content_meta(root, added) {
            self.skipped_warnings.push(format!(
                "Файлы установлены, но не удалось записать их источник: {e}"
            ));
        }
    }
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
    progress: &CatalogProgress,
) -> Result<CatalogInstallReport, String> {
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

    let mut report = CatalogInstallReport::default();
    let mut visited: HashSet<String> = HashSet::new();
    let mut meta = HashMap::new();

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
        &mut report,
        progress,
        &mut meta,
    )
    .await?;

    report.record_files(target_root, meta);
    Ok(report)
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
    report: &mut CatalogInstallReport,
    progress: &CatalogProgress,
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
    progress.download(client, &chosen_ver.url, &dest_path, chosen_ver.sha1.as_deref()).await?;
    report.installed_files.push(safe_fname.clone());

    meta.insert(
        safe_fname.clone(),
        InstalledModMeta {
            source: Some(CatalogProvider::Modrinth),
            project_id: proj_info["id"].as_str().map(|s| s.to_owned()),
            slug: proj_info["slug"].as_str().map(|s| s.to_owned()),
            title: proj_info["title"].as_str().map(|s| s.to_owned()),
            version_id: Some(chosen_ver.id.clone()),
            version_number: Some(chosen_ver.version_number.clone()),
            server_side: proj_info["server_side"].as_str().map(|s| s.to_owned()),
            client_side: proj_info["client_side"].as_str().map(|s| s.to_owned()),
            icon_url: proj_info["icon_url"].as_str().map(|s| s.to_owned()),
            side_override: None,
            ..Default::default()
        },
    );

    if install_deps {
        for dep in &chosen_ver.dependencies {
            if dep.dependency_type != "required" {
                continue;
            }
            if let Some(ref dproj) = dep.project_id {
                progress.dependency(dproj);
                if let Err(e) = Box::pin(install_recursive(
                    client,
                    _target_root,
                    dest_dir,
                    dproj,
                    dep.version_id.as_deref(),
                    loader,
                    mc_ver,
                    false,
                    visited,
                    report,
                    progress,
                    meta,
                ))
                .await
                {
                    report.skipped_warnings.push(format!("Зависимость {dproj}: {e}"));
                }
            } else {
                report.skipped_warnings.push("У обязательной зависимости не указан проект".to_owned());
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InstalledModMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<CatalogProvider>,
    #[serde(default)]
    pub version_pinned: bool,
    /// Name in the original pack, so a name-only modlist recognizes a manual replacement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_file: Option<String>,
    pub project_id: Option<String>,
    pub slug: Option<String>,
    pub title: Option<String>,
    pub version_id: Option<String>,
    pub version_number: Option<String>,
    pub server_side: Option<String>,
    pub client_side: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub side_override: Option<String>,
}

pub fn load_content_meta(root: &Path) -> HashMap<String, InstalledModMeta> {
    read_content_meta(root).unwrap_or_default()
}

/// Snapshotting must distinguish a missing record from an unreadable one: silently
/// discarding a manual side override could put a server-only JAR in a client.
pub(super) fn read_content_meta(root: &Path) -> Result<HashMap<String, InstalledModMeta>, String> {
    const LIMIT: u64 = 16 << 20;
    let path = root.join(".hostdeck-mods.json");
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
        result => result.map_err(|e| e.to_string())?,
    };
    if !meta.is_file() || super::fs_ops::is_link(&meta) || meta.len() > LIMIT {
        return Err("Недопустимый файл .hostdeck-mods.json".into());
    }
    let file = fs::File::open(&path).map_err(|e| e.to_string())?;
    serde_json::from_reader(std::io::BufReader::new(file.take(LIMIT + 1)))
        .map_err(|e| format!("Не прочитать .hostdeck-mods.json: {e}"))
}

// Short read/modify/publish sections only. Never hold this over a download or
// JAR scan; imports into unpublished staging directories don't need this lock.
fn with_content_meta<T>(
    root: &Path,
    update: impl FnOnce(HashMap<String, InstalledModMeta>) -> Result<T, String>,
) -> Result<T, String> {
    static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _writer = WRITER.lock().unwrap();
    update(read_content_meta(root)?)
}

fn merge_content_meta(root: &Path, added: HashMap<String, InstalledModMeta>) -> Result<(), String> {
    if added.is_empty() {
        return Ok(());
    }
    with_content_meta(root, |mut entries| {
        entries.extend(added);
        write_content_meta(root, &entries)
    })
}

pub fn save_content_meta(root: &Path, meta: &HashMap<String, InstalledModMeta>) {
    let _ = write_content_meta(root, meta);
}

// Replace the server's record, not the contents of a linked file in another profile.
pub(super) fn write_content_meta(root: &Path, meta: &HashMap<String, InstalledModMeta>) -> Result<(), String> {
    use std::io::Write;
    let body = serde_json::to_vec_pretty(meta).map_err(|e| e.to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    tmp.write_all(&body).map_err(|e| e.to_string())?;
    tmp.persist(root.join(".hostdeck-mods.json")).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn detect_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else {
        None
    }
}

pub fn bytes_to_data_url(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() > 512 * 1024 {
        return None;
    }
    let mime = detect_image_mime(bytes)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{mime};base64,{b64}"))
}

fn pick_icon_from_json_value(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().trim_start_matches('/').to_owned()),
        Value::Object(map) => {
            // Fabric allows `"icon": { "128": "assets/...", "64": "assets/..." }` — pick largest numeric key.
            let mut best: Option<(u32, String)> = None;
            for (k, val) in map {
                if let Some(s) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    let size_key = k.parse::<u32>().unwrap_or(0);
                    if best.as_ref().map(|(bs, _)| size_key >= *bs).unwrap_or(true) {
                        best = Some((size_key, s.trim_start_matches('/').to_owned()));
                    }
                }
            }
            best.map(|(_, path)| path)
        }
        _ => None,
    }
}

fn extract_logo_from_toml(toml_str: &str) -> Option<String> {
    for line in toml_str.lines() {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        let Some((k, v)) = trimmed.split_once('=') else { continue };
        if k.trim() == "logoFile" {
            let val = v.trim().trim_matches(|c| c == '"' || c == '\'').trim_start_matches('/');
            if !val.is_empty() {
                return Some(val.to_owned());
            }
        }
    }
    None
}

/// Extracts an embedded icon image from a `.jar` or `.zip` archive (Fabric/Quilt/Forge/NeoForge/pack.png).
pub fn extract_icon_bytes_from_archive(archive_path: &Path) -> Option<Vec<u8>> {
    let f = fs::File::open(archive_path).ok()?;
    let mut za = zip::ZipArchive::new(f).ok()?;

    let mut candidate_paths: Vec<String> = Vec::new();

    for (name, pointer) in [
        ("fabric.mod.json", "/icon"),
        ("quilt.mod.json", "/quilt_loader/metadata/icon"),
    ] {
        if let Ok(v) = read_mod_json(&mut za, name) {
            if let Some(p) = pick_icon_from_json_value(v.pointer(pointer)) {
                candidate_paths.push(p);
                break;
            }
        }
    }
    if candidate_paths.is_empty() {
        for toml_name in ["META-INF/mods.toml", "META-INF/neoforge.mods.toml"] {
            if let Ok(mut ent) = za.by_name(toml_name) {
                let mut s = String::new();
                if ent.read_to_string(&mut s).is_ok() {
                    if let Some(p) = extract_logo_from_toml(&s) {
                        candidate_paths.push(p);
                        break;
                    }
                }
            }
        }
    }
    candidate_paths.push("pack.png".to_owned());

    for rel in candidate_paths {
        let Ok(mut ent) = za.by_name(&rel) else { continue };
        if ent.size() == 0 || ent.size() > 512 * 1024 {
            continue;
        }
        let mut buf = Vec::with_capacity(ent.size() as usize);
        if ent.read_to_end(&mut buf).is_ok() && detect_image_mime(&buf).is_some() {
            return Some(buf);
        }
    }
    None
}

fn resolve_mod_icon(
    cache_dir: Option<&Path>,
    archive_path: &Path,
    sha1: Option<&str>,
    meta_icon_url: Option<&str>,
) -> Option<String> {
    if let (Some(cdir), Some(hash)) = (cache_dir, sha1) {
        let icons_dir = cdir.join("icons");
        let cached = icons_dir.join(format!("{hash}.img"));
        if let Ok(bytes) = fs::read(&cached) {
            if let Some(url) = bytes_to_data_url(&bytes) {
                return Some(url);
            }
        }
        if let Some(bytes) = extract_icon_bytes_from_archive(archive_path) {
            let _ = fs::create_dir_all(&icons_dir);
            let _ = fs::write(&cached, &bytes);
            if let Some(url) = bytes_to_data_url(&bytes) {
                return Some(url);
            }
        }
    } else if let Some(bytes) = extract_icon_bytes_from_archive(archive_path) {
        if let Some(url) = bytes_to_data_url(&bytes) {
            return Some(url);
        }
    }

    meta_icon_url
        .map(str::trim)
        .filter(|u| u.starts_with("http://") || u.starts_with("https://") || u.starts_with("data:image/"))
        .map(str::to_owned)
}

pub fn list_installed_content(root: &Path, project_type: &str) -> Vec<InstalledMod> {
    list_installed_content_with_cache(root, None, project_type)
}

pub fn list_installed_content_with_cache(
    root: &Path,
    cache_dir: Option<&Path>,
    project_type: &str,
) -> Vec<InstalledMod> {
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
        let icon_data = resolve_mod_icon(
            cache_dir,
            &p,
            sha1.as_deref(),
            rec.and_then(|r| r.icon_url.as_deref()),
        );
        let side_override = rec
            .and_then(|r| r.side_override.clone())
            .filter(|s| !s.is_empty());

        out.push(InstalledMod {
            file: fname,
            size_bytes,
            enabled,
            version_pinned: rec.is_some_and(|r| r.version_pinned),
            sha1,
            source: rec.and_then(|r| r.source),
            project_id: rec.and_then(|r| r.project_id.clone()),
            slug: rec.and_then(|r| r.slug.clone()),
            title: rec.and_then(|r| r.title.clone()),
            version_id: rec.and_then(|r| r.version_id.clone()),
            version_number: rec.and_then(|r| r.version_number.clone()),
            server_side: rec.and_then(|r| r.server_side.clone()),
            client_side: rec.and_then(|r| r.client_side.clone()),
            icon_data,
            side_override,
        });
    }
    out.sort_by(|a, b| a.file.to_lowercase().cmp(&b.file.to_lowercase()));
    out
}

pub fn set_mod_side_override(root: &Path, file: &str, side_override: &str) -> Result<(), String> {
    let norm = match side_override.trim().to_ascii_lowercase().as_str() {
        "auto" | "" => None,
        "client" => Some("client".to_owned()),
        "server" => Some("server".to_owned()),
        "both" => Some("both".to_owned()),
        other => return Err(format!("Недопустимая сторона мода: {other}")),
    };
    let safe = sanitize_filename(file);
    let base_name = safe.strip_suffix(".disabled").unwrap_or(&safe).to_owned();
    with_content_meta(root, |mut meta| {
        meta.entry(base_name).or_default().side_override = norm;
        write_content_meta(root, &meta)
    })
}

pub fn set_content_enabled_batch(
    root: &Path,
    project_type: &str,
    files: &[String],
    enabled: bool,
) -> Result<usize, String> {
    let dir = root.join(content_subdir(project_type));
    let mut changed = 0usize;
    for f in files {
        let safe = sanitize_filename(f);
        let base = safe.strip_suffix(".disabled").unwrap_or(&safe);
        let cur_enabled = dir.join(base);
        let cur_disabled = dir.join(format!("{base}.disabled"));
        if enabled {
            if cur_disabled.is_file() && !cur_enabled.exists() {
                fs::rename(&cur_disabled, &cur_enabled).map_err(|e| e.to_string())?;
                changed += 1;
            }
        } else if cur_enabled.is_file() && !cur_disabled.exists() {
            fs::rename(&cur_enabled, &cur_disabled).map_err(|e| e.to_string())?;
            changed += 1;
        }
    }
    Ok(changed)
}

pub fn delete_content_batch(root: &Path, project_type: &str, files: &[String]) -> Result<usize, String> {
    let dir = root.join(content_subdir(project_type));
    let mut deleted = 0usize;
    for f in files {
        let safe = sanitize_filename(f);
        let p = dir.join(&safe);
        if p.is_file() {
            fs::remove_file(&p).map_err(|e| e.to_string())?;
            deleted += 1;
        }
    }
    Ok(deleted)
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

/// Checks whether a mod JAR is explicitly client-only (so companion server sync skips Sodium/Iris/etc.).
///
/// NOTE: Never treat missing `entrypoints.main` as client-only — libraries like `cloth-config` or
/// `YetAnotherConfigLib` often expose only a `client`/config entrypoint while still being required
/// on dedicated servers!
pub fn is_client_only_mod(root: &Path, file: &str) -> bool {
    let meta = load_content_meta(root);
    let base_name = file.strip_suffix(".disabled").unwrap_or(file);
    if let Some(ov) = meta
        .get(base_name)
        .or_else(|| meta.get(file))
        .and_then(|r| r.side_override.as_deref())
    {
        match ov {
            "client" => return true,
            "server" | "both" => return false,
            _ => {}
        }
    }

    let path = root.join("mods").join(file);
    if let Ok(f) = fs::File::open(&path) {
        if let Ok(mut za) = zip::ZipArchive::new(f) {
            if let Ok(v) = read_mod_json(&mut za, "fabric.mod.json") {
                if let Some(env_str) = v.get("environment").and_then(Value::as_str) {
                    if env_str.eq_ignore_ascii_case("client") {
                        return true;
                    }
                    if env_str == "*" || env_str.eq_ignore_ascii_case("server") {
                        return false;
                    }
                }
                // Libraries (cloth-config, etc.) often omit `environment` and have no `main`.
                if v.pointer("/custom/modmenu/badges")
                    .and_then(Value::as_array)
                    .is_some_and(|arr| arr.iter().any(|x| x.as_str() == Some("library")))
                {
                    return false;
                }
            }
            if let Ok(v) = read_mod_json(&mut za, "quilt.mod.json") {
                if let Some(env_str) = v.pointer("/minecraft/environment").and_then(Value::as_str) {
                    if env_str.eq_ignore_ascii_case("client") {
                        return true;
                    }
                    if env_str == "*" || env_str.eq_ignore_ascii_case("server") {
                        return false;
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
                        if compact.contains("clientSideOnly=false") {
                            return false;
                        }
                    }
                }
            }
        }
    }

    let meta = load_content_meta(root);
    let base = file.strip_suffix(".disabled").unwrap_or(file);
    if let Some(rec) = meta.get(base) {
        if rec.server_side.as_deref() == Some("unsupported") {
            return true;
        }
    }
    false
}

fn is_system_mod_id(id: &str) -> bool {
    matches!(
        id,
        "minecraft"
            | "java"
            | "fabricloader"
            | "fabric-loader"
            | "fabric"
            | "fabric-api"
            | "quilt_loader"
            | "quilt_base"
            | "forge"
            | "neoforge"
            | "mixinextras"
    )
}

/// Reads `(provided_ids, required_dependency_ids)` from `fabric.mod.json` inside a mod JAR, if present.
pub fn read_fabric_id_and_deps(jar_path: &Path) -> Option<(Vec<String>, Vec<String>)> {
    let f = fs::File::open(jar_path).ok()?;
    let mut za = zip::ZipArchive::new(f).ok()?;
    let v = read_mod_json(&mut za, "fabric.mod.json").ok()?;
    let mut ids = Vec::new();
    if let Some(id) = v.get("id").and_then(|s| s.as_str()) {
        if !is_system_mod_id(id) {
            ids.push(id.to_owned());
        }
    }
    for prov in v.get("provides").and_then(|p| p.as_array()).into_iter().flatten() {
        if let Some(p) = prov.as_str() {
            if !is_system_mod_id(p) && !ids.iter().any(|x| x == p) {
                ids.push(p.to_owned());
            }
        }
    }
    let deps = v
        .get("depends")
        .and_then(|d| d.as_object())
        .map(|obj| {
            obj.keys()
                .filter(|k| !is_system_mod_id(k.as_str()))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    Some((ids, deps))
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

fn require_cf_key(api_key: &str) -> Result<&str, String> {
    let k = api_key.trim();
    if k.is_empty() {
        Err("Не указан API-ключ CurseForge. Откройте «Лаунчер» или вкладку CurseForge в «Каталоге» и вставьте ваш ключ из console.curseforge.com.".to_owned())
    } else {
        Ok(k)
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

const MR_BASE: &str = "https://api.modrinth.com/v2";

pub async fn find_modrinth_project_by_hash(
    client: &reqwest::Client,
    hash: &str,
) -> Result<Option<String>, String> {
    #[derive(Deserialize)]
    struct VersionProject {
        project_id: String,
    }
    let lookup = description::modrinth_version_file_path(hash)?;
    let response = client
        .get(format!("{MR_BASE}{lookup}"))
        .send()
        .await
        .map_err(|e| format!("Modrinth: {e}"))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let version: VersionProject = response
        .error_for_status()
        .map_err(|e| format!("Modrinth: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Modrinth JSON: {e}"))?;
    Ok(Some(version.project_id))
}

pub async fn fetch_catalog_description(
    provider: CatalogProvider,
    project_id: Option<&str>,
    sha1: Option<&str>,
    cf_key: &str,
) -> Result<Option<String>, String> {
    let client = catalog_client()?;
    let path = match (project_id, sha1) {
        (Some(id), None) => provider.description_path(id)?,
        (None, Some(hash)) if provider == CatalogProvider::Modrinth => {
            let Some(id) = find_modrinth_project_by_hash(&client, hash).await? else { return Ok(None) };
            provider.description_path(&id)?
        }
        _ => return Err("Укажите ID проекта или SHA-1 файла Modrinth".into()),
    };
    let request = match provider {
        CatalogProvider::Modrinth => client.get(format!("{MR_BASE}{path}")),
        CatalogProvider::CurseForge => client
            .get(format!("{CURSEFORGE_API_BASE}{path}"))
            .header("x-api-key", require_cf_key(cf_key)?),
    };
    let response = request
        .send()
        .await
        .map_err(|e| format!("{provider:?}: {e}"))?;
    let response = match provider {
        CatalogProvider::Modrinth => response
            .error_for_status()
            .map_err(|e| format!("Modrinth: {e}"))?,
        CatalogProvider::CurseForge => check_cf_status(response, "description")?,
    };
    let payload = response
        .json()
        .await
        .map_err(|e| format!("{provider:?} JSON: {e}"))?;
    provider.description_body(payload).map(Some)
}

pub async fn list_catalog_topics(
    source: &str,
    project_type: &str,
    cf_key: &str,
) -> Result<Vec<CatalogCategory>, String> {
    let client = catalog_client()?;
    match source {
        "modrinth" => {
            let tags: Value = client
                .get("https://api.modrinth.com/v2/tag/category")
                .send()
                .await
                .map_err(|e| format!("Modrinth: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Modrinth HTTP: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Modrinth JSON: {e}"))?;
            browse::modrinth_categories(&tags, project_type)
        }
        "curseforge" => {
            let class = cf_class_id(project_type);
            let response = client
                .get(format!("{CURSEFORGE_API_BASE}/categories"))
                .header("x-api-key", require_cf_key(cf_key)?)
                .query(&[
                    ("gameId", MINECRAFT_GAME_ID),
                    ("classId", &class.to_string()),
                ])
                .send()
                .await
                .map_err(|e| format!("CurseForge: {e}"))?;
            let tags: Value = check_cf_status(response, "categories")?
                .json()
                .await
                .map_err(|e| format!("CurseForge JSON: {e}"))?;
            browse::curseforge_categories(&tags, class)
        }
        _ => Err("Неизвестный источник каталога".into()),
    }
}

pub async fn search_curseforge(
    api_key: &str,
    q: &CatalogQuery<'_>,
) -> Result<(Vec<CatalogHit>, u64), String> {
    let key = require_cf_key(api_key)?;
    let raw_resp = catalog_client()?
        .get(format!("{CURSEFORGE_API_BASE}/mods/search"))
        .header("x-api-key", key)
        .header("Accept", "application/json")
        .query(&q.curseforge_params()?)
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
                project_type: q.project_type.to_owned(),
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

    let version_type = match f["releaseType"].as_u64() {
        Some(1) => Some("release".to_owned()),
        Some(2) => Some("beta".to_owned()),
        Some(3) => Some("alpha".to_owned()),
        _ => None,
    };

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
        date_published: f["fileDate"].as_str().map(str::to_owned),
        version_type,
    })
}

pub async fn get_curseforge_versions(
    api_key: &str,
    mod_id: &str,
    project_type: Option<&str>,
    loader: Option<&str>,
    mc_ver: Option<&str>,
) -> Result<Vec<CatalogVersion>, String> {
    cf_version_list(api_key, mod_id, project_type, loader, mc_ver, false).await
}

// Quick installs need only the first page. An installed-mod rollback also
// needs older compatible releases beyond CurseForge's 50-file page size.
async fn cf_version_list(
    api_key: &str,
    mod_id: &str,
    project_type: Option<&str>,
    loader: Option<&str>,
    mc_ver: Option<&str>,
    history: bool,
) -> Result<Vec<CatalogVersion>, String> {
    let key = require_cf_key(api_key)?;
    let mid: u64 = mod_id
        .trim()
        .parse()
        .map_err(|_| format!("Некорректный ID проекта CurseForge: {mod_id}"))?;

    let client = catalog_client()?;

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

    let mut versions = Vec::new();
    let mut seen = HashSet::new();
    let mut index = 0;
    loop {
        let raw_resp = client
            .get(format!("{CURSEFORGE_API_BASE}/mods/{mid}/files"))
            .header("x-api-key", key)
            .header("Accept", "application/json")
            .query(&qp)
            .query(&[("index", index)])
            .send()
            .await
            .map_err(|e| format!("CurseForge files error: {e}"))?;
        let resp: Value = check_cf_status(raw_resp, "files")?
            .json()
            .await
            .map_err(|e| format!("CurseForge files JSON: {e}"))?;
        let items = resp["data"]
            .as_array()
            .ok_or("В ответе CurseForge нет списка файлов")?;
        let before = versions.len();
        let page: Vec<_> = items
            .iter()
            .filter(|f| pt != "modpack" || f["isServerPack"].as_bool() != Some(true))
            .filter_map(parse_cf_file)
            .collect();
        if page.is_empty() && pt == "modpack" {
            versions.extend(items.iter().filter_map(parse_cf_file));
        } else {
            versions.extend(page.into_iter().filter(|v| seen.insert(v.id.clone())));
        }
        index += items.len() as u64;
        let total = resp
            .pointer("/pagination/totalCount")
            .and_then(Value::as_u64);
        if !history
            || versions.len() == before
            || index >= 10_000
            || total.map_or(items.len() < 50, |n| index >= n)
        {
            break;
        }
    }
    Ok(versions)
}

pub async fn get_curseforge_file(
    api_key: &str,
    mod_id: &str,
    file_id: &str,
) -> Result<CatalogVersion, String> {
    let data = get_curseforge_file_data(api_key, mod_id, file_id).await?;
    parse_cf_file(&data).ok_or_else(|| "Файл CurseForge не найден".to_owned())
}

pub(crate) async fn get_curseforge_file_data(
    api_key: &str,
    mod_id: &str,
    file_id: &str,
) -> Result<Value, String> {
    let key = require_cf_key(api_key)?;
    let mid: u64 = mod_id
        .trim()
        .parse()
        .map_err(|_| format!("Некорректный ID проекта CurseForge: {mod_id}"))?;
    let fid: u64 = file_id
        .trim()
        .parse()
        .map_err(|_| format!("Некорректный ID файла CurseForge: {file_id}"))?;

    let client = catalog_client()?;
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

    let data = resp
        .get("data")
        .filter(|f| f["id"].as_u64() == Some(fid) && f["modId"].as_u64() == Some(mid))
        .ok_or("Ответ CurseForge не соответствует выбранному файлу сборки")?;
    Ok(data.clone())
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
    progress: &CatalogProgress,
) -> Result<CatalogInstallReport, String> {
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

    let mut report = CatalogInstallReport::default();
    let mut visited: HashSet<String> = HashSet::new();
    let mut meta = HashMap::new();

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
        &mut report,
        progress,
        &mut meta,
    )
    .await?;

    report.record_files(target_root, meta);
    Ok(report)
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
    report: &mut CatalogInstallReport,
    progress: &CatalogProgress,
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
    let cf_slug = proj_info["slug"].as_str();
    let mut final_fname = safe_fname.clone();
    let mut download_url = chosen_ver.url.clone();
    let mut download_sha1 = chosen_ver.sha1.clone();
    let mut resolved_source = CatalogProvider::CurseForge;
    let mut resolved_project_id = mod_id.to_owned();
    let mut resolved_version_id = chosen_ver.id.clone();
    let mut resolved_slug = cf_slug.map(str::to_owned);

    if download_url.is_empty() {
        if let Some(mr) = resolve_modrinth_fallback(
            client,
            chosen_ver.sha1.as_deref(),
            cf_slug,
            Some(mod_title),
            &chosen_ver.file_name,
            mc_ver.unwrap_or(""),
            loader.unwrap_or(""),
            Some(project_type),
        )
        .await
        {
            download_url = mr.url;
            download_sha1 = mr.sha1;
            if let Some(fname) = mr.file_name.as_deref().map(sanitize_filename).filter(|s| !s.is_empty()) {
                final_fname = fname;
            }
            if let Some(pid) = mr.project_id {
                resolved_source = CatalogProvider::Modrinth;
                resolved_project_id = pid;
                resolved_slug = None;
            }
            if let Some(vid) = mr.version_id {
                resolved_version_id = vid;
            }
        } else {
            let src_url = proj_info.pointer("/links/sourceUrl").and_then(|u| u.as_str());
            let web_raw = proj_info.pointer("/links/websiteUrl").and_then(|u| u.as_str());
            if let Some(gh) = resolve_github_release_fallback(
                client,
                src_url,
                web_raw,
                &chosen_ver.file_name,
                mc_ver.unwrap_or(""),
                loader.unwrap_or(""),
                if project_type == "mod" { Some(".jar") } else { None },
            )
            .await
            {
                download_url = gh.url;
                download_sha1 = None;
                if let Some(fname) = gh.file_name.as_deref().map(sanitize_filename).filter(|s| !s.is_empty()) {
                    final_fname = fname;
                }
            } else {
                let web_url = web_raw
                    .map(|b| format!("{}/files/{}", b.trim_end_matches('/'), chosen_ver.id))
                    .unwrap_or_else(|| "https://www.curseforge.com".to_owned());
                return Err(format!(
                    "Автор «{mod_title}» отключил скачивание через сторонние лаунчеры на CurseForge, а зеркало на Modrinth/GitHub не найдено. Скачайте файл вручную: {web_url}"
                ));
            }
        }
    }
    let dest_path = dest_dir.join(&final_fname);
    progress.download(client, &download_url, &dest_path, download_sha1.as_deref())
        .await
        .map_err(|e| format!("Не удалось скачать {mod_title}: {e}"))?;
    report.installed_files.push(final_fname.clone());

    meta.insert(
        final_fname,
        InstalledModMeta {
            source: Some(resolved_source),
            project_id: Some(resolved_project_id),
            slug: resolved_slug,
            title: proj_info["name"].as_str().map(str::to_owned),
            version_id: Some(resolved_version_id),
            version_number: Some(chosen_ver.version_number.clone()),
            server_side: None,
            client_side: None,
            icon_url: proj_info.pointer("/logo/url").and_then(|s| s.as_str()).map(str::to_owned),
            side_override: None,
            ..Default::default()
        },
    );

    if install_deps && project_type == "mod" {
        for dep in &chosen_ver.dependencies {
            if dep.dependency_type != "required" {
                continue;
            }
            if let Some(ref dproj) = dep.project_id {
                progress.dependency(dproj);
                if let Err(e) = Box::pin(install_cf_recursive(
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
                    report,
                    progress,
                    meta,
                ))
                .await
                {
                    report.skipped_warnings.push(format!("Зависимость {dproj}: {e}"));
                }
            } else {
                report.skipped_warnings.push("У обязательной зависимости не указан проект".to_owned());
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

pub async fn fetch_curseforge_mods_batch(
    api_key: &str,
    mod_ids: &[u64],
) -> Result<HashMap<u64, Value>, String> {
    let key = require_cf_key(api_key)?;
    if mod_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let mut unique: Vec<u64> = Vec::new();
    let mut seen = HashSet::new();
    for &id in mod_ids {
        if seen.insert(id) {
            unique.push(id);
        }
    }

    let mut out = HashMap::new();
    for chunk in unique.chunks(100) {
        let raw_resp = client
            .post(format!("{CURSEFORGE_API_BASE}/mods"))
            .header("x-api-key", key)
            .header("Accept", "application/json")
            .json(&serde_json::json!({ "modIds": chunk }))
            .send()
            .await
            .map_err(|e| format!("CurseForge batch mods: {e}"))?;
        let resp: Value = check_cf_status(raw_resp, "mods")?
            .json()
            .await
            .map_err(|e| format!("CurseForge batch mods JSON: {e}"))?;
        for item in resp["data"].as_array().into_iter().flatten() {
            if let Some(mid) = item["id"].as_u64() {
                out.insert(mid, item.clone());
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct ModrinthMatch {
    pub url: String,
    pub sha1: Option<String>,
    pub file_name: Option<String>,
    pub project_id: Option<String>,
    pub version_id: Option<String>,
}

fn pick_modrinth_version_match(ver_obj: &Value) -> Option<ModrinthMatch> {
    let files = ver_obj.get("files").and_then(|f| f.as_array())?;
    let primary = files
        .iter()
        .find(|f| f.get("primary").and_then(|b| b.as_bool()) == Some(true))
        .or_else(|| files.first())?;
    modrinth_match(ver_obj, primary)
}

fn exact_modrinth_match(ver_obj: &Value, sha1: &str) -> Option<ModrinthMatch> {
    let file = ver_obj["files"].as_array()?.iter().find(|f| {
        f.pointer("/hashes/sha1")
            .and_then(Value::as_str)
            .is_some_and(|h| h.eq_ignore_ascii_case(sha1))
    })?;
    modrinth_match(ver_obj, file)
}

fn modrinth_match(ver_obj: &Value, file: &Value) -> Option<ModrinthMatch> {
    let url = file.get("url").and_then(|u| u.as_str())?.to_owned();
    let sha1 = file
        .pointer("/hashes/sha1")
        .and_then(|s| s.as_str())
        .map(str::to_owned);
    let file_name = file
        .get("filename")
        .and_then(|s| s.as_str())
        .map(str::to_owned);
    let project_id = ver_obj
        .get("project_id")
        .and_then(|s| s.as_str())
        .map(str::to_owned);
    let version_id = ver_obj
        .get("id")
        .and_then(|s| s.as_str())
        .map(str::to_owned);
    Some(ModrinthMatch {
        url,
        sha1,
        file_name,
        project_id,
        version_id,
    })
}

/// Batch lookup of Modrinth versions by SHA-1 hashes (`POST /v2/version_files`).
pub async fn fetch_modrinth_versions_by_hashes(
    client: &reqwest::Client,
    hashes: &[String],
) -> HashMap<String, ModrinthMatch> {
    let mut out = HashMap::new();
    let clean: Vec<String> = hashes
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if clean.is_empty() {
        return out;
    }
    for chunk in clean.chunks(100) {
        let Ok(resp) = client
            .post("https://api.modrinth.com/v2/version_files")
            .json(&serde_json::json!({ "hashes": chunk, "algorithm": "sha1" }))
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(map) = resp.json::<Value>().await else {
            continue;
        };
        if let Some(obj) = map.as_object() {
            for (hash, ver_obj) in obj {
                if let Some(m) = exact_modrinth_match(ver_obj, hash) {
                    out.insert(hash.to_ascii_lowercase(), m);
                }
            }
        }
    }
    out
}

fn norm_ident(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn clean_mod_query(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0u32;
    for c in raw.chars() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let words: Vec<&str> = out
        .split_whitespace()
        .filter(|w| {
            let low = w.to_ascii_lowercase();
            !matches!(
                low.as_str(),
                "-" | "|" | "/" | "forge" | "fabric" | "neoforge" | "quilt" | "mod"
            )
        })
        .collect();
    words.join(" ").trim().to_owned()
}

fn clean_jar_query(file_name: &str) -> String {
    let stem = file_name
        .strip_suffix(".jar")
        .or_else(|| file_name.strip_suffix(".zip"))
        .unwrap_or(file_name);
    let mut kept: Vec<&str> = Vec::new();
    for tok in stem.split(['-', '_', '+']) {
        let low = tok.to_ascii_lowercase();
        if low.is_empty() {
            continue;
        }
        if matches!(
            low.as_str(),
            "fabric" | "forge" | "neoforge" | "quilt" | "mc" | "universal" | "client" | "all"
        ) {
            if !kept.is_empty() {
                break;
            }
            continue;
        }
        // Stop at version-like tokens (starts with digit or `v`+digit or `mc`+digit)
        let starts_ver = tok.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
            || ((low.starts_with('v') || low.starts_with("mc"))
                && low.chars().skip_while(|c| c.is_ascii_alphabetic()).next().map(|c| c.is_ascii_digit()).unwrap_or(false));
        if starts_ver && !kept.is_empty() {
            break;
        }
        if !starts_ver {
            kept.push(tok);
        }
        if kept.len() >= 4 {
            break;
        }
    }
    kept.join(" ")
}

async fn fetch_modrinth_project_compat(
    client: &reqwest::Client,
    id_or_slug: &str,
    mc_version: &str,
    loader: &str,
    expected_type: Option<&str>,
) -> Option<ModrinthMatch> {
    if let Some(exp) = expected_type {
        let proj_resp = client
            .get(format!("https://api.modrinth.com/v2/project/{id_or_slug}"))
            .send()
            .await
            .ok()?;
        if !proj_resp.status().is_success() {
            return None;
        }
        let proj_json: Value = proj_resp.json().await.ok()?;
        let pt = proj_json.get("project_type").and_then(|v| v.as_str()).unwrap_or("mod");
        if pt != exp {
            return None;
        }
    }

    let mut req = client.get(format!("https://api.modrinth.com/v2/project/{id_or_slug}/version"));
    let mut qp: Vec<(&str, String)> = Vec::new();
    if !mc_version.is_empty() {
        qp.push(("game_versions", format!(r#"["{mc_version}"]"#)));
    }
    if !loader.is_empty() && loader != "vanilla" && expected_type.unwrap_or("mod") == "mod" {
        qp.push(("loaders", format!(r#"["{loader}"]"#)));
    }
    for (k, v) in &qp {
        req = req.query(&[(k, v.as_str())]);
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let versions: Value = resp.json().await.ok()?;
    let arr = versions.as_array()?;
    let mut picked = arr.first().and_then(pick_modrinth_version_match)?;
    if picked.project_id.is_none() {
        picked.project_id = Some(id_or_slug.to_owned());
    }
    Some(picked)
}

/// Resolves a restricted CurseForge file against Modrinth using SHA-1, exact CurseForge slug,
/// and cleaned name/filename search (`limit=5`).
#[allow(clippy::too_many_arguments)]
pub async fn resolve_modrinth_fallback(
    client: &reqwest::Client,
    sha1: Option<&str>,
    cf_slug: Option<&str>,
    mod_name: Option<&str>,
    file_name: &str,
    mc_version: &str,
    loader: &str,
    project_type: Option<&str>,
) -> Option<ModrinthMatch> {
    // 1. Exact SHA-1 lookup
    if let Some(h) = sha1.map(str::trim).filter(|s| !s.is_empty()) {
        let url = format!("https://api.modrinth.com/v2/version_file/{h}?algorithm=sha1");
        if let Ok(resp) = client.get(&url).send().await {
            if resp.status().is_success() {
                if let Ok(v) = resp.json::<Value>().await {
                    if let Some(m) = pick_modrinth_version_match(&v) {
                        return Some(m);
                    }
                }
            }
        }
    }

    // 2. Exact CurseForge slug lookup on Modrinth
    if let Some(slug) = cf_slug.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(m) = fetch_modrinth_project_compat(client, slug, mc_version, loader, project_type).await {
            return Some(m);
        }
    }

    // 3. Cleaned name / filename search (`limit=5`)
    let mut queries: Vec<String> = Vec::new();
    if let Some(name) = mod_name {
        let q = clean_mod_query(name);
        if !q.is_empty() {
            queries.push(q);
        }
    }
    let fq = clean_jar_query(file_name);
    if !fq.is_empty() && !queries.iter().any(|x| x.eq_ignore_ascii_case(&fq)) {
        queries.push(fq);
    }

    let mut facet_parts: Vec<String> = Vec::new();
    if let Some(pt) = project_type {
        facet_parts.push(format!(r#"["project_type:{pt}"]"#));
    }
    if !mc_version.is_empty() {
        facet_parts.push(format!(r#"["versions:{mc_version}"]"#));
    }
    if !loader.is_empty() && loader != "vanilla" && project_type.unwrap_or("mod") == "mod" {
        facet_parts.push(format!(r#"["categories:{loader}"]"#));
    }
    let facets = format!("[{}]", facet_parts.join(","));

    let target_norm_name = mod_name.map(clean_mod_query).map(|s| norm_ident(&s)).unwrap_or_default();
    let target_norm_slug = cf_slug.map(norm_ident).unwrap_or_default();
    let target_norm_file = norm_ident(&clean_jar_query(file_name));

    for q in queries {
        let Ok(resp) = client
            .get("https://api.modrinth.com/v2/search")
            .query(&[("query", q.as_str()), ("limit", "5"), ("facets", facets.as_str())])
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(search_json) = resp.json::<Value>().await else {
            continue;
        };
        let Some(hits) = search_json.get("hits").and_then(|v| v.as_array()) else {
            continue;
        };
        if hits.is_empty() {
            continue;
        }

        // Pick best matching hit: exact normalized slug/title match first
        let mut chosen_pid: Option<&str> = None;
        for hit in hits {
            let hs = hit.get("slug").and_then(|v| v.as_str()).map(norm_ident).unwrap_or_default();
            let ht = hit.get("title").and_then(|v| v.as_str()).map(norm_ident).unwrap_or_default();
            if (!target_norm_slug.is_empty() && (hs == target_norm_slug || ht == target_norm_slug))
                || (!target_norm_name.is_empty() && (ht == target_norm_name || hs == target_norm_name))
                || (!target_norm_file.is_empty() && (hs == target_norm_file || ht == target_norm_file))
            {
                chosen_pid = hit.get("project_id").and_then(|v| v.as_str());
                break;
            }
        }

        // Secondary match: both normalized strings contain each other (at least 4 chars)
        if chosen_pid.is_none() {
            let needle = if target_norm_name.len() >= 4 {
                &target_norm_name
            } else if target_norm_slug.len() >= 4 {
                &target_norm_slug
            } else {
                &target_norm_file
            };
            if needle.len() >= 4 {
                for hit in hits {
                    let hs = hit.get("slug").and_then(|v| v.as_str()).map(norm_ident).unwrap_or_default();
                    let ht = hit.get("title").and_then(|v| v.as_str()).map(norm_ident).unwrap_or_default();
                    if ht.contains(needle) || hs.contains(needle) {
                        chosen_pid = hit.get("project_id").and_then(|v| v.as_str());
                        break;
                    }
                }
            }
        }

        if let Some(pid) = chosen_pid {
            if let Some(m) = fetch_modrinth_project_compat(client, pid, mc_version, loader, None).await {
                return Some(m);
            }
        }
    }
    None
}

fn extract_git_host_and_path(raw_url: &str, host_substr: &str) -> Option<(String, Vec<String>)> {
    let trimmed = raw_url.trim();
    let without_proto = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;
    let (host, rest) = without_proto.split_once('/')?;
    let host_low = host.to_ascii_lowercase();
    if !host_low.contains(host_substr) {
        return None;
    }
    let clean_rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let clean_rest = clean_rest.split("/-/").next().unwrap_or(clean_rest);
    let mut parts: Vec<String> = Vec::new();
    for seg in clean_rest.split('/').filter(|s| !s.is_empty()) {
        if matches!(
            seg.to_ascii_lowercase().as_str(),
            "issues" | "releases" | "wiki" | "pulls" | "merge_requests" | "tree" | "blob"
        ) {
            break;
        }
        parts.push(seg.strip_suffix(".git").unwrap_or(seg).to_owned());
    }
    if parts.len() < 2 {
        return None;
    }
    if matches!(
        parts[0].to_ascii_lowercase().as_str(),
        "sponsors" | "orgs" | "topics" | "explore" | "users"
    ) {
        return None;
    }
    Some((host_low, parts))
}

fn text_has_other_loader(hay_low: &str, wanted_loader: &str) -> bool {
    if wanted_loader.is_empty() || wanted_loader == "vanilla" {
        return false;
    }
    let want = wanted_loader.to_ascii_lowercase();
    for cand in ["fabric", "neoforge", "quilt", "forge"] {
        if cand == want {
            continue;
        }
        if want == "neoforge" && cand == "forge" {
            let stripped = hay_low.replace("neoforge", "");
            if stripped.contains("forge") {
                return true;
            }
            continue;
        }
        if cand == "forge" && hay_low.contains("neoforge") && !hay_low.replace("neoforge", "").contains("forge") {
            continue;
        }
        if hay_low.contains(cand) {
            return true;
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn score_release_asset(
    aname: &str,
    dl: &str,
    tag_low: &str,
    rel_name_low: &str,
    file_name: &str,
    mc_version: &str,
    loader: &str,
    expected_ext: Option<&str>,
) -> Option<(i32, ModrinthMatch, bool)> {
    let low = aname.to_ascii_lowercase();
    let want_fname_low = file_name.to_ascii_lowercase();
    let want_api = want_fname_low.contains("-api") || want_fname_low.contains("_api");

    if low.ends_with(".asc")
        || low.ends_with(".sha1")
        || low.ends_with(".sha256")
        || low.ends_with(".md5")
        || low.contains("-sources.")
        || low.contains("-javadoc.")
        || low.contains("-dev.")
        || (!want_api && low.contains("-api."))
    {
        return None;
    }
    if let Some(ext) = expected_ext {
        if !low.ends_with(ext) {
            return None;
        }
    } else if !low.ends_with(".jar") && !low.ends_with(".zip") {
        return None;
    }

    if low == want_fname_low {
        return Some((
            100,
            ModrinthMatch {
                url: dl.to_owned(),
                sha1: None,
                file_name: Some(aname.to_owned()),
                project_id: None,
                version_id: None,
            },
            true,
        ));
    }

    let loader_low = loader.to_ascii_lowercase();
    if text_has_other_loader(&low, &loader_low) {
        return None;
    }
    let hay = format!("{low} {tag_low} {rel_name_low}");
    let mc_minor = mc_version.split('.').take(2).collect::<Vec<_>>().join(".");
    let mut score = 0i32;

    if !mc_version.is_empty() {
        if hay.contains(&mc_version.to_ascii_lowercase()) {
            score += 40;
        } else if !mc_minor.is_empty() && hay.contains(&mc_minor) {
            score += 10;
        } else {
            return None;
        }
    }
    if !loader_low.is_empty() && loader_low != "vanilla" {
        if hay.contains(&loader_low) {
            score += 25;
        } else if text_has_other_loader(&hay, &loader_low) {
            return None;
        }
    }
    let want_stem_norm = norm_ident(&clean_jar_query(file_name));
    let asset_norm = norm_ident(&clean_jar_query(aname));
    if !want_stem_norm.is_empty() && asset_norm == want_stem_norm {
        score += 30;
    } else if want_stem_norm.len() >= 4
        && (asset_norm.contains(&want_stem_norm) || want_stem_norm.contains(&asset_norm))
    {
        score += 15;
    }

    if score >= 40 {
        Some((
            score,
            ModrinthMatch {
                url: dl.to_owned(),
                sha1: None,
                file_name: Some(aname.to_owned()),
                project_id: None,
                version_id: None,
            },
            false,
        ))
    } else {
        None
    }
}

/// Attempts to download a mod from GitHub, GitLab, or Codeberg/Gitea Releases
/// using CurseForge `links.sourceUrl` / `websiteUrl`.
pub async fn resolve_git_release_fallback(
    client: &reqwest::Client,
    source_url: Option<&str>,
    website_url: Option<&str>,
    file_name: &str,
    mc_version: &str,
    loader: &str,
    expected_ext: Option<&str>,
) -> Option<ModrinthMatch> {
    let urls: Vec<&str> = [source_url, website_url].into_iter().flatten().collect();
    if urls.is_empty() {
        return None;
    }

    // 1. GitHub Releases
    if let Some((_host, parts)) = urls
        .iter()
        .find_map(|u| extract_git_host_and_path(u, "github.com"))
    {
        let api_url = format!("https://api.github.com/repos/{}/{}/releases?per_page=15", parts[0], parts[1]);
        if let Ok(resp) = client
            .get(&api_url)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(releases) = resp.json::<Value>().await {
                    let mut best: Option<(i32, ModrinthMatch)> = None;
                    for rel in releases.as_array().into_iter().flatten() {
                        if rel["draft"].as_bool() == Some(true) {
                            continue;
                        }
                        let tag_low = rel["tag_name"].as_str().unwrap_or("").to_ascii_lowercase();
                        let rel_name_low = rel["name"].as_str().unwrap_or("").to_ascii_lowercase();
                        for asset in rel["assets"].as_array().into_iter().flatten() {
                            let Some(aname) = asset["name"].as_str() else { continue };
                            let Some(dl) = asset["browser_download_url"].as_str() else { continue };
                            if let Some((score, m, exact)) = score_release_asset(
                                aname, dl, &tag_low, &rel_name_low, file_name, mc_version, loader, expected_ext,
                            ) {
                                if exact {
                                    return Some(m);
                                }
                                if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                                    best = Some((score, m));
                                }
                            }
                        }
                    }
                    if let Some((_, m)) = best {
                        return Some(m);
                    }
                }
            }
        }
    }

    // 2. GitLab Releases
    if let Some((host, parts)) = urls
        .iter()
        .find_map(|u| extract_git_host_and_path(u, "gitlab.com"))
    {
        let proj_path = parts.join("%2F");
        let api_url = format!("https://{host}/api/v4/projects/{proj_path}/releases?per_page=15");
        if let Ok(resp) = client.get(&api_url).send().await {
            if resp.status().is_success() {
                if let Ok(releases) = resp.json::<Value>().await {
                    let mut best: Option<(i32, ModrinthMatch)> = None;
                    for rel in releases.as_array().into_iter().flatten() {
                        let tag_low = rel["tag_name"].as_str().unwrap_or("").to_ascii_lowercase();
                        let rel_name_low = rel["name"].as_str().unwrap_or("").to_ascii_lowercase();
                        for asset in rel.pointer("/assets/links").and_then(|v| v.as_array()).into_iter().flatten() {
                            let Some(aname) = asset["name"].as_str() else { continue };
                            let Some(dl) = asset["direct_asset_url"].as_str().or_else(|| asset["url"].as_str()) else {
                                continue;
                            };
                            if let Some((score, m, exact)) = score_release_asset(
                                aname, dl, &tag_low, &rel_name_low, file_name, mc_version, loader, expected_ext,
                            ) {
                                if exact {
                                    return Some(m);
                                }
                                if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                                    best = Some((score, m));
                                }
                            }
                        }
                    }
                    if let Some((_, m)) = best {
                        return Some(m);
                    }
                }
            }
        }
    }

    // 3. Codeberg / Gitea Releases
    if let Some((host, parts)) = urls.iter().find_map(|u| {
        extract_git_host_and_path(u, "codeberg.org")
            .or_else(|| extract_git_host_and_path(u, "gitea."))
    }) {
        let api_url = format!("https://{host}/api/v1/repos/{}/{}/releases?limit=15", parts[0], parts[1]);
        if let Ok(resp) = client.get(&api_url).send().await {
            if resp.status().is_success() {
                if let Ok(releases) = resp.json::<Value>().await {
                    let mut best: Option<(i32, ModrinthMatch)> = None;
                    for rel in releases.as_array().into_iter().flatten() {
                        if rel["draft"].as_bool() == Some(true) {
                            continue;
                        }
                        let tag_low = rel["tag_name"].as_str().unwrap_or("").to_ascii_lowercase();
                        let rel_name_low = rel["name"].as_str().unwrap_or("").to_ascii_lowercase();
                        for asset in rel["assets"].as_array().into_iter().flatten() {
                            let Some(aname) = asset["name"].as_str() else { continue };
                            let Some(dl) = asset["browser_download_url"].as_str() else { continue };
                            if let Some((score, m, exact)) = score_release_asset(
                                aname, dl, &tag_low, &rel_name_low, file_name, mc_version, loader, expected_ext,
                            ) {
                                if exact {
                                    return Some(m);
                                }
                                if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                                    best = Some((score, m));
                                }
                            }
                        }
                    }
                    if let Some((_, m)) = best {
                        return Some(m);
                    }
                }
            }
        }
    }

    None
}

pub async fn resolve_github_release_fallback(
    client: &reqwest::Client,
    source_url: Option<&str>,
    website_url: Option<&str>,
    file_name: &str,
    mc_version: &str,
    loader: &str,
    expected_ext: Option<&str>,
) -> Option<ModrinthMatch> {
    resolve_git_release_fallback(
        client,
        source_url,
        website_url,
        file_name,
        mc_version,
        loader,
        expected_ext,
    )
    .await
}

// ---------------------------------------------------------------- Pending restricted CurseForge files

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingCfFile {
    pub project_id: u64,
    pub file_id: u64,
    pub mod_name: String,
    pub slug: String,
    pub file_name: String,
    pub sha1: Option<String>,
    pub subdir: String,
    pub page_url: String,
    pub download_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectPendingResp {
    pub collected: usize,
    pub remaining: Vec<PendingCfFile>,
}

fn pending_cf_path(mc_dir: &Path) -> std::path::PathBuf {
    mc_dir.join("hostdeck").join("pending_cf.json")
}

pub fn load_pending_cf(mc_dir: &Path) -> Vec<PendingCfFile> {
    let p = pending_cf_path(mc_dir);
    let Ok(raw) = fs::read_to_string(&p) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_pending_cf(mc_dir: &Path, items: &[PendingCfFile]) {
    let p = pending_cf_path(mc_dir);
    if items.is_empty() {
        let _ = fs::remove_file(&p);
        return;
    }
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(items) {
        let _ = fs::write(&p, json);
    }
}

fn candidate_download_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(up) = std::env::var("USERPROFILE") {
        let base = std::path::PathBuf::from(up);
        for sub in ["Downloads", "Desktop"] {
            let d = base.join(sub);
            if d.is_dir() {
                dirs.push(d);
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let base = std::path::PathBuf::from(home);
        let d = base.join("Downloads");
        if d.is_dir() && !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    dirs
}

fn matches_downloaded_filename(actual_low: &str, want_low: &str) -> bool {
    if actual_low == want_low {
        return true;
    }
    // Browser duplicate naming like `modname (1).jar` or `modname (2).zip`
    if let Some((stem, ext)) = want_low.rsplit_once('.') {
        let prefix = format!("{stem} (");
        let suffix = format!(").{ext}");
        if actual_low.starts_with(&prefix) && actual_low.ends_with(&suffix) {
            let middle = &actual_low[prefix.len()..actual_low.len() - suffix.len()];
            return !middle.is_empty() && middle.chars().all(|c| c.is_ascii_digit());
        }
    }
    false
}

fn collect_files_in_dirs(roots: &[std::path::PathBuf], exclude_dir: Option<&Path>) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        for ent in walkdir::WalkDir::new(root)
            .max_depth(4)
            .into_iter()
            .filter_entry(|e| {
                if let Some(ex) = exclude_dir {
                    if e.path() == ex {
                        return false;
                    }
                }
                if e.file_type().is_dir() {
                    let name = e.file_name().to_string_lossy();
                    !matches!(
                        name.as_ref(),
                        ".git" | "cache" | "logs" | "libraries" | "assets" | "versions" | "java" | "crash-reports"
                    )
                } else {
                    true
                }
            })
            .flatten()
        {
            if ent.file_type().is_file() {
                out.push(ent.into_path());
            }
        }
    }
    out
}

/// Scans other HostDeck profiles and external launchers (`.minecraft`, PrismLauncher, MultiMC,
/// CurseForge App, Modrinth App) for already-downloaded `.jar`/`.zip` files matching any SHA-1
/// in `wanted_hashes`. Stops scanning early once every hash is found.
pub fn find_local_files_by_sha1(
    dirs: &AppDirs,
    exclude_mc_dir: &Path,
    wanted_hashes: &[String],
) -> HashMap<String, std::path::PathBuf> {
    let mut need: HashSet<String> = wanted_hashes
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let mut found = HashMap::new();
    if need.is_empty() {
        return found;
    }

    let mut search_roots = vec![dirs.instances.clone()];
    if let Ok(appdata) = std::env::var("APPDATA") {
        let base = std::path::PathBuf::from(appdata);
        for sub in [
            ".minecraft\\mods",
            ".minecraft\\resourcepacks",
            ".minecraft\\shaderpacks",
            "PrismLauncher\\instances",
            "MultiMC\\instances",
            "ModrinthApp\\profiles",
            "com.modrinth.theseus\\profiles",
        ] {
            search_roots.push(base.join(sub));
        }
    }
    if let Ok(up) = std::env::var("USERPROFILE") {
        search_roots.push(std::path::PathBuf::from(up).join("curseforge\\minecraft\\Instances"));
    }

    let exclude_profile = exclude_mc_dir.parent().unwrap_or(exclude_mc_dir);
    for p in collect_files_in_dirs(&search_roots, Some(exclude_profile)) {
        if need.is_empty() {
            break;
        }
        let ext_ok = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("jar") || e.eq_ignore_ascii_case("zip"))
            .unwrap_or(false);
        if !ext_ok {
            continue;
        }
        let size_ok = fs::metadata(&p).map(|m| m.len() <= 150 * 1024 * 1024).unwrap_or(false);
        if !size_ok {
            continue;
        }
        if let Ok(h) = sha1_file(&p) {
            let low = h.to_ascii_lowercase();
            if need.remove(&low) {
                found.insert(low, p);
            }
        }
    }
    found
}

fn match_and_install_pending_files(
    mc_dir: &Path,
    candidate_files: &[std::path::PathBuf],
    recent_hashes_only: bool,
    _preferred_file_id: Option<u64>,
) -> Result<CollectPendingResp, String> {
    let pending = load_pending_cf(mc_dir);
    if pending.is_empty() {
        return Ok(CollectPendingResp {
            collected: 0,
            remaining: Vec::new(),
        });
    }

    let clean_files: Vec<std::path::PathBuf> = candidate_files
        .iter()
        .filter(|p| p.is_file())
        .filter(|p| {
            let low = p
                .file_name()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            !low.ends_with(".crdownload")
                && !low.ends_with(".part")
                && !low.ends_with(".tmp")
                && !low.ends_with(".opdownload")
        })
        .cloned()
        .collect();

    let mut meta = HashMap::new();
    let mut sha_cache: HashMap<std::path::PathBuf, String> = HashMap::new();
    let mut remaining = Vec::new();
    let mut collected = 0usize;

    for item in pending {
        let want_name = item.file_name.to_ascii_lowercase();
        let want_safe = sanitize_filename(&item.file_name).to_ascii_lowercase();
        let mut matched: Option<std::path::PathBuf> = clean_files
            .iter()
            .find(|p| {
                let n = p.file_name().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                matches_downloaded_filename(&n, &want_name) || matches_downloaded_filename(&n, &want_safe)
            })
            .cloned();

        // A matching filename is not sufficient when CurseForge supplied a hash.
        if let (Some(path), Some(expected)) = (&matched, &item.sha1) {
            if !sha1_file(path).map(|got| got.eq_ignore_ascii_case(expected)).unwrap_or(false) { matched = None; }
        }
        if matched.is_none() {
            if let Some(ref want_sha) = item.sha1 {
                for p in &clean_files {
                    let ext_ok = p
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("jar") || e.eq_ignore_ascii_case("zip"))
                        .unwrap_or(false);
                    if !ext_ok {
                        continue;
                    }
                    let Ok(md) = fs::metadata(p) else {
                        continue;
                    };
                    if md.len() > 150 * 1024 * 1024 {
                        continue;
                    }
                    if recent_hashes_only {
                        let is_recent = md
                            .modified()
                            .ok()
                            .and_then(|t| t.elapsed().ok())
                            .map(|d| d.as_secs() <= 3 * 3600)
                            .unwrap_or(false);
                        if !is_recent {
                            continue;
                        }
                    }
                    let got_sha = if let Some(cached) = sha_cache.get(p) {
                        cached.clone()
                    } else if let Ok(h) = sha1_file(p) {
                        sha_cache.insert(p.clone(), h.clone());
                        h
                    } else {
                        continue;
                    };
                    if got_sha.eq_ignore_ascii_case(want_sha) {
                        matched = Some(p.clone());
                        break;
                    }
                }
            }
        }

        if let Some(src_path) = matched {
            let safe_fname = sanitize_filename(&item.file_name);
            let dst_dir = mc_dir.join(&item.subdir);
            let _ = fs::create_dir_all(&dst_dir);
            let dst = dst_dir.join(&safe_fname);
            if fs::copy(&src_path, &dst).is_ok() {
                collected += 1;
                if item.subdir == "mods" {
                    meta.insert(
                        safe_fname,
                        InstalledModMeta {
                            source: Some(CatalogProvider::CurseForge),
                            project_id: Some(item.project_id.to_string()),
                            slug: if item.slug.is_empty() { None } else { Some(item.slug.clone()) },
                            title: Some(item.mod_name.clone()),
                            version_id: Some(item.file_id.to_string()),
                            version_number: None,
                            server_side: None,
                            client_side: None,
                            icon_url: None,
                            side_override: None,
                            ..Default::default()
                        },
                    );
                }
                continue;
            }
        }
        remaining.push(item);
    }

    merge_content_meta(mc_dir, meta)?;
    save_pending_cf(mc_dir, &remaining);
    Ok(CollectPendingResp { collected, remaining })
}

/// Scans the user's Downloads folder for manually downloaded CurseForge files matching pending items
/// by exact filename (including `(1)` browser copies) or SHA-1 hash, and copies them into the instance.
pub fn collect_pending_cf_from_downloads(
    mc_dir: &Path,
    recent_hashes_only: bool,
) -> Result<CollectPendingResp, String> {
    if load_pending_cf(mc_dir).is_empty() {
        return Ok(CollectPendingResp {
            collected: 0,
            remaining: Vec::new(),
        });
    }

    let mut download_files: Vec<std::path::PathBuf> = Vec::new();
    for dir in candidate_download_dirs() {
        if let Ok(rd) = fs::read_dir(&dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                if p.is_file() {
                    download_files.push(p);
                } else if p.is_dir() {
                    if let Ok(sub_rd) = fs::read_dir(&p) {
                        for sub_ent in sub_rd.flatten() {
                            let sp = sub_ent.path();
                            if sp.is_file() {
                                download_files.push(sp);
                            }
                        }
                    }
                }
            }
        }
    }

    match_and_install_pending_files(mc_dir, &download_files, recent_hashes_only, None)
}

/// Imports arbitrary local files (from Drag & Drop or an embedded WebView download) into pending CurseForge slots.
pub fn import_paths_for_pending_cf(
    mc_dir: &Path,
    paths: &[std::path::PathBuf],
    preferred_file_id: Option<u64>,
) -> Result<CollectPendingResp, String> {
    match_and_install_pending_files(mc_dir, paths, false, preferred_file_id)
}

#[cfg(test)]
mod pending_webview_tests {
    use super::*;

    fn item() -> PendingCfFile {
        PendingCfFile {
            project_id: 1, file_id: 2, mod_name: "Example".into(), slug: "example".into(),
            file_name: "example.zip".into(), sha1: Some("a94a8fe5ccb19ba61c4c0873d391e987982fbbd3".into()),
            subdir: "resourcepacks".into(), page_url: "https://www.curseforge.com/minecraft/texture-packs/example/files/2".into(),
            download_url: "https://www.curseforge.com/api/v1/mods/1/files/2/download".into(),
        }
    }

    #[test]
    fn webview_does_not_install_unrelated_or_corrupt_downloads() {
        let dir = tempfile::tempdir().unwrap();
        save_pending_cf(dir.path(), &[item()]);
        let wrong = dir.path().join("example.zip");
        fs::write(&wrong, b"wrong").unwrap();
        let res = import_paths_for_pending_cf(dir.path(), &[wrong.clone()], Some(2)).unwrap();
        assert_eq!(res.collected, 0);
        assert_eq!(res.remaining.len(), 1);
        assert!(!dir.path().join("resourcepacks/example.zip").exists());
        assert!(wrong.exists());
        fs::write(&wrong, b"test").unwrap();
        let res = import_paths_for_pending_cf(dir.path(), &[wrong], Some(2)).unwrap();
        assert_eq!(res.collected, 1);
        assert!(res.remaining.is_empty());
        assert_eq!(fs::read(dir.path().join("resourcepacks/example.zip")).unwrap(), b"test");
    }
}

/// Delete only the exact catalog file the user reviewed, never a title/slug match.
pub fn delete_catalog_file(root: &Path, project_type: &str, file: &str, hash: &str, provider: CatalogProvider, project_id: &str) -> Result<(), String> {
    if !matches!(project_type, "mod" | "plugin" | "shader" | "resourcepack" | "datapack") || sanitize_filename(file) != file {
        return Err("Недопустимое имя файла или тип контента".into());
    }
    let meta = read_content_meta(root)?;
    let record = meta.get(file.strip_suffix(".disabled").unwrap_or(file)).or_else(|| meta.get(file)).ok_or("Проект файла не определён")?;
    let decimal = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let saved_provider = record.source.unwrap_or_else(|| {
        if record.client_side.is_some() || record.server_side.is_some() { CatalogProvider::Modrinth }
        else if record.project_id.as_deref().is_some_and(decimal) && record.version_id.as_deref().map_or(true, decimal) { CatalogProvider::CurseForge }
        else { CatalogProvider::Modrinth }
    });
    if record.project_id.as_deref() != Some(project_id) || saved_provider != provider {
        return Err("Проект файла изменился. Обновите каталог.".into());
    }
    let path = root.join(content_subdir(project_type)).join(file);
    let info = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
    if !info.file_type().is_file() || super::fs_ops::is_link(&info) { return Err("Недопустимый файл".into()); }
    if hash.len() != 40 || !sha1_file(&path)?.eq_ignore_ascii_case(hash) {
        return Err("Файл изменился. Обновите каталог перед удалением.".into());
    }
    fs::remove_file(path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod version_metadata_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_release_date_channel_and_dependencies_from_both_providers() {
        let mr = parse_version_obj(json!({
            "id": "v1", "name": "Release", "version_number": "1.2.3",
            "date_published": "2026-12-25T12:00:00Z", "version_type": "release",
            "loaders": ["fabric"], "game_versions": ["1.21.4"],
            "files": [{ "primary": true, "url": "https://cdn.example/a.jar", "filename": "a.jar", "hashes": { "sha1": "abc" } }],
            "dependencies": [{ "project_id": "fabric-api", "dependency_type": "required" }]
        })).unwrap();
        assert_eq!(mr.date_published.as_deref(), Some("2026-12-25T12:00:00Z"));
        assert_eq!(mr.version_type.as_deref(), Some("release"));
        assert_eq!(mr.dependencies[0].dependency_type, "required");

        let cf = parse_cf_file(&json!({
            "id": 7, "fileName": "b.jar", "displayName": "Beta",
            "releaseType": 2, "fileDate": "2026-12-20T12:00:00Z",
            "gameVersions": ["1.21.4", "Fabric"],
            "dependencies": [{ "modId": 9, "relationType": 3 }, { "modId": 10, "relationType": 5 }]
        })).unwrap();
        assert_eq!(cf.version_type.as_deref(), Some("beta"));
        assert_eq!(cf.date_published.as_deref(), Some("2026-12-20T12:00:00Z"));
        assert_eq!(cf.dependencies.iter().filter(|d| d.dependency_type == "required").count(), 1);
        assert_eq!(cf.dependencies.iter().filter(|d| d.dependency_type == "incompatible").count(), 1);
    }
}
