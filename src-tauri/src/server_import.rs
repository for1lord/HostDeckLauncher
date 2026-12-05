//! The archive and unpacked data stay private until the user confirms the new
//! server. No client instance is created, even temporarily, on this path.
use crate::core::{catalog, catalog_progress::CatalogProgress, drop_files, pack_archive, server_pack};
use crate::{resolve_cf_key, AppState, CatalogProvider, CatalogVersion, ServerEntry};
use futures_util::{stream, StreamExt, TryStreamExt};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{ipc::JavaScriptChannelId, State, Webview};

async fn finish_preparation(
    unpacked: (server_pack::Prepared, Vec<server_pack::Download>),
    progress: &CatalogProgress,
    slot: &server_pack::Slot,
) -> Result<server_pack::Info, String> {
    let (pack, downloads) = unpacked;
    pack.info.versions.validate()?;
    let total = downloads.len() as u64;
    if total > 0 {
        let client = reqwest::Client::builder()
            .https_only(true)
            .build()
            .map_err(|e| e.to_string())?;
        let done = AtomicU64::new(0);
        progress.pack_files(0, total);
        stream::iter(downloads)
            .map(Ok::<_, String>)
            .try_for_each_concurrent(8, |d| {
                let dest = pack.dir.path().join(d.rel);
                let (client, done) = (&client, &done);
                async move {
                    crate::core::mc_meta::download_bounded(
                        client,
                        &d.url,
                        &dest,
                        Some(&d.sha1),
                        d.size,
                        |_| {},
                    )
                    .await?;
                    if std::fs::metadata(dest).map_err(|e| e.to_string())?.len() != d.size {
                        return Err("Неверный размер скачанного файла сборки".into());
                    }
                    progress.pack_files(done.fetch_add(1, Ordering::Relaxed) + 1, total);
                    Ok(())
                }
            })
            .await?;
    }
    Ok(slot.store(pack))
}

#[tauri::command]
pub async fn prepare_dropped_server_pack(
    webview: Webview,
    on_progress: Option<JavaScriptChannelId>,
    st: State<'_, AppState>,
    slot: State<'_, drop_files::DropSlot>,
    packs: State<'_, server_pack::Slot>,
    token: String,
) -> Result<server_pack::Info, String> {
    let archive = slot.take(&token)?;
    let parent = st.dirs.servers.clone();
    let progress = CatalogProgress::new(webview, on_progress);
    progress.importing();
    let unpacked = tauri::async_runtime::spawn_blocking(move || {
        let archive = archive; // Keep the upload alive until the worker finishes reading it.
        server_pack::unpack(&archive.path, &parent)
    })
    .await
    .map_err(|e| e.to_string())??;
    finish_preparation(unpacked, &progress, &packs).await
}

async fn server_archive(
    source: CatalogProvider,
    key: &str,
    project: &str,
    version: Option<String>,
) -> Result<CatalogVersion, String> {
    if source == CatalogProvider::Modrinth {
        return match version {
            Some(id) => catalog::get_modrinth_version(&id).await,
            None => catalog::get_modrinth_versions(project, None, None)
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| "У сборки нет версий".into()),
        };
    }
    let fid = match version {
        Some(id) => id,
        None => {
            catalog::get_curseforge_versions(key, project, Some("modpack"), None, None)
                .await?
                .into_iter()
                .next()
                .ok_or("Нет версий сборки CurseForge")?
                .id
        }
    };
    let mut file = catalog::get_curseforge_file_data(key, project, &fid).await?;
    if file["isServerPack"].as_bool() != Some(true) {
        if let Some(server) = file["serverPackFileId"].as_u64().filter(|id| *id > 0) {
            file = catalog::get_curseforge_file_data(key, project, &server.to_string()).await?;
            if file["parentProjectFileId"].as_u64().is_some_and(|p| p != 0 && Some(p) != fid.parse().ok()) {
                return Err("Серверный архив относится к другому релизу CurseForge".into());
            }
        }
        // Some additional files have no flag. Accept only real server content
        // during unpack; never search for a similarly named file from another release.
    }
    catalog::parse_cf_file(&file).ok_or_else(|| "Нет файла серверной сборки CurseForge".into())
}

#[tauri::command]
pub async fn prepare_catalog_server_pack(
    webview: Webview,
    on_progress: Option<JavaScriptChannelId>,
    st: State<'_, AppState>,
    packs: State<'_, server_pack::Slot>,
    source: CatalogProvider,
    project: String,
    version: Option<String>,
    by_id: bool,
) -> Result<server_pack::Info, String> {
    let key = resolve_cf_key(&st);
    let reference =
        catalog::pack_links::resolve(source, &project, version.as_deref(), by_id, &key).await?;
    let chosen = server_archive(source, &key, &reference.project_id, reference.version_id).await?;
    if chosen.url.is_empty() {
        return Err("Автор не разрешил скачивание через API. Скачайте Server Pack со страницы релиза и перетащите ZIP в лаунчер.".into());
    }
    if !pack_archive::safe_component(&chosen.file_name) {
        return Err("Некорректное имя архива сборки".into());
    }
    let ext = Path::new(&chosen.file_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if !ext.eq_ignore_ascii_case("zip") && !ext.eq_ignore_ascii_case("mrpack") {
        return Err("У релиза нет архива .zip или .mrpack".into());
    }
    let dir = drop_files::private_staging_dir("hostdeck-server-pack-")?;
    let archive = dir.path().join(chosen.file_name);
    let progress = CatalogProgress::new(webview, on_progress);
    progress
        .download_limited(
            &reqwest::Client::new(),
            &chosen.url,
            &archive,
            chosen.sha1.as_deref(),
            8 * 1024u64.pow(3),
        )
        .await?;
    progress.importing();
    let parent = st.dirs.servers.clone();
    let (mut pack, downloads) = tauri::async_runtime::spawn_blocking(move || {
        let _dir = dir;
        server_pack::unpack(&archive, &parent)
    })
    .await
    .map_err(|e| e.to_string())??;
    let v = &mut pack.info.versions;
    if v.mc_version.is_none() && chosen.game_versions.len() == 1 {
        v.mc_version = chosen.game_versions.into_iter().next();
    }
    if v.core.is_none() && chosen.loaders.len() == 1 {
        v.core = chosen.loaders.into_iter().next();
    }
    finish_preparation((pack, downloads), &progress, &packs).await
}

#[tauri::command]
pub async fn create_server_from_pack(
    st: State<'_, AppState>,
    packs: State<'_, server_pack::Slot>,
    token: String,
    versions: server_pack::Versions,
) -> Result<ServerEntry, String> {
    let pack = packs.take(&token)?;
    let (ram, cpu) = {
        let s = st.settings.lock().unwrap();
        (s.default_ram_mb, s.default_cpu_limit)
    };
    let (manager, dirs) = (st.server_mgr.clone(), st.dirs.clone());
    tauri::async_runtime::spawn_blocking(move || {
        manager.publish_server_pack(&dirs, pack, versions, ram, cpu)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn discard_server_pack(
    packs: State<'_, server_pack::Slot>,
    token: String,
) -> Result<(), String> {
    if let Ok(pack) = packs.take(&token) {
        tauri::async_runtime::spawn_blocking(move || drop(pack))
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
