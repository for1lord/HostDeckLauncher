use crate::core::catalog::{
    fetch_curseforge_files_batch, fetch_curseforge_mods_batch, fetch_modrinth_versions_by_hashes,
    find_local_files_by_sha1, load_content_meta, parse_cf_file, resolve_github_release_fallback,
    resolve_modrinth_fallback, sanitize_filename, save_content_meta, save_pending_cf,
    InstalledModMeta, PendingCfFile,
};
use crate::core::dirs::{sanitize_id, AppDirs};
use crate::core::fs_ops::sha1_file;
use crate::core::java::emit_progress;
use crate::core::mc_meta::download_file_verified;
use crate::models::{Instance, LoaderKind};
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use tauri::AppHandle;
use uuid::Uuid;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MrpackIndex {
    name: Option<String>,
    dependencies: std::collections::HashMap<String, String>,
    files: Vec<MrpackFile>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MrpackFile {
    path: String,
    hashes: std::collections::HashMap<String, String>,
    downloads: Vec<String>,
    env: Option<MrpackEnv>,
}

#[derive(Debug, Deserialize)]
struct MrpackEnv {
    client: Option<String>,
    server: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub instance: Instance,
    pub downloaded_files: usize,
    pub skipped_warnings: Vec<String>,
}

fn safe_rel_path(raw: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in Path::new(raw).components() {
        if let Component::Normal(s) = c {
            let st = s.to_string_lossy();
            if st != "." && st != ".." && !st.is_empty() {
                out.push(s);
            }
        }
    }
    if out.as_os_str().is_empty() { None } else { Some(out) }
}

pub async fn import_archive_as_instance(
    app: Option<&AppHandle>,
    dirs: &AppDirs,
    archive_path: &Path,
    custom_name: Option<&str>,
    default_ram_mb: u32,
    default_cpu_limit: u32,
    curseforge_api_key: Option<&str>,
) -> Result<ImportReport, String> {
    let f = File::open(archive_path).map_err(|e| format!("Не открыть архив: {e}"))?;
    let mut za = ZipArchive::new(f).map_err(|e| format!("Некорректный ZIP/MRPACK: {e}"))?;

    if za.by_name("modrinth.index.json").is_ok() {
        drop(za);
        return import_mrpack(app, dirs, archive_path, custom_name, default_ram_mb, default_cpu_limit).await;
    }
    if za.by_name("manifest.json").is_ok() {
        drop(za);
        return import_curseforge_zip(
            app,
            dirs,
            archive_path,
            custom_name,
            default_ram_mb,
            default_cpu_limit,
            curseforge_api_key,
        )
        .await;
    }
    if za.by_name("mmc-pack.json").is_ok() {
        drop(za);
        return import_prism_zip(dirs, archive_path, custom_name, default_ram_mb, default_cpu_limit);
    }

    Err("Неподдерживаемый формат сборки (ожидается .mrpack, CurseForge manifest.json или Prism mmc-pack.json)".to_owned())
}

async fn import_mrpack(
    app: Option<&AppHandle>,
    dirs: &AppDirs,
    mrpack_path: &Path,
    custom_name: Option<&str>,
    default_ram_mb: u32,
    default_cpu_limit: u32,
) -> Result<ImportReport, String> {
    let f = File::open(mrpack_path).map_err(|e| e.to_string())?;
    let mut za = ZipArchive::new(f).map_err(|e| e.to_string())?;

    let mut idx_str = String::new();
    za.by_name("modrinth.index.json")
        .map_err(|_| "Нет modrinth.index.json")?
        .read_to_string(&mut idx_str)
        .map_err(|e| e.to_string())?;
    let idx: MrpackIndex = serde_json::from_str(&idx_str).map_err(|e| format!("Ошибка JSON mrpack: {e}"))?;

    let mc_ver = idx
        .dependencies
        .get("minecraft")
        .cloned()
        .ok_or("В сборке не указана версия minecraft")?;
    let (loader, loader_ver) = if let Some(v) = idx.dependencies.get("fabric-loader") {
        (LoaderKind::Fabric, Some(v.clone()))
    } else if let Some(v) = idx.dependencies.get("quilt-loader") {
        (LoaderKind::Quilt, Some(v.clone()))
    } else if let Some(v) = idx.dependencies.get("neoforge") {
        (LoaderKind::NeoForge, Some(v.clone()))
    } else if let Some(v) = idx.dependencies.get("forge") {
        (LoaderKind::Forge, Some(v.clone()))
    } else {
        (LoaderKind::Vanilla, None)
    };

    let inst_name = custom_name
        .filter(|s| !s.trim().is_empty())
        .or(idx.name.as_deref())
        .unwrap_or("Modrinth Pack")
        .to_owned();
    let inst_id = format!("{}-{}", sanitize_id(&inst_name), &Uuid::new_v4().simple().to_string()[..6]);
    let mc_dir = dirs.instance_mc_dir(&inst_id);
    fs::create_dir_all(&mc_dir).map_err(|e| e.to_string())?;

    // Extract overrides/ and client-overrides/
    for i in 0..za.len() {
        let mut ent = za.by_index(i).map_err(|e| e.to_string())?;
        let name = ent.name().replace('\\', "/");
        if ent.is_dir() {
            continue;
        }
        let rel_opt = name
            .strip_prefix("overrides/")
            .or_else(|| name.strip_prefix("client-overrides/"))
            .and_then(safe_rel_path);
        if let Some(rel) = rel_opt {
            let dst = mc_dir.join(rel);
            if let Some(p) = dst.parent() {
                let _ = fs::create_dir_all(p);
            }
            let mut out = File::create(&dst).map_err(|e| e.to_string())?;
            std::io::copy(&mut ent, &mut out).map_err(|e| e.to_string())?;
        }
    }

    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let mut meta = load_content_meta(&mc_dir);
    let mut dl_items = Vec::new();
    for mf in &idx.files {
        if mf.env.as_ref().and_then(|e| e.client.as_deref()) == Some("unsupported") {
            continue;
        }
        let Some(rel) = safe_rel_path(&mf.path) else { continue; };
        let Some(url) = mf.downloads.first() else { continue; };
        let dst = mc_dir.join(&rel);
        let sha1 = mf.hashes.get("sha1").cloned();
        if let Some(fname) = rel.file_name().map(|s| s.to_string_lossy().into_owned()) {
            meta.insert(
                fname,
                InstalledModMeta {
                    server_side: mf.env.as_ref().and_then(|e| e.server.clone()),
                    client_side: mf.env.as_ref().and_then(|e| e.client.clone()),
                    ..Default::default()
                },
            );
        }
        dl_items.push((url.clone(), dst, sha1));
    }

    let total = dl_items.len() as u64;
    let done = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let mut warnings = Vec::new();
    let results: Vec<Result<(), String>> = stream::iter(dl_items)
        .map(|(url, dst, sha1)| {
            let c = &client;
            let d = std::sync::Arc::clone(&done);
            async move {
                let r = download_file_verified(c, &url, &dst, sha1.as_deref()).await;
                let cur = d.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                if cur % 5 == 0 || cur == total {
                    emit_progress(app, "mrpack", &format!("Модпак: {cur}/{total}"), cur, total, false, None);
                }
                r
            }
        })
        .buffer_unordered(12)
        .collect()
        .await;

    let mut ok_cnt = 0usize;
    for r in results {
        match r {
            Ok(_) => ok_cnt += 1,
            Err(e) => warnings.push(e),
        }
    }
    save_content_meta(&mc_dir, &meta);
    emit_progress(app, "mrpack", "Импорт завершён", total, total, true, None);

    Ok(ImportReport {
        instance: Instance {
            id: inst_id,
            name: inst_name,
            mc_version: mc_ver,
            loader,
            loader_version: loader_ver,
            ram_mb: default_ram_mb.clamp(512, 32768),
            jvm_args: String::new(),
            width: 1280,
            height: 720,
            cpu_limit: default_cpu_limit.clamp(15, 100),
            java_path: None,
            companion_server_id: None,
            companion_mod_enabled: false,
            status: "stopped".to_owned(),
            last_played: None,
            play_time_sec: 0,
            icon: None,
        },
        downloaded_files: ok_cnt,
        skipped_warnings: warnings,
    })
}

pub fn export_instance_mrpack(dirs: &AppDirs, inst: &Instance, dst_path: &Path) -> Result<String, String> {
    let mc_dir = dirs.instance_mc_dir(&inst.id);
    if !mc_dir.is_dir() {
        return Err("Папка инстанса не найдена".to_owned());
    }
    let mut deps = serde_json::Map::new();
    deps.insert("minecraft".into(), json!(inst.mc_version));
    match inst.loader {
        LoaderKind::Fabric => {
            if let Some(ref v) = inst.loader_version {
                deps.insert("fabric-loader".into(), json!(v));
            }
        }
        LoaderKind::Quilt => {
            if let Some(ref v) = inst.loader_version {
                deps.insert("quilt-loader".into(), json!(v));
            }
        }
        LoaderKind::NeoForge => {
            if let Some(ref v) = inst.loader_version {
                deps.insert("neoforge".into(), json!(v));
            }
        }
        LoaderKind::Forge => {
            if let Some(ref v) = inst.loader_version {
                deps.insert("forge".into(), json!(v));
            }
        }
        LoaderKind::Vanilla => {}
    }

    let index_json = json!({
        "formatVersion": 1,
        "game": "minecraft",
        "versionId": "1.0.0",
        "name": inst.name,
        "dependencies": deps,
        "files": []
    });

    let f = File::create(dst_path).map_err(|e| e.to_string())?;
    let mut zw = ZipWriter::new(f);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zw.start_file("modrinth.index.json", opts).map_err(|e| e.to_string())?;
    zw.write_all(serde_json::to_string_pretty(&index_json).unwrap().as_bytes())
        .map_err(|e| e.to_string())?;

    for folder in ["mods", "config", "resourcepacks", "shaderpacks"] {
        let root = mc_dir.join(folder);
        if !root.is_dir() {
            continue;
        }
        for ent in WalkDir::new(&root).into_iter().filter_map(|e| e.ok()) {
            if !ent.file_type().is_file() {
                continue;
            }
            if let Ok(rel) = ent.path().strip_prefix(&mc_dir) {
                let zip_name = format!("overrides/{}", rel.to_string_lossy().replace('\\', "/"));
                if zw.start_file(zip_name, opts).is_ok() {
                    if let Ok(mut src) = File::open(ent.path()) {
                        let _ = std::io::copy(&mut src, &mut zw);
                    }
                }
            }
        }
    }
    zw.finish().map_err(|e| e.to_string())?;
    Ok(dst_path.to_string_lossy().into_owned())
}

async fn import_curseforge_zip(
    app: Option<&AppHandle>,
    dirs: &AppDirs,
    zip_path: &Path,
    custom_name: Option<&str>,
    default_ram_mb: u32,
    default_cpu_limit: u32,
    curseforge_api_key: Option<&str>,
) -> Result<ImportReport, String> {
    let f = File::open(zip_path).map_err(|e| e.to_string())?;
    let mut za = ZipArchive::new(f).map_err(|e| e.to_string())?;
    let mut man_str = String::new();
    za.by_name("manifest.json")
        .map_err(|_| "Нет manifest.json")?
        .read_to_string(&mut man_str)
        .map_err(|e| e.to_string())?;
    let man: Value = serde_json::from_str(&man_str).map_err(|e| format!("Ошибка manifest.json: {e}"))?;

    let mc_ver = man
        .pointer("/minecraft/version")
        .and_then(|v| v.as_str())
        .unwrap_or("1.20.1")
        .to_owned();
    let mut loader = LoaderKind::Vanilla;
    let mut loader_ver = None;
    if let Some(arr) = man.pointer("/minecraft/modLoaders").and_then(|v| v.as_array()) {
        for ml in arr {
            if let Some(id) = ml.get("id").and_then(|v| v.as_str()) {
                if let Some(v) = id.strip_prefix("fabric-") {
                    loader = LoaderKind::Fabric;
                    loader_ver = Some(v.to_owned());
                    break;
                } else if let Some(v) = id.strip_prefix("quilt-") {
                    loader = LoaderKind::Quilt;
                    loader_ver = Some(v.to_owned());
                    break;
                } else if let Some(v) = id.strip_prefix("neoforge-") {
                    loader = LoaderKind::NeoForge;
                    loader_ver = Some(v.to_owned());
                    break;
                } else if let Some(v) = id.strip_prefix("forge-") {
                    loader = LoaderKind::Forge;
                    loader_ver = Some(v.to_owned());
                    break;
                }
            }
        }
    }

    let inst_name = custom_name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| man.get("name").and_then(|v| v.as_str()))
        .unwrap_or("CurseForge Pack")
        .to_owned();
    let inst_id = format!("{}-{}", sanitize_id(&inst_name), &Uuid::new_v4().simple().to_string()[..6]);
    let mc_dir = dirs.instance_mc_dir(&inst_id);
    fs::create_dir_all(&mc_dir).map_err(|e| e.to_string())?;

    let overrides_prefix = format!("{}/", man.get("overrides").and_then(|v| v.as_str()).unwrap_or("overrides"));
    for i in 0..za.len() {
        let mut ent = za.by_index(i).map_err(|e| e.to_string())?;
        let name = ent.name().replace('\\', "/");
        if ent.is_dir() {
            continue;
        }
        if let Some(rel) = name.strip_prefix(&overrides_prefix).and_then(safe_rel_path) {
            let dst = mc_dir.join(rel);
            if let Some(p) = dst.parent() {
                let _ = fs::create_dir_all(p);
            }
            let mut out = File::create(&dst).map_err(|e| e.to_string())?;
            std::io::copy(&mut ent, &mut out).map_err(|e| e.to_string())?;
        }
    }
    drop(za);

    let file_entries: Vec<(u64, u64)> = man
        .get("files")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter(|entry| entry.get("required").and_then(|b| b.as_bool()).unwrap_or(true))
        .filter_map(|entry| {
            let pid = entry.get("projectID").and_then(|v| v.as_u64())?;
            let fid = entry.get("fileID").and_then(|v| v.as_u64())?;
            Some((pid, fid))
        })
        .collect();

    let mut downloaded_files = 0usize;
    let mut warnings = Vec::new();
    let cf_key = curseforge_api_key.map(str::trim).filter(|k| !k.is_empty());

    if !file_entries.is_empty() {
        if let Some(key) = cf_key {
            emit_progress(
                app,
                "cfpack",
                &format!("Запрос списка файлов CurseForge ({})...", file_entries.len()),
                0,
                file_entries.len() as u64,
                false,
                None,
            );
            let fids: Vec<u64> = file_entries.iter().map(|&(_, fid)| fid).collect();
            match fetch_curseforge_files_batch(key, &fids).await {
                Ok(resolved) => {
                    let client = reqwest::Client::builder()
                        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
                        .build()
                        .map_err(|e| e.to_string())?;
                    let mut meta = load_content_meta(&mc_dir);
                    let mut dl_items = Vec::new();
                    let mut pending_cf: Vec<PendingCfFile> = Vec::new();

                    struct RestrictedCfEntry {
                        pid: u64,
                        fid: u64,
                        cv: crate::core::catalog::CatalogVersion,
                        safe_fname: String,
                        sub: &'static str,
                        modrinth_type: Option<&'static str>,
                    }
                    let mut restricted = Vec::new();

                    for (pid, fid) in &file_entries {
                        let Some(fval) = resolved.get(fid) else {
                            warnings.push(format!("Файл CurseForge #{fid} (project #{pid}) не найден"));
                            continue;
                        };
                        let Some(cv) = parse_cf_file(fval) else {
                            continue;
                        };
                        let safe_fname = sanitize_filename(&cv.file_name);
                        let sub = classify_cf_pack_file(fval, &safe_fname);
                        if cv.url.is_empty() {
                            let mr_type = match sub {
                                "mods" => Some("mod"),
                                "resourcepacks" => Some("resourcepack"),
                                "shaderpacks" => Some("shader"),
                                _ => None,
                            };
                            restricted.push(RestrictedCfEntry {
                                pid: *pid,
                                fid: *fid,
                                cv,
                                safe_fname,
                                sub,
                                modrinth_type: mr_type,
                            });
                            continue;
                        }
                        let dst_dir = mc_dir.join(sub);
                        let _ = fs::create_dir_all(&dst_dir);
                        let dst = dst_dir.join(&safe_fname);
                        meta.insert(
                            safe_fname,
                            InstalledModMeta {
                                project_id: Some(pid.to_string()),
                                version_id: Some(fid.to_string()),
                                version_number: Some(cv.version_number.clone()),
                                title: Some(cv.name.clone()),
                                ..Default::default()
                            },
                        );
                        dl_items.push((cv.url, dst, cv.sha1, cv.file_name));
                    }

                    if !restricted.is_empty() {
                        emit_progress(
                            app,
                            "cfpack",
                            &format!("Поиск зеркал Modrinth для {} модов...", restricted.len()),
                            0,
                            file_entries.len() as u64,
                            false,
                            None,
                        );
                        let pids: Vec<u64> = restricted.iter().map(|r| r.pid).collect();
                        let cf_mods_meta = fetch_curseforge_mods_batch(key, &pids).await.unwrap_or_default();
                        let hashes: Vec<String> = restricted
                            .iter()
                            .filter_map(|r| r.cv.sha1.clone())
                            .collect();
                        let mr_by_hash = fetch_modrinth_versions_by_hashes(&client, &hashes).await;

                        // Fallback search concurrently for those not matched by batch SHA-1
                        let mut search_targets: Vec<usize> = Vec::new();
                        let mut resolved_mr: Vec<Option<crate::core::catalog::ModrinthMatch>> =
                            vec![None; restricted.len()];
                        for (idx, r) in restricted.iter().enumerate() {
                            if let Some(ref h) = r.cv.sha1 {
                                if let Some(m) = mr_by_hash.get(&h.to_ascii_lowercase()) {
                                    resolved_mr[idx] = Some(m.clone());
                                    continue;
                                }
                            }
                            search_targets.push(idx);
                        }

                        if !search_targets.is_empty() {
                            let mc_ver_ref = &mc_ver;
                            let loader_str = loader.as_str();
                            let client_ref = &client;
                            let cf_meta_ref = &cf_mods_meta;
                            let res_ref = &restricted;
                            let found_list: Vec<(usize, Option<crate::core::catalog::ModrinthMatch>)> =
                                stream::iter(search_targets)
                                    .map(|idx| async move {
                                        let r = &res_ref[idx];
                                        let m_info = cf_meta_ref.get(&r.pid);
                                        let cf_slug = m_info.and_then(|v| v["slug"].as_str());
                                        let mod_name = m_info.and_then(|v| v["name"].as_str());
                                        let src_url = m_info.and_then(|v| v.pointer("/links/sourceUrl")).and_then(|u| u.as_str());
                                        let web_url = m_info.and_then(|v| v.pointer("/links/websiteUrl")).and_then(|u| u.as_str());
                                        let mut m = resolve_modrinth_fallback(
                                            client_ref,
                                            None, // already checked in batch
                                            cf_slug,
                                            mod_name,
                                            &r.cv.file_name,
                                            mc_ver_ref,
                                            loader_str,
                                            r.modrinth_type,
                                        )
                                        .await;
                                        if m.is_none() {
                                            m = resolve_github_release_fallback(
                                                client_ref,
                                                src_url,
                                                web_url,
                                                &r.cv.file_name,
                                                mc_ver_ref,
                                                loader_str,
                                                if r.sub == "mods" { Some(".jar") } else { None },
                                            )
                                            .await;
                                        }
                                        (idx, m)
                                    })
                                    .buffer_unordered(6)
                                    .collect()
                                    .await;
                            for (idx, m) in found_list {
                                resolved_mr[idx] = m;
                            }
                        }

                        let unmatched_hashes: Vec<String> = restricted
                            .iter()
                            .enumerate()
                            .filter(|(idx, _)| resolved_mr[*idx].is_none())
                            .filter_map(|(_, r)| r.cv.sha1.clone())
                            .collect();
                        let local_by_sha = if unmatched_hashes.is_empty() {
                            std::collections::HashMap::new()
                        } else {
                            let dirs_c = dirs.clone();
                            let mc_c = mc_dir.clone();
                            tokio::task::spawn_blocking(move || {
                                find_local_files_by_sha1(&dirs_c, &mc_c, &unmatched_hashes)
                            })
                            .await
                            .unwrap_or_default()
                        };

                        for (idx, r) in restricted.into_iter().enumerate() {
                            let m_info = cf_mods_meta.get(&r.pid);
                            let cf_slug = m_info
                                .and_then(|v| v["slug"].as_str())
                                .unwrap_or_default()
                                .to_owned();
                            let mod_title = m_info
                                .and_then(|v| v["name"].as_str())
                                .unwrap_or(&r.cv.name)
                                .to_owned();
                            if let Some(mr) = resolved_mr[idx].take() {
                                let mr_fname = mr
                                    .file_name
                                    .as_deref()
                                    .map(sanitize_filename)
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| r.safe_fname.clone());
                                let dst_dir = mc_dir.join(r.sub);
                                let _ = fs::create_dir_all(&dst_dir);
                                let dst = dst_dir.join(&mr_fname);
                                meta.insert(
                                    mr_fname.clone(),
                                    InstalledModMeta {
                                        project_id: mr.project_id.or_else(|| Some(r.pid.to_string())),
                                        version_id: mr.version_id.or_else(|| Some(r.fid.to_string())),
                                        version_number: Some(r.cv.version_number.clone()),
                                        title: Some(mod_title),
                                        ..Default::default()
                                    },
                                );
                                dl_items.push((mr.url, dst, mr.sha1, mr_fname));
                            } else if let Some(local_src) = r
                                .cv
                                .sha1
                                .as_ref()
                                .and_then(|h| local_by_sha.get(&h.to_ascii_lowercase()))
                            {
                                let dst_dir = mc_dir.join(r.sub);
                                let _ = fs::create_dir_all(&dst_dir);
                                let dst = dst_dir.join(&r.safe_fname);
                                if fs::copy(local_src, &dst).is_ok() {
                                    downloaded_files += 1;
                                    if r.sub == "mods" {
                                        meta.insert(
                                            r.safe_fname.clone(),
                                            InstalledModMeta {
                                                project_id: Some(r.pid.to_string()),
                                                slug: if cf_slug.is_empty() { None } else { Some(cf_slug) },
                                                title: Some(mod_title),
                                                version_id: Some(r.fid.to_string()),
                                                version_number: Some(r.cv.version_number.clone()),
                                                ..Default::default()
                                            },
                                        );
                                    }
                                    continue;
                                }
                            } else {
                                let base_web = m_info
                                    .and_then(|v| v.pointer("/links/websiteUrl"))
                                    .and_then(|u| u.as_str())
                                    .map(|s| s.trim_end_matches('/').to_owned())
                                    .unwrap_or_else(|| {
                                        if cf_slug.is_empty() {
                                            format!("https://www.curseforge.com/minecraft/mc-mods/search?search={}", r.pid)
                                        } else {
                                            format!("https://www.curseforge.com/minecraft/mc-mods/{cf_slug}")
                                        }
                                    });
                                let page_url = if base_web.contains("/search?") {
                                    base_web
                                } else {
                                    format!("{base_web}/files/{}", r.fid)
                                };
                                let download_url = format!(
                                    "https://www.curseforge.com/api/v1/mods/{}/files/{}/download",
                                    r.pid, r.fid
                                );
                                warnings.push(format!(
                                    "{}: автор отключил API-скачивание и файл не найден на Modrinth (можно скачать вручную с CurseForge)",
                                    r.cv.file_name
                                ));
                                pending_cf.push(PendingCfFile {
                                    project_id: r.pid,
                                    file_id: r.fid,
                                    mod_name: mod_title,
                                    slug: cf_slug,
                                    file_name: r.cv.file_name,
                                    sha1: r.cv.sha1,
                                    subdir: r.sub.to_owned(),
                                    page_url,
                                    download_url,
                                });
                            }
                        }
                    }
                    save_pending_cf(&mc_dir, &pending_cf);

                    let total = dl_items.len() as u64;
                    let done = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
                    let results: Vec<Result<(), String>> = stream::iter(dl_items)
                        .map(|(url, dst, sha1, label)| {
                            let c = &client;
                            let d = std::sync::Arc::clone(&done);
                            async move {
                                let r = download_file_verified(c, &url, &dst, sha1.as_deref())
                                    .await
                                    .map_err(|e| format!("{label}: {e}"));
                                let cur = d.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                                if cur % 5 == 0 || cur == total {
                                    emit_progress(
                                        app,
                                        "cfpack",
                                        &format!("Сборка CurseForge: {cur}/{total}"),
                                        cur,
                                        total,
                                        false,
                                        None,
                                    );
                                }
                                r
                            }
                        })
                        .buffer_unordered(8)
                        .collect()
                        .await;

                    for r in results {
                        match r {
                            Ok(_) => downloaded_files += 1,
                            Err(e) => warnings.push(e),
                        }
                    }
                    save_content_meta(&mc_dir, &meta);
                    emit_progress(app, "cfpack", "Сборка CurseForge установлена", total, total, true, None);
                }
                Err(e) => {
                    warnings.push(format!("Не удалось получить файлы CurseForge: {e}"));
                }
            }
        } else {
            warnings.push(format!(
                "В manifest.json указано {} модов CurseForge. Укажите API-ключ CurseForge в разделе «Лаунчер» и повторите импорт, чтобы скачать все моды автоматически.",
                file_entries.len()
            ));
        }
    }

    Ok(ImportReport {
        instance: Instance {
            id: inst_id,
            name: inst_name,
            mc_version: mc_ver,
            loader,
            loader_version: loader_ver,
            ram_mb: default_ram_mb.clamp(512, 32768),
            jvm_args: String::new(),
            width: 1280,
            height: 720,
            cpu_limit: default_cpu_limit.clamp(15, 100),
            java_path: None,
            companion_server_id: None,
            companion_mod_enabled: false,
            status: "stopped".to_owned(),
            last_played: None,
            play_time_sec: 0,
            icon: None,
        },
        downloaded_files,
        skipped_warnings: warnings,
    })
}

fn classify_cf_pack_file(fval: &Value, file_name: &str) -> &'static str {
    let low = file_name.to_ascii_lowercase();
    if low.ends_with(".jar") {
        return "mods";
    }
    if low.ends_with(".zip") {
        let modules: Vec<String> = fval["modules"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["name"].as_str().map(|s| s.to_ascii_lowercase()))
            .collect();
        if modules.iter().any(|m| m == "shaders" || m == "shader.properties") {
            return "shaderpacks";
        }
        if modules.iter().any(|m| m == "pack.mcmeta")
            && !modules.iter().any(|m| m == "meta-inf" || m == "fabric.mod.json")
        {
            return "resourcepacks";
        }
        return "resourcepacks";
    }
    "mods"
}

fn import_prism_zip(
    dirs: &AppDirs,
    zip_path: &Path,
    custom_name: Option<&str>,
    default_ram_mb: u32,
    default_cpu_limit: u32,
) -> Result<ImportReport, String> {
    let f = File::open(zip_path).map_err(|e| e.to_string())?;
    let mut za = ZipArchive::new(f).map_err(|e| e.to_string())?;
    let mut pack_str = String::new();
    za.by_name("mmc-pack.json")
        .map_err(|_| "Нет mmc-pack.json")?
        .read_to_string(&mut pack_str)
        .map_err(|e| e.to_string())?;
    let pack: Value = serde_json::from_str(&pack_str).map_err(|e| e.to_string())?;

    let mut mc_ver = "1.20.1".to_owned();
    let mut loader = LoaderKind::Vanilla;
    let mut loader_ver = None;

    if let Some(comps) = pack.get("components").and_then(|v| v.as_array()) {
        for c in comps {
            let uid = c.get("uid").and_then(|v| v.as_str()).unwrap_or("");
            let ver = c.get("version").and_then(|v| v.as_str()).map(|s| s.to_owned());
            match uid {
                "net.minecraft" => {
                    if let Some(v) = ver { mc_ver = v; }
                }
                "net.fabricmc.fabric-loader" => {
                    loader = LoaderKind::Fabric;
                    loader_ver = ver;
                }
                "org.quiltmc.quilt-loader" => {
                    loader = LoaderKind::Quilt;
                    loader_ver = ver;
                }
                "net.neoforged" => {
                    loader = LoaderKind::NeoForge;
                    loader_ver = ver;
                }
                "net.minecraftforge" => {
                    loader = LoaderKind::Forge;
                    loader_ver = ver;
                }
                _ => {}
            }
        }
    }

    let inst_name = custom_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Prism Instance")
        .to_owned();
    let inst_id = format!("{}-{}", sanitize_id(&inst_name), &Uuid::new_v4().simple().to_string()[..6]);
    let mc_dir = dirs.instance_mc_dir(&inst_id);
    fs::create_dir_all(&mc_dir).map_err(|e| e.to_string())?;

    let mut copied = 0usize;
    for i in 0..za.len() {
        let mut ent = za.by_index(i).map_err(|e| e.to_string())?;
        let name = ent.name().replace('\\', "/");
        if ent.is_dir() {
            continue;
        }
        let rel_opt = name
            .strip_prefix(".minecraft/")
            .or_else(|| name.strip_prefix("minecraft/"))
            .and_then(safe_rel_path);
        if let Some(rel) = rel_opt {
            let dst = mc_dir.join(rel);
            if let Some(p) = dst.parent() {
                let _ = fs::create_dir_all(p);
            }
            let mut out = File::create(&dst).map_err(|e| e.to_string())?;
            std::io::copy(&mut ent, &mut out).map_err(|e| e.to_string())?;
            copied += 1;
        }
    }
    let _ = sha1_file(zip_path);

    Ok(ImportReport {
        instance: Instance {
            id: inst_id,
            name: inst_name,
            mc_version: mc_ver,
            loader,
            loader_version: loader_ver,
            ram_mb: default_ram_mb.clamp(512, 32768),
            jvm_args: String::new(),
            width: 1280,
            height: 720,
            cpu_limit: default_cpu_limit.clamp(15, 100),
            java_path: None,
            companion_server_id: None,
            companion_mod_enabled: false,
            status: "stopped".to_owned(),
            last_played: None,
            play_time_sec: 0,
            icon: None,
        },
        downloaded_files: copied,
        skipped_warnings: Vec::new(),
    })
}
