pub mod core;
pub mod models;
mod server_import;
mod mod_versions;
mod launcher_release;
mod update_helper;

use crate::core::account_store::{load_accounts, save_accounts};
use crate::core::auth::{
    make_offline_account, now_unix, open_live_webview_login, poll_azure_device_code,
    refresh_microsoft_account, run_ms_oauth_helper, start_azure_device_code, upload_skin,
    DeviceCodePrompt,
};
use crate::core::catalog::{
    collect_pending_cf_from_downloads, delete_content_batch, delete_installed_file,
    fetch_catalog_description, get_curseforge_file, get_curseforge_versions, get_modrinth_version,
    get_modrinth_versions, import_paths_for_pending_cf, install_curseforge_item, install_modrinth_item,
    list_catalog_topics, list_installed_content_with_cache, load_pending_cf, sanitize_filename,
    save_pending_cf, search_curseforge, search_modrinth, set_content_enabled_batch,
    set_mod_side_override, toggle_installed_file, CatalogCategory, CatalogHit, CatalogInstallReport,
    CatalogQuery, CatalogVersion, CollectPendingResp, PendingCfFile,
};
use crate::core::catalog_progress::CatalogProgress;
use crate::core::diagnostics::{analyze_logs, upload_log_to_mclogs, CrashDiagnosis, MclogsUploadResp};
use crate::core::dirs::{load_json_or, sanitize_id, save_json_atomic, AppDirs};
use crate::core::fs_ops::{dir_size_bytes, is_link};
use crate::core::importers::{
    clone_instance, copy_profile_template, export_instance_mrpack_with_server,
    import_archive_as_instance, prepare_instance_shortcut_ico, save_instance_icon_bytes,
    set_instance_icon_file, ImportReport,
};
use crate::core::sys_win::create_desktop_shortcut;
use crate::core::java::{discover_javas, install_temurin_java};
use crate::core::launch::{launch_instance, read_instance_log, RunningInstance};
use crate::core::loaders::{
    list_loader_versions, list_server_versions, LoaderVersionItem,
};
use crate::core::mc_meta::{fetch_version_manifest, McVersionItem};
use crate::core::pack_archive;
use crate::core::server_mgr::{
    detect_tunnels, lan_ip, open_external_path_or_url, probe_port_with_wan, read_server_log,
    read_server_properties_map, save_server_properties_map, spawn_companion_ipc_server, wan_ip,
    DiagContext, ServerManager, UiHealthReport,
};
use crate::core::worlds::{
    backup_server_world, backup_world, list_instance_worlds, list_server_worlds, preview_world_transfer,
    transfer_server_world_to_instance, transfer_world_to_server, TransferPreview, TransferResult, TransferTarget,
};
use crate::models::{
    Account, AccountKind, BackupItem, CatalogProvider, InstalledMod, Instance, JavaRuntime, LauncherSettings,
    LoaderKind, ServerEntry, ServerResources, WorldInfo,
};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::ipc::JavaScriptChannelId;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use uuid::Uuid;

pub struct AppState {
    pub dirs: AppDirs,
    pub accounts: Arc<Mutex<Vec<Account>>>,
    account_store_error: Option<String>,
    pub instances: Arc<Mutex<Vec<Instance>>>,
    pub settings: Arc<Mutex<LauncherSettings>>,
    pub ui_health: Arc<Mutex<UiHealthReport>>,
    pub running_instances: Arc<Mutex<HashMap<String, RunningInstance>>>,
    pub server_mgr: Arc<ServerManager>,
    pub(crate) update_gate: core::update_gate::UpdateGate,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapData {
    pub app_version: String,
    pub data_dir: String,
    pub accounts: Vec<Account>,
    pub instances: Vec<Instance>,
    pub servers: Vec<ServerEntry>,
    pub settings: LauncherSettings,
    pub javas: Vec<JavaRuntime>,
    pub lan_ip: String,
    pub cpu_cores: usize,
    pub has_embedded_cf_key: bool,
}

fn embedded_cf_key() -> Option<String> {
    if let Ok(rt) = std::env::var("CURSEFORGE_API_KEY") {
        let t = rt.trim();
        if !t.is_empty() {
            return Some(t.to_owned());
        }
    }
    if let Some(ct) = option_env!("CURSEFORGE_API_KEY") {
        let t = ct.trim();
        if !t.is_empty() {
            return Some(t.to_owned());
        }
    }
    None
}

fn apply_ui_scale(app: &AppHandle, scale: u32) {
    let factor = (scale.clamp(80, 150) as f64) / 100.0;
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_zoom(factor);
    }
}

#[tauri::command]
fn get_bootstrap(st: State<AppState>) -> BootstrapData {
    let accounts = st.accounts.lock().unwrap().clone();
    let running_ids: std::collections::HashSet<String> = {
        st.running_instances.lock().unwrap().keys().cloned().collect()
    };
    let mut instances = st.instances.lock().unwrap().clone();
    for inst in &mut instances {
        if running_ids.contains(&inst.id) {
            inst.status = "running".to_owned();
        }
    }
    let servers = st.server_mgr.servers.lock().unwrap().clone();
    let settings = st.settings.lock().unwrap().clone();
    let javas = discover_javas(&st.dirs);
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    BootstrapData {
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        data_dir: st.dirs.root.to_string_lossy().into_owned(),
        accounts,
        instances,
        servers,
        settings,
        javas,
        lan_ip: lan_ip(),
        cpu_cores: cores,
        has_embedded_cf_key: embedded_cf_key().is_some(),
    }
}

#[tauri::command]
fn open_data_dir(st: State<AppState>, instance_id: Option<String>) -> Result<(), String> {
    let path = if let Some(id) = instance_id {
        if !st.instances.lock().unwrap().iter().any(|i| i.id == id) {
            return Err("Профиль не найден".into());
        }
        st.dirs.instance_mc_dir(&id)
    } else {
        st.dirs.root.clone()
    };
    open_external_path_or_url(&path.to_string_lossy())
}

#[tauri::command]
fn open_external_target(target: String) -> Result<(), String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err("Пустой адрес или путь".to_owned());
    }
    open_external_path_or_url(trimmed)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceStoragePart {
    pub key: String,
    pub bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceStorage {
    pub total_bytes: u64,
    pub parts: Vec<InstanceStoragePart>,
}

fn require_instance(st: &State<AppState>, instance_id: &str) -> Result<Instance, String> {
    st.instances
        .lock()
        .unwrap()
        .iter()
        .find(|x| x.id == instance_id)
        .cloned()
        .ok_or_else(|| "Профиль не найден".to_string())
}

#[tauri::command]
async fn get_instance_storage_cmd(
    st: State<'_, AppState>,
    instance_id: String,
) -> Result<InstanceStorage, String> {
    require_instance(&st, &instance_id)?;
    let dirs = st.dirs.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mc = dirs.instance_mc_dir(&instance_id);
        let total_bytes = dir_size_bytes(&dirs.instance_dir(&instance_id));
        let parts = [
            ("mods", "mods"),
            ("saves", "saves"),
            ("config", "config"),
            ("resourcepacks", "resourcepacks"),
            ("shaderpacks", "shaderpacks"),
            ("logs", "logs"),
            ("crashReports", "crash-reports"),
        ]
        .into_iter()
        .map(|(key, folder)| InstanceStoragePart {
            key: key.to_owned(),
            bytes: dir_size_bytes(&mc.join(folder)),
        })
        .filter(|part| part.bytes > 0)
        .collect();
        Ok(InstanceStorage { total_bytes, parts })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn clear_instance_logs_cmd(
    st: State<'_, AppState>,
    instance_id: String,
) -> Result<u64, String> {
    let inst = require_instance(&st, &instance_id)?;
    if inst.status != "stopped" || st.running_instances.lock().unwrap().contains_key(&instance_id) {
        return Err("Сначала закройте Minecraft, затем очищайте логи профиля".into());
    }
    let dirs = st.dirs.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mc = dirs.instance_mc_dir(&instance_id);
        let mut freed = 0u64;
        for name in ["logs", "crash-reports"] {
            let path = mc.join(name);
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            if !meta.is_dir() || is_link(&meta) {
                continue;
            }
            freed += dir_size_bytes(&path);
            fs::remove_dir_all(&path).map_err(|e| format!("Не удалось очистить {}: {e}", path.display()))?;
            fs::create_dir_all(&path).map_err(|e| format!("Не удалось создать {}: {e}", path.display()))?;
        }
        Ok(freed)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_crash_reports_cmd(
    st: State<AppState>,
    kind: String,
    id: String,
) -> Result<(), String> {
    let path = match kind.as_str() {
        "instance" => {
            require_instance(&st, &id)?;
            st.dirs.instance_mc_dir(&id).join("crash-reports")
        }
        "server" => {
            let sid: u32 = id.parse().map_err(|_| "Некорректный ID сервера".to_string())?;
            st.server_mgr.server(sid)?;
            st.dirs.server_dir(sid).join("crash-reports")
        }
        _ => return Err("Неизвестный тип цели".into()),
    };
    fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    open_external_path_or_url(&path.to_string_lossy())
}

#[tauri::command]
async fn save_text_file_cmd(
    suggested_name: String,
    content: String,
) -> Result<Option<String>, String> {
    if content.len() > 16 * 1024 * 1024 {
        return Err("Файл слишком большой для сохранения из интерфейса".into());
    }
    let safe_name = PathBuf::from(suggested_name)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or("hostdeck-log.txt")
        .to_owned();
    let picked = rfd::AsyncFileDialog::new()
        .set_title("Сохранить файл")
        .set_file_name(&safe_name)
        .add_filter("Текст и логи", &["txt", "log"])
        .save_file()
        .await;
    let Some(handle) = picked else { return Ok(None); };
    let path = handle.path().to_path_buf();
    fs::write(&path, content).map_err(|e| format!("Не удалось сохранить файл: {e}"))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    st: State<AppState>,
    mut settings: LauncherSettings,
) -> Result<LauncherSettings, String> {
    settings.ui_scale = settings.ui_scale.clamp(80, 150);
    settings.default_cpu_limit = settings.default_cpu_limit.clamp(15, 100);
    let scale_changed = {
        let mut cur = st.settings.lock().unwrap();
        save_json_atomic(&st.dirs.settings_file, &settings)?;
        let changed = cur.ui_scale != settings.ui_scale;
        *cur = settings.clone();
        changed
    };
    if scale_changed {
        apply_ui_scale(&app, settings.ui_scale);
    }
    Ok(settings)
}

#[tauri::command]
fn report_ui_health(
    st: State<AppState>,
    mounted: bool,
    active_view: String,
    root_html_len: usize,
    client_width: u32,
    client_height: u32,
    last_error: Option<String>,
) {
    let mut h = st.ui_health.lock().unwrap();
    h.mounted = mounted;
    h.active_view = active_view;
    h.root_html_len = root_html_len;
    h.client_width = client_width;
    h.client_height = client_height;
    if last_error.is_some() {
        h.last_error = last_error;
    }
    h.updated_at_unix = now_unix();
}

#[tauri::command]
fn hide_to_tray(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
}

fn stop_servers_for_tray(app: &AppHandle, quit: bool) -> Result<(), String> {
    let st = app.state::<AppState>();
    let exclusive = st.update_gate.update()?;
    st.server_mgr.stop_all(&st.dirs)?;
    if quit {
        // Like the updater, leave starts blocked until exit is processed.
        std::mem::forget(exclusive);
        app.exit(0);
    }
    Ok(())
}

#[tauri::command]
async fn quit_app(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || stop_servers_for_tray(&app, true))
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn pick_import_archive() -> Result<Option<String>, String> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title("Выберите сборку (.mrpack / .zip)")
        .add_filter("Modpacks", &["mrpack", "zip"])
        .pick_file()
        .await;
    Ok(picked.map(|f| f.path().to_string_lossy().into_owned()))
}

#[tauri::command]
async fn pick_export_mrpack(default_name: String) -> Result<Option<String>, String> {
    let safe = if default_name.trim().is_empty() {
        "pack.mrpack".to_owned()
    } else if default_name.ends_with(".mrpack") {
        default_name
    } else {
        format!("{default_name}.mrpack")
    };
    let picked = rfd::AsyncFileDialog::new()
        .set_title("Сохранить сборку (.mrpack)")
        .set_file_name(safe)
        .add_filter("Modrinth Modpack", &["mrpack"])
        .save_file()
        .await;
    Ok(picked.map(|f| f.path().to_string_lossy().into_owned()))
}

#[tauri::command]
async fn pick_instance_icon() -> Result<Option<String>, String> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title("Выберите иконку профиля (до 512 KB)")
        .add_filter("Изображения", &["png", "jpg", "jpeg", "webp", "gif"])
        .pick_file()
        .await;
    Ok(picked.map(|f| f.path().to_string_lossy().into_owned()))
}

#[tauri::command]
async fn pick_server_icon() -> Result<Option<String>, String> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title("Выберите иконку сервера (до 512 KB)")
        .add_filter("Изображения", &["png", "jpg", "jpeg", "webp", "gif"])
        .pick_file().await;
    Ok(picked.map(|f| f.path().to_string_lossy().into_owned()))
}

#[tauri::command]
fn read_server_icon_source_cmd(image_path: String) -> Result<String, String> {
    ServerManager::read_server_icon_source(PathBuf::from(image_path).as_path())
}

#[tauri::command]
fn set_server_icon_cmd(st: State<'_, AppState>, server_id: u32, png_data: Option<String>) -> Result<ServerEntry, String> {
    st.server_mgr.set_server_icon(&st.dirs, server_id, png_data.as_deref())
}

// ---------------------------------------------------------------- Accounts & Skins

fn persist_accounts(st: &AppState, accounts: &[Account]) -> Result<(), String> {
    // Do not overwrite an unreadable accounts file with the empty startup fallback.
    if let Some(error) = &st.account_store_error {
        return Err(error.clone());
    }
    save_accounts(&st.dirs.accounts_file, accounts)
}

#[tauri::command]
fn login_offline(st: State<AppState>, username: String) -> Result<Vec<Account>, String> {
    let acc = make_offline_account(&username)?;
    let mut list = st.accounts.lock().unwrap();
    for a in list.iter_mut() {
        a.active = false;
    }
    list.push(acc);
    persist_accounts(&st, &list)?;
    Ok(list.clone())
}

#[tauri::command]
async fn login_microsoft_webview(st: State<'_, AppState>) -> Result<Vec<Account>, String> {
    let acc = open_live_webview_login(&st.dirs).await?;
    let mut list = st.accounts.lock().unwrap();
    for a in list.iter_mut() {
        a.active = false;
    }
    if let Some(existing) = list.iter_mut().find(|a| a.id == acc.id) {
        *existing = acc;
    } else {
        list.push(acc);
    }
    persist_accounts(&st, &list)?;
    Ok(list.clone())
}

#[tauri::command]
async fn start_ms_device_code(st: State<'_, AppState>) -> Result<DeviceCodePrompt, String> {
    let cid = st.settings.lock().unwrap().custom_ms_client_id.clone();
    start_azure_device_code(&cid).await
}

#[tauri::command]
async fn poll_ms_device_code(st: State<'_, AppState>, device_code: String) -> Result<Vec<Account>, String> {
    let cid = st.settings.lock().unwrap().custom_ms_client_id.clone();
    let acc = poll_azure_device_code(&cid, &device_code).await?;
    let mut list = st.accounts.lock().unwrap();
    for a in list.iter_mut() {
        a.active = false;
    }
    if let Some(existing) = list.iter_mut().find(|a| a.id == acc.id) {
        *existing = acc;
    } else {
        list.push(acc);
    }
    persist_accounts(&st, &list)?;
    Ok(list.clone())
}

#[tauri::command]
async fn refresh_account(st: State<'_, AppState>, id: String) -> Result<Vec<Account>, String> {
    let (acc_opt, cid) = {
        let list = st.accounts.lock().unwrap();
        let cid = st.settings.lock().unwrap().custom_ms_client_id.clone();
        (list.iter().find(|a| a.id == id).cloned(), cid)
    };
    let acc = acc_opt.ok_or("Аккаунт не найден")?;
    if acc.kind == AccountKind::Offline {
        return Ok(st.accounts.lock().unwrap().clone());
    }
    let updated = refresh_microsoft_account(&acc, &cid).await?;
    let mut list = st.accounts.lock().unwrap();
    if let Some(slot) = list.iter_mut().find(|a| a.id == id) {
        *slot = updated;
    }
    persist_accounts(&st, &list)?;
    Ok(list.clone())
}

#[tauri::command]
fn select_account(st: State<AppState>, id: String) -> Result<Vec<Account>, String> {
    let mut list = st.accounts.lock().unwrap();
    for a in list.iter_mut() {
        a.active = a.id == id;
    }
    persist_accounts(&st, &list)?;
    Ok(list.clone())
}

#[tauri::command]
fn delete_account(st: State<AppState>, id: String) -> Result<Vec<Account>, String> {
    let mut list = st.accounts.lock().unwrap();
    list.retain(|a| a.id != id);
    if !list.iter().any(|a| a.active) {
        if let Some(first) = list.first_mut() {
            first.active = true;
        }
    }
    persist_accounts(&st, &list)?;
    Ok(list.clone())
}

#[tauri::command]
async fn upload_skin_base64(
    st: State<'_, AppState>,
    account_id: String,
    png_base64: String,
    variant: String,
) -> Result<Vec<Account>, String> {
    let clean_b64 = png_base64.split(',').next_back().unwrap_or(&png_base64);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(clean_b64)
        .map_err(|e| format!("Некорректный PNG base64: {e}"))?;
    let (acc, cid) = {
        let list = st.accounts.lock().unwrap();
        let cid = st.settings.lock().unwrap().custom_ms_client_id.clone();
        (list.iter().find(|a| a.id == account_id).cloned().ok_or("Аккаунт не найден")?, cid)
    };
    if acc.kind != AccountKind::Microsoft {
        return Err("Смена скина в Mojang доступна только для Microsoft-аккаунтов".to_owned());
    }
    let token = acc.access_token.as_deref().ok_or("Нет токена")?;
    let _ = upload_skin(token, bytes, &variant).await?;
    let refreshed = refresh_microsoft_account(&acc, &cid).await.unwrap_or(acc);
    let mut list = st.accounts.lock().unwrap();
    if let Some(slot) = list.iter_mut().find(|a| a.id == account_id) {
        *slot = refreshed;
    }
    persist_accounts(&st, &list)?;
    Ok(list.clone())
}

// ---------------------------------------------------------------- Java & Versions
#[tauri::command]
fn list_javas(st: State<AppState>) -> Vec<JavaRuntime> {
    discover_javas(&st.dirs)
}

#[tauri::command]
async fn install_java(app: AppHandle, st: State<'_, AppState>, major: u32) -> Result<Vec<JavaRuntime>, String> {
    let _ = install_temurin_java(Some(&app), &st.dirs, major).await?;
    Ok(discover_javas(&st.dirs))
}

#[tauri::command]
async fn list_mc_versions(st: State<'_, AppState>, force: Option<bool>) -> Result<Vec<McVersionItem>, String> {
    fetch_version_manifest(&st.dirs, force.unwrap_or(false)).await
}

#[tauri::command]
async fn list_loader_versions_cmd(loader: LoaderKind, mc_version: String) -> Result<Vec<LoaderVersionItem>, String> {
    list_loader_versions(&loader, &mc_version).await
}

// ---------------------------------------------------------------- Instances
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateInstanceReq {
    pub name: String,
    pub mc_version: String,
    pub loader: LoaderKind,
    pub loader_version: Option<String>,
    pub ram_mb: Option<u32>,
    pub template_source_id: Option<String>,
}

#[tauri::command]
fn create_instance(st: State<AppState>, req: CreateInstanceReq) -> Result<Instance, String> {
    let clean_name = if req.name.trim().is_empty() {
        format!("Minecraft {}", req.mc_version)
    } else {
        req.name.trim().to_owned()
    };
    let id = format!("{}-{}", sanitize_id(&clean_name), &Uuid::new_v4().simple().to_string()[..6]);
    let (def_ram, def_cpu) = {
        let s = st.settings.lock().unwrap();
        (s.default_ram_mb, s.default_cpu_limit.clamp(15, 100))
    };
    let inst = Instance {
        id: id.clone(),
        name: clean_name,
        mc_version: req.mc_version,
        loader: req.loader,
        loader_version: req.loader_version,
        ram_mb: req.ram_mb.unwrap_or(def_ram).clamp(512, 32768),
        jvm_args: String::new(),
        width: 1280,
        height: 720,
        cpu_limit: def_cpu,
        java_path: None,
        companion_server_id: None,
        source_server_id: None,
        companion_mod_enabled: false,
        status: "stopped".to_owned(),
        last_played: None,
        play_time_sec: 0,
        icon: None,
    };
    let mc_dir = st.dirs.instance_mc_dir(&id);
    std::fs::create_dir_all(mc_dir.join("mods")).map_err(|e| e.to_string())?;
    if let Some(src_tpl) = req.template_source_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let _ = copy_profile_template(&st.dirs, src_tpl, &id, true, true);
    }
    let mut list = st.instances.lock().unwrap();
    list.push(inst.clone());
    save_json_atomic(&st.dirs.instances_file, &*list)?;
    Ok(inst)
}

#[tauri::command]
fn set_instance_icon_cmd(
    st: State<AppState>,
    instance_id: String,
    image_path: Option<String>,
) -> Result<Instance, String> {
    let mut list = st.instances.lock().unwrap();
    let slot = list
        .iter_mut()
        .find(|x| x.id == instance_id)
        .ok_or("Инстанс не найден")?;
    let path_ref = image_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    set_instance_icon_file(&st.dirs, slot, path_ref.as_deref())?;
    let updated = slot.clone();
    save_json_atomic(&st.dirs.instances_file, &*list)?;
    Ok(updated)
}

#[tauri::command]
fn clone_instance_cmd(
    st: State<AppState>,
    instance_id: String,
    new_name: Option<String>,
    include_worlds: bool,
) -> Result<Instance, String> {
    let src = {
        let list = st.instances.lock().unwrap();
        list.iter()
            .find(|x| x.id == instance_id)
            .cloned()
            .ok_or("Инстанс не найден")?
    };
    let cloned = clone_instance(&st.dirs, &src, new_name.as_deref(), include_worlds)?;
    let mut list = st.instances.lock().unwrap();
    list.push(cloned.clone());
    save_json_atomic(&st.dirs.instances_file, &*list)?;
    Ok(cloned)
}

#[tauri::command]
fn copy_profile_template_cmd(
    st: State<AppState>,
    src_instance_id: String,
    dst_instance_id: String,
    include_options: bool,
    include_servers: bool,
) -> Result<usize, String> {
    copy_profile_template(
        &st.dirs,
        &src_instance_id,
        &dst_instance_id,
        include_options,
        include_servers,
    )
}

#[tauri::command]
fn create_desktop_shortcut_cmd(
    st: State<AppState>,
    instance_id: String,
    quick_play_server_id: Option<u32>,
) -> Result<String, String> {
    let inst = {
        let list = st.instances.lock().unwrap();
        list.iter()
            .find(|x| x.id == instance_id)
            .cloned()
            .ok_or("Инстанс не найден")?
    };
    let exe = std::env::current_exe().map_err(|e| format!("Не найден путь к exe: {e}"))?;
    let work_dir = exe
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| st.dirs.root.clone());
    let mut args = format!("--launch \"{}\"", inst.id);
    if let Some(sid) = quick_play_server_id {
        args.push_str(&format!(" --quick-play {sid}"));
    }
    let ico_pair = prepare_instance_shortcut_ico(&st.dirs, &inst);
    let ico_dst = ico_pair.as_ref().map(|(p, _)| p.as_path());
    let ico_src = ico_pair.as_ref().and_then(|(_, s)| s.as_deref());
    let lnk = create_desktop_shortcut(&inst.name, &exe, &args, &work_dir, ico_dst, ico_src)?;
    Ok(lnk.to_string_lossy().into_owned())
}

#[tauri::command]
fn update_instance(st: State<AppState>, inst: Instance) -> Result<Instance, String> {
    let mut list = st.instances.lock().unwrap();
    let updated = if let Some(slot) = list.iter_mut().find(|x| x.id == inst.id) {
        let mut inst = inst;
        inst.status = slot.status.clone();
        inst.source_server_id = slot.source_server_id; // provenance is not an editable resource
        *slot = inst;
        slot.clone()
    } else {
        return Err("Инстанс не найден".to_owned());
    };
    save_json_atomic(&st.dirs.instances_file, &*list)?;
    Ok(updated)
}

#[tauri::command]
fn delete_instance(st: State<AppState>, id: String) -> Result<(), String> {
    {
        let rmap = st.running_instances.lock().unwrap();
        if rmap.contains_key(&id) {
            return Err("Сначала закройте запущенный Minecraft".to_owned());
        }
    }
    let mut list = st.instances.lock().unwrap();
    if list.iter().any(|x| x.id == id && matches!(x.status.as_str(), "preparing" | "running")) {
        return Err("Дождитесь окончания подготовки и закройте Minecraft".into());
    }
    list.retain(|x| x.id != id);
    save_json_atomic(&st.dirs.instances_file, &*list)?;
    let _ = std::fs::remove_dir_all(st.dirs.instance_dir(&id));
    Ok(())
}

async fn perform_instance_launch(
    app: &AppHandle,
    st: &AppState,
    instance_id: String,
    quick_play_server_id: Option<u32>,
) -> Result<(), String> {
    let _activity = st.update_gate.activity()?;
    let inst = {
        let list = st.instances.lock().unwrap();
        list.iter()
            .find(|x| x.id == instance_id)
            .cloned()
            .ok_or("Инстанс не найден")?
    };
    let mut account = {
        let accs = st.accounts.lock().unwrap();
        accs.iter()
            .find(|a| a.active)
            .or_else(|| accs.first())
            .cloned()
            .ok_or("Сначала создайте или подключите профиль игрока")?
    };
    let settings = st.settings.lock().unwrap().clone();

    if account.kind == AccountKind::Microsoft {
        let expired = account
            .expires_at
            .map(|e| crate::core::auth::now_unix() >= e)
            .unwrap_or(false);
        if expired || account.access_token.is_none() {
            if let Ok(refreshed) = refresh_microsoft_account(&account, &settings.custom_ms_client_id).await {
                account = refreshed.clone();
                let mut accs = st.accounts.lock().unwrap();
                if let Some(slot) = accs.iter_mut().find(|a| a.id == account.id) {
                    *slot = refreshed;
                }
                if let Err(error) = persist_accounts(st, &accs) {
                    eprintln!("{error}");
                }
            }
        }
        if account.access_token.is_none() {
            return Err("Сессия Microsoft недоступна. Войдите в аккаунт заново.".to_owned());
        }
    }

    let quick_addr = quick_play_server_id.and_then(|sid| {
        let srvs = st.server_mgr.servers.lock().unwrap();
        srvs.iter()
            .find(|s| s.id == sid)
            .map(|s| format!("127.0.0.1:{}", s.port))
    });

    launch_instance(
        app.clone(),
        st.dirs.clone(),
        inst,
        account,
        settings,
        resolve_cf_key(st),
        quick_addr,
        Arc::clone(&st.running_instances),
        Arc::clone(&st.instances),
    )
    .await
}

#[tauri::command]
async fn launch_instance_cmd(
    app: AppHandle,
    st: State<'_, AppState>,
    instance_id: String,
    quick_play_server_id: Option<u32>,
) -> Result<(), String> {
    perform_instance_launch(&app, &st, instance_id, quick_play_server_id).await
}

pub(crate) fn spawn_remote_launch(
    app: AppHandle,
    instance_id: String,
    quick_play_server_id: Option<u32>,
) {
    let _ = app.emit("instance-select", &instance_id);
    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        if let Err(err) = perform_instance_launch(&app, &st, instance_id, quick_play_server_id).await {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
            let _ = app.emit("launch-error", err);
        }
    });
}

fn parse_cli_launch(raw_args: &[String]) -> Option<(String, Option<u32>)> {
    let id = raw_args
        .iter()
        .position(|a| a == "--launch")
        .and_then(|i| raw_args.get(i + 1).cloned())
        .or_else(|| {
            raw_args
                .iter()
                .find_map(|a| a.strip_prefix("--launch=").map(|v| v.to_owned()))
        })
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())?;
    let qp = raw_args
        .iter()
        .position(|a| a == "--quick-play")
        .and_then(|j| raw_args.get(j + 1))
        .and_then(|v| v.parse::<u32>().ok())
        .or_else(|| {
            raw_args
                .iter()
                .find_map(|a| a.strip_prefix("--quick-play="))
                .and_then(|v| v.parse::<u32>().ok())
        });
    Some((id, qp))
}

fn same_dir_path(remote_dir: &str, local_dir: &std::path::Path) -> bool {
    if let (Ok(ca), Ok(cb)) = (
        std::fs::canonicalize(std::path::Path::new(remote_dir)),
        std::fs::canonicalize(local_dir),
    ) {
        return ca == cb;
    }
    let norm = |s: &str| {
        s.replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    norm(remote_dir) == norm(&local_dir.to_string_lossy())
}

fn ipc_http_exchange(port: u16, method: &str, path: &str, body: Option<&str>) -> Option<(u16, String)> {
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(200)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(600)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
    let payload = body.unwrap_or("");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(req.as_bytes()).ok()?;
    stream.flush().ok()?;

    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let txt = String::from_utf8_lossy(&raw);
    let (head, resp_body) = txt.split_once("\r\n\r\n")?;
    let status = head
        .lines()
        .next()?
        .split_whitespace()
        .nth(1)?
        .parse::<u16>()
        .ok()?;
    Some((status, resp_body.to_owned()))
}

fn try_delegate_to_running_launcher(
    port: u16,
    data_dir: &std::path::Path,
    cli_launch: Option<&(String, Option<u32>)>,
) -> bool {
    let Some((200, diag_body)) = ipc_http_exchange(port, "GET", "/diag", None) else {
        return false;
    };
    let Ok(diag) = serde_json::from_str::<Value>(&diag_body) else {
        return false;
    };
    if diag.get("app").and_then(|v| v.as_str()) != Some("HostDeckLauncher") {
        return false;
    }
    let Some(remote_dir) = diag.get("dataDir").and_then(|v| v.as_str()) else {
        return false;
    };
    if !same_dir_path(remote_dir, data_dir) {
        return false;
    }

    if let Some((inst_id, qp)) = cli_launch {
        let payload = json!({
            "id": inst_id,
            "quickPlayServerId": qp,
        })
        .to_string();
        for _ in 0..6 {
            match ipc_http_exchange(port, "POST", "/diag/launch", Some(&payload)) {
                Some((200, _)) => return true,
                Some((503, _)) => std::thread::sleep(std::time::Duration::from_millis(120)),
                _ => return false,
            }
        }
        false
    } else {
        matches!(ipc_http_exchange(port, "POST", "/diag/show", Some("{}")), Some((200, _)))
    }
}

#[tauri::command]
fn get_instance_logs(st: State<AppState>, instance_id: String) -> String {
    read_instance_log(&st.dirs, &instance_id, 24_000)
}

fn resolve_cf_key(st: &AppState) -> String {
    let from_settings = st.settings.lock().unwrap().curseforge_api_key.trim().to_owned();
    if !from_settings.is_empty() {
        return from_settings;
    }
    embedded_cf_key().unwrap_or_default()
}

#[tauri::command]
async fn import_modpack_cmd(
    app: AppHandle,
    webview: tauri::Webview,
    on_progress: Option<JavaScriptChannelId>,
    st: State<'_, AppState>,
    archive_path: String,
    custom_name: Option<String>,
) -> Result<ImportReport, String> {
    let path = std::path::Path::new(&archive_path);
    let progress = CatalogProgress::new(webview, on_progress);
    progress.importing();
    import_local_pack(
        &app,
        &st,
        path,
        pack_archive::required(path)?,
        custom_name.as_deref(),
        &progress,
    )
    .await
}

async fn import_local_pack(
    app: &AppHandle,
    st: &AppState,
    path: &std::path::Path,
    format: pack_archive::PackFormat,
    name: Option<&str>,
    progress: &CatalogProgress,
) -> Result<ImportReport, String> {
    let (def_ram, def_cpu) = {
        let s = st.settings.lock().unwrap();
        (s.default_ram_mb, s.default_cpu_limit)
    };
    let cf_key = resolve_cf_key(st);
    let report = import_archive_as_instance(
        Some(app),
        &st.dirs,
        path,
        format,
        name,
        def_ram,
        def_cpu,
        Some(cf_key.as_str()),
        progress,
    )
    .await?;
    let mut list = st.instances.lock().unwrap();
    list.push(report.instance.clone());
    save_json_atomic(&st.dirs.instances_file, &*list)?;
    Ok(report)
}

#[tauri::command]
fn begin_dropped_file(
    slot: State<core::drop_files::DropSlot>,
    name: String,
    size: u64,
) -> Result<String, String> {
    slot.begin(&name, size)
}

#[tauri::command]
fn append_dropped_file(
    slot: State<core::drop_files::DropSlot>,
    request: tauri::ipc::Request<'_>,
) -> Result<(), String> {
    let token = request
        .headers()
        .get("x-drop-token")
        .and_then(|s| s.to_str().ok())
        .ok_or("Нет задания импорта")?;
    match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) => slot.append(token, bytes),
        // Tauri's postMessage fallback encodes binary data as an array.
        tauri::ipc::InvokeBody::Json(serde_json::Value::Array(items))
            if items.len() <= core::drop_files::CHUNK_SIZE =>
        {
            let bytes: Option<Vec<u8>> = items.iter().map(|v| u8::try_from(v.as_u64()?).ok()).collect();
            slot.append(token, &bytes.ok_or("Некорректный блок файла")?)
        }
        _ => Err("Ожидался блок файла".into()),
    }
}

#[tauri::command]
fn discard_dropped_file(slot: State<core::drop_files::DropSlot>, token: String) {
    slot.discard(&token);
}

#[derive(Serialize)]
#[serde(tag = "kind", content = "result", rename_all = "camelCase")]
enum DropResult {
    Pack(ImportReport),
    Pending(CollectPendingResp),
}

#[tauri::command]
async fn install_dropped_file(
    app: AppHandle,
    webview: tauri::Webview,
    on_progress: Option<JavaScriptChannelId>,
    st: State<'_, AppState>,
    slot: State<'_, core::drop_files::DropSlot>,
    token: String,
    instance_id: Option<String>,
    pending_only: Option<bool>,
) -> Result<DropResult, String> {
    let file = slot.take(&token)?; // TempDir stays alive through import; all exits clean up.
    let ext = file
        .path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let format = match ext.as_str() {
        _ if pending_only == Some(true) => Ok(None),
        "mrpack" => pack_archive::required(&file.path).map(Some),
        "zip" => pack_archive::detect(&file.path),
        _ => Ok(None),
    };
    if let Ok(Some(format)) = format {
        let progress = CatalogProgress::new(webview, on_progress);
        progress.importing();
        return import_local_pack(&app, &st, &file.path, format, None, &progress)
            .await
            .map(DropResult::Pack);
    }
    if let Some(id) = instance_id.filter(|id| st.instances.lock().unwrap().iter().any(|i| &i.id == id)) {
        let res = import_paths_for_pending_cf(
            &st.dirs.instance_mc_dir(&id),
            std::slice::from_ref(&file.path),
            None,
        )?;
        if res.collected > 0 {
            return Ok(DropResult::Pending(res));
        }
    }
    Err(format.err().unwrap_or_else(|| {
        if pending_only == Some(true) {
            "Этот файл не ожидается выбранным профилем CurseForge".into()
        } else if ext == "zip" {
            "В ZIP нет клиентского манифеста Modrinth, CurseForge или Prism. Если это Server Pack, перетащите его снова и выберите «Новый сервер».".into()
        } else {
            "Это не сборка Modrinth, CurseForge или Prism и не ожидаемый файл CurseForge".into()
        }
    }))
}

#[tauri::command]
async fn install_repair_jar(
    st: State<'_, AppState>,
    slot: State<'_, core::drop_files::DropSlot>,
    token: String,
    server_id: u32,
    required_id: String,
    loader: String,
    mc_version: String,
) -> Result<String, String> {
    let staged = slot.take(&token)?;
    let manager = Arc::clone(&st.server_mgr);
    let root = st.dirs.server_dir(server_id);
    tauri::async_runtime::spawn_blocking(move || {
        let staged = staged; // Keep the temporary directory with the blocking worker.
        let _op = manager.reserve_mod_repair(server_id, &loader, &mc_version)?;
        core::mod_repair::install(&root, &staged.path, &loader, &mc_version, &required_id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Downloads a Modrinth (`.mrpack`) or CurseForge (`.zip`) modpack and turns it into a new profile.
#[tauri::command]
async fn install_modpack_from_catalog(
    app: AppHandle,
    webview: tauri::Webview,
    on_progress: Option<JavaScriptChannelId>,
    st: State<'_, AppState>,
    source: Option<String>,
    project_id: String,
    version_id: Option<String>,
    loader: Option<String>,
    mc_version: Option<String>,
    icon_url: Option<String>,
) -> Result<ImportReport, String> {
    let progress = CatalogProgress::new(webview, on_progress);
    let (def_ram, def_cpu) = {
        let s = st.settings.lock().unwrap();
        (s.default_ram_mb, s.default_cpu_limit)
    };
    let cf_key = resolve_cf_key(&st);
    let is_cf = source.as_deref() == Some("curseforge");

    let chosen = if is_cf {
        match version_id.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            Some(vid) => get_curseforge_file(&cf_key, &project_id, vid).await?,
            None => {
                let vers = get_curseforge_versions(
                    &cf_key,
                    &project_id,
                    Some("modpack"),
                    loader.as_deref(),
                    mc_version.as_deref(),
                )
                .await?;
                vers.into_iter().next().ok_or_else(|| {
                    format!("У сборки CurseForge #{project_id} нет версий для выбранных фильтров")
                })?
            }
        }
    } else {
        match version_id.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            Some(vid) => get_modrinth_version(vid).await?,
            None => {
                let vers = get_modrinth_versions(&project_id, loader.as_deref(), mc_version.as_deref()).await?;
                vers.into_iter()
                    .next()
                    .ok_or_else(|| format!("У сборки {project_id} нет версий для выбранных фильтров"))?
            }
        }
    };

    if chosen.url.is_empty() {
        return Err(
            "Автор сборки отключил скачивание через сторонние лаунчеры на CurseForge — скачайте .zip вручную с curseforge.com и используйте «Импорт .mrpack / .zip»"
                .to_owned(),
        );
    }

    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let archive = st
        .dirs
        .cache
        .join(format!("modpack-{}", sanitize_filename(&chosen.file_name)));
    progress.download(&client, &chosen.url, &archive, chosen.sha1.as_deref()).await?;

    progress.importing();
    let mut report = import_archive_as_instance(
        Some(&app),
        &st.dirs,
        &archive,
        pack_archive::required(&archive)?,
        None,
        def_ram,
        def_cpu,
        Some(cf_key.as_str()),
        &progress,
    )
    .await?;

    if report.instance.icon.is_none() {
        if let Some(u) = icon_url.as_deref().map(str::trim).filter(|s| s.starts_with("http")) {
            if let Ok(resp) = client.get(u).send().await {
                if let Ok(bytes) = resp.bytes().await {
                    if let Some(data_url) = save_instance_icon_bytes(
                        &st.dirs.instance_dir(&report.instance.id),
                        &bytes,
                    ) {
                        report.instance.icon = Some(data_url);
                    }
                }
            }
        }
    }

    let mut list = st.instances.lock().unwrap();
    list.push(report.instance.clone());
    save_json_atomic(&st.dirs.instances_file, &*list)?;
    Ok(report)
}

#[tauri::command]
fn export_modpack_cmd(
    st: State<AppState>,
    instance_id: String,
    dest_path: String,
    server_name: Option<String>,
    server_addr: Option<String>,
) -> Result<String, String> {
    let inst = {
        let list = st.instances.lock().unwrap();
        list.iter()
            .find(|x| x.id == instance_id)
            .cloned()
            .ok_or("Инстанс не найден")?
    };
    let invite = server_addr
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|addr| {
            let sname = server_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(inst.name.as_str());
            (sname.to_owned(), addr.to_owned())
        });
    export_instance_mrpack_with_server(
        &st.dirs,
        &inst,
        PathBuf::from(&dest_path).as_path(),
        invite.as_ref().map(|(n, a)| (n.as_str(), a.as_str())),
    )
}

// ---------------------------------------------------------------- Catalog & Content
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSearchResp {
    pub hits: Vec<CatalogHit>,
    pub total_hits: u64,
}

#[tauri::command]
async fn list_catalog_categories(
    st: State<'_, AppState>,
    source: String,
    project_type: String,
) -> Result<Vec<CatalogCategory>, String> {
    let key = if source == "curseforge" {
        resolve_cf_key(&st)
    } else {
        String::new()
    };
    list_catalog_topics(&source, &project_type, &key).await
}

#[tauri::command]
async fn search_catalog(
    st: State<'_, AppState>,
    source: Option<String>,
    query: String,
    project_type: String,
    loader: Option<String>,
    mc_version: Option<String>,
    category: Option<String>,
    sort: String,
    server_only: bool,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Result<CatalogSearchResp, String> {
    let q = CatalogQuery {
        text: &query,
        project_type: &project_type,
        loader: loader.as_deref(),
        mc_version: mc_version.as_deref(),
        category: category.as_deref(),
        sort: &sort,
        server_only,
        limit: limit.unwrap_or(24),
        offset: offset.unwrap_or(0),
    };
    let (hits, total_hits) = if source.as_deref() == Some("curseforge") {
        search_curseforge(&resolve_cf_key(&st), &q).await?
    } else {
        search_modrinth(&q).await?
    };
    Ok(CatalogSearchResp { hits, total_hits })
}

#[tauri::command]
async fn resolve_pack_link(
    st: State<'_, AppState>,
    source: CatalogProvider,
    project: String,
    version: Option<String>,
    by_id: bool,
) -> Result<core::catalog::pack_links::PackRef, String> {
    let key = if source == CatalogProvider::CurseForge {
        resolve_cf_key(&st)
    } else {
        String::new()
    };
    core::catalog::pack_links::resolve(source, &project, version.as_deref(), by_id, &key).await
}

#[tauri::command]
async fn find_modrinth_project_by_hash(sha1: String) -> Result<Option<String>, String> {
    core::catalog::find_modrinth_project_by_hash(&core::catalog::catalog_client()?, &sha1).await
}

#[tauri::command]
async fn get_catalog_description(
    st: State<'_, AppState>,
    source: CatalogProvider,
    project_id: Option<String>,
    sha1: Option<String>,
) -> Result<Option<String>, String> {
    let key = if source == CatalogProvider::CurseForge {
        resolve_cf_key(&st)
    } else {
        String::new()
    };
    fetch_catalog_description(source, project_id.as_deref(), sha1.as_deref(), &key).await
}

#[tauri::command]
async fn get_catalog_versions(
    st: State<'_, AppState>,
    source: Option<String>,
    project_id: String,
    project_type: Option<String>,
    loader: Option<String>,
    mc_version: Option<String>,
) -> Result<Vec<CatalogVersion>, String> {
    if source.as_deref() == Some("curseforge") {
        let cf_key = resolve_cf_key(&st);
        get_curseforge_versions(
            &cf_key,
            &project_id,
            project_type.as_deref(),
            loader.as_deref(),
            mc_version.as_deref(),
        )
        .await
    } else {
        get_modrinth_versions(&project_id, loader.as_deref(), mc_version.as_deref()).await
    }
}

#[tauri::command]
async fn install_catalog_item(
    webview: tauri::Webview,
    on_progress: Option<JavaScriptChannelId>,
    st: State<'_, AppState>,
    source: Option<String>,
    target_kind: String, // "instance" | "server"
    target_id: String,
    project_id: String,
    project_type: String,
    version_id: Option<String>,
    loader: Option<String>,
    mc_version: Option<String>,
    repair_for: Option<String>,
) -> Result<CatalogInstallReport, String> {
    let progress = CatalogProgress::new(webview, on_progress);
    if let Some(required) = repair_for {
        if target_kind != "server" || project_type != "mod" {
            return Err("Подсказка относится только к модам этого сервера".into());
        }
        let sid = target_id.parse().map_err(|_| "Неверный ID сервера")?;
        let (loader, mc) = (loader.unwrap_or_default(), mc_version.unwrap_or_default());
        let manager = Arc::clone(&st.server_mgr);
        let root = st.dirs.server_dir(sid);
        // Fail early, but don't block starting/removing a server for the duration of an HTTP download.
        drop(manager.reserve_mod_repair(sid, &loader, &mc)?);
        let provider = match source.as_deref() {
            Some("curseforge") => CatalogProvider::CurseForge,
            Some("modrinth") | None => CatalogProvider::Modrinth,
            _ => return Err("Неизвестный каталог".into()),
        };
        let download = core::catalog::repair::download(
            &loader,
            &mc,
            provider,
            &resolve_cf_key(&st),
            &project_id,
            version_id.as_deref(),
            &progress,
        )
        .await?;
        return tauri::async_runtime::spawn_blocking(move || {
            let _op = manager.reserve_mod_repair(sid, &loader, &mc)?;
            download.install(&root, &loader, &mc, &required)
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    // A queued target can be deleted before its turn. Never recreate it as an orphan.
    let root = match target_kind.as_str() {
        "server" => {
            let id: u32 = target_id.parse().map_err(|_| "Неверный ID сервера")?;
            if !st.server_mgr.servers.lock().unwrap().iter().any(|s| s.id == id) {
                return Err("Сервер больше не существует".into());
            }
            st.dirs.server_dir(id)
        }
        "instance" if st.instances.lock().unwrap().iter().any(|i| i.id == target_id) => {
            st.dirs.instance_mc_dir(&target_id)
        }
        _ => return Err("Цель установки больше не существует".into()),
    };
    if source.as_deref() == Some("curseforge") {
        let cf_key = resolve_cf_key(&st);
        install_curseforge_item(
            &cf_key,
            &root,
            &project_id,
            &project_type,
            version_id.as_deref(),
            loader.as_deref(),
            mc_version.as_deref(),
            true,
            &progress,
        )
        .await
    } else {
        install_modrinth_item(
            &st.dirs,
            &root,
            &project_id,
            &project_type,
            version_id.as_deref(),
            loader.as_deref(),
            mc_version.as_deref(),
            true,
            &progress,
        )
        .await
    }
}

#[tauri::command]
fn get_pending_cf_files(st: State<AppState>, instance_id: String) -> Vec<PendingCfFile> {
    let mc_dir = st.dirs.instance_mc_dir(&instance_id);
    load_pending_cf(&mc_dir)
}

#[tauri::command]
fn collect_pending_cf_from_downloads_cmd(
    st: State<AppState>,
    instance_id: String,
    recent_hashes_only: Option<bool>,
) -> Result<CollectPendingResp, String> {
    let mc_dir = st.dirs.instance_mc_dir(&instance_id);
    collect_pending_cf_from_downloads(&mc_dir, recent_hashes_only.unwrap_or(false))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingInstanceUpdate {
    pub instance_id: String,
    pub instance_name: String,
    pub collected: usize,
    pub remaining_count: usize,
}

#[tauri::command]
fn collect_all_pending_cf_from_downloads_cmd(
    st: State<AppState>,
    recent_hashes_only: Option<bool>,
) -> Vec<PendingInstanceUpdate> {
    let insts: Vec<(String, String)> = st
        .instances
        .lock()
        .unwrap()
        .iter()
        .map(|i| (i.id.clone(), i.name.clone()))
        .collect();
    let recent_only = recent_hashes_only.unwrap_or(true);
    let mut out = Vec::new();
    for (id, name) in insts {
        let mc_dir = st.dirs.instance_mc_dir(&id);
        if load_pending_cf(&mc_dir).is_empty() {
            continue;
        }
        if let Ok(res) = collect_pending_cf_from_downloads(&mc_dir, recent_only) {
            out.push(PendingInstanceUpdate {
                instance_id: id,
                instance_name: name,
                collected: res.collected,
                remaining_count: res.remaining.len(),
            });
        }
    }
    out
}

// A direct download endpoint can start a download without ever rendering a document in WebView2.
// Always show the human-facing file page first, including when advancing the queue.
fn pending_cf_page(item: &PendingCfFile) -> Result<tauri::Url, String> {
    let url: tauri::Url = item.page_url.parse().map_err(|e| format!("Некорректная ссылка CurseForge: {e}"))?;
    if url.scheme() != "https" || !matches!(url.host_str(), Some("curseforge.com" | "www.curseforge.com")) {
        return Err("Неверная ссылка на страницу CurseForge".to_owned());
    }
    Ok(url)
}

#[tauri::command]
fn open_cf_webview_downloader(
    app: AppHandle,
    st: State<'_, AppState>,
    instance_id: String,
    start_file_id: Option<u64>,
) -> Result<(), String> {
    let mc_dir = st.dirs.instance_mc_dir(&instance_id);
    let pending = load_pending_cf(&mc_dir);
    if pending.is_empty() {
        return Err("Нет ожидающих скачивания файлов CurseForge".to_owned());
    }
    let first = start_file_id
        .and_then(|fid| pending.iter().find(|p| p.file_id == fid))
        .unwrap_or(&pending[0])
        .clone();

    let parsed_url = pending_cf_page(&first)?;
    // Each window owns its profile, queue and download callback. Reusing one global window
    // retained the previous profile's callback and could install a file into the wrong profile.
    let window_label = format!("cf-downloader-{}", Uuid::new_v4());

    let cache_dir = st.dirs.cache.join("cf_webview");
    let dl_tmp = mc_dir.join("hostdeck").join("cf_dl_tmp").join(&window_label);
    fs::create_dir_all(&cache_dir).map_err(|e| format!("Не удалось создать кэш окна CurseForge: {e}"))?;
    fs::create_dir_all(&dl_tmp).map_err(|e| format!("Не удалось создать папку загрузок CurseForge: {e}"))?;

    let current_file_id = Arc::new(Mutex::new(first.file_id));
    let last_dl_path: Arc<Mutex<Option<PathBuf>>> = Arc::new(Mutex::new(None));

    let cur_id_cb = Arc::clone(&current_file_id);
    let last_path_cb = Arc::clone(&last_dl_path);
    let dl_tmp_cb = dl_tmp.clone();
    let mc_dir_cb = mc_dir.clone();
    let app_cb = app.clone();
    let inst_id_cb = instance_id.clone();
    let label_cb = window_label.clone();

    tauri::WebviewWindowBuilder::new(&app, &window_label, tauri::WebviewUrl::External(parsed_url))
        .title(format!(
            "CurseForge — {} (осталось {})",
            first.mod_name,
            pending.len()
        ))
        .inner_size(980.0, 720.0)
        .center()
        .data_directory(cache_dir)
        .on_download(move |_webview, event| match event {
            tauri::webview::DownloadEvent::Requested { url: _, destination } => {
                let fname = destination
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "mod.jar".to_owned());
                let safe = sanitize_filename(&fname);
                let target = dl_tmp_cb.join(safe);
                *destination = target.clone();
                *last_path_cb.lock().unwrap() = Some(target);
                true
            }
            tauri::webview::DownloadEvent::Finished {
                url: _,
                path,
                success,
            } => {
                if success {
                    let saved = path.or_else(|| last_path_cb.lock().unwrap().take());
                    if let Some(file_path) = saved {
                        let cur_fid = *cur_id_cb.lock().unwrap();
                        match import_paths_for_pending_cf(&mc_dir_cb, &[file_path.clone()], Some(cur_fid)) {
                            Ok(res) if res.collected > 0 => {
                                let _ = fs::remove_file(&file_path);
                                let _ = app_cb.emit("cf-pending-updated", serde_json::json!({
                                    "instanceId": inst_id_cb, "collected": res.collected, "remaining": res.remaining,
                                }));
                                if let Some(next) = res.remaining.first() {
                                    *cur_id_cb.lock().unwrap() = next.file_id;
                                    if let Some(win) = app_cb.get_webview_window(&label_cb) {
                                        let _ = win.set_title(&format!("CurseForge — {} (осталось {})", next.mod_name, res.remaining.len()));
                                        if let Ok(url) = pending_cf_page(next) { let _ = win.navigate(url); }
                                    }
                                } else if let Some(win) = app_cb.get_webview_window(&label_cb) {
                                    let _ = win.close();
                                }
                            }
                            _ => {
                                // Keep unmatched files for recovery; never discard a failed import.
                                if let Some(win) = app_cb.get_webview_window(&label_cb) {
                                    let _ = win.set_title("CurseForge — файл не удалось установить, используйте браузер и Проверить");
                                }
                            }
                        }
                    }
                }
                true
            }
            _ => true,
        })
        .build()
        .map_err(|e| format!("Не удалось открыть встроенное окно загрузки: {e}"))?;

    Ok(())
}

#[tauri::command]
fn dismiss_pending_cf_files(st: State<AppState>, instance_id: String) {
    let mc_dir = st.dirs.instance_mc_dir(&instance_id);
    save_pending_cf(&mc_dir, &[]);
}

fn resolve_content_root(st: &AppState, target_kind: &str, target_id: &str) -> Result<PathBuf, String> {
    if target_kind == "server" {
        let sid: u32 = target_id.parse().map_err(|_| "Неверный ID сервера")?;
        Ok(st.dirs.server_dir(sid))
    } else {
        Ok(st.dirs.instance_mc_dir(target_id))
    }
}

#[tauri::command]
async fn list_installed_content_cmd(
    st: State<'_, AppState>,
    target_kind: String,
    target_id: String,
    project_type: String,
) -> Result<Vec<InstalledMod>, String> {
    let root = resolve_content_root(&st, &target_kind, &target_id)?;
    let cache = st.dirs.cache.clone();
    // Hashing mods and extracting icons from jars must not block the window event loop.
    tauri::async_runtime::spawn_blocking(move || {
        list_installed_content_with_cache(&root, Some(&cache), &project_type)
    })
    .await
    .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModSideCheckResp {
    mods: Vec<crate::core::mod_side_check::SideReport>,
    modrinth_online: bool,
}

#[tauri::command]
async fn check_mod_sides_cmd(st: State<'_, AppState>, instance_id: String) -> Result<ModSideCheckResp, String> {
    if !st.instances.lock().unwrap().iter().any(|i| i.id == instance_id) {
        return Err("Инстанс не найден".into());
    }
    let root = st.dirs.instance_mc_dir(&instance_id);
    let (mods, modrinth_online) = crate::core::mod_side_check::check(&root).await?;
    Ok(ModSideCheckResp { mods, modrinth_online })
}

#[tauri::command]
fn set_mod_side_override_cmd(
    st: State<AppState>,
    target_kind: String,
    target_id: String,
    file: String,
    side_override: String,
) -> Result<(), String> {
    let root = resolve_content_root(&st, &target_kind, &target_id)?;
    set_mod_side_override(&root, &file, &side_override)
}

#[tauri::command]
fn set_content_enabled_batch_cmd(
    st: State<AppState>,
    target_kind: String,
    target_id: String,
    project_type: String,
    files: Vec<String>,
    enabled: bool,
) -> Result<usize, String> {
    let root = resolve_content_root(&st, &target_kind, &target_id)?;
    set_content_enabled_batch(&root, &project_type, &files, enabled)
}

#[tauri::command]
fn delete_content_batch_cmd(
    st: State<AppState>,
    target_kind: String,
    target_id: String,
    project_type: String,
    files: Vec<String>,
) -> Result<usize, String> {
    let root = resolve_content_root(&st, &target_kind, &target_id)?;
    delete_content_batch(&root, &project_type, &files)
}

#[tauri::command]
fn analyze_logs_cmd(st: State<AppState>, kind: String, id: String) -> Result<CrashDiagnosis, String> {
    analyze_logs(&st.dirs, &kind, &id)
}

#[tauri::command]
async fn upload_log_mclogs_cmd(
    st: State<'_, AppState>,
    kind: String,
    id: String,
) -> Result<MclogsUploadResp, String> {
    upload_log_to_mclogs(&st.dirs, &kind, &id).await
}

#[tauri::command]
fn toggle_content_cmd(
    st: State<AppState>,
    target_kind: String,
    target_id: String,
    project_type: String,
    file: String,
) -> Result<bool, String> {
    let root = if target_kind == "server" {
        let sid: u32 = target_id.parse().map_err(|_| "Неверный ID сервера")?;
        st.dirs.server_dir(sid)
    } else {
        st.dirs.instance_mc_dir(&target_id)
    };
    toggle_installed_file(&root, &project_type, &file)
}

#[tauri::command]
fn delete_content_cmd(
    st: State<AppState>,
    target_kind: String,
    target_id: String,
    project_type: String,
    file: String,
) -> Result<(), String> {
    let root = if target_kind == "server" {
        let sid: u32 = target_id.parse().map_err(|_| "Неверный ID сервера")?;
        st.dirs.server_dir(sid)
    } else {
        st.dirs.instance_mc_dir(&target_id)
    };
    delete_installed_file(&root, &project_type, &file)
}

#[tauri::command]
fn delete_catalog_file_cmd(
    st: State<AppState>, target_kind: String, target_id: String, project_type: String,
    file: String, hash: String, source: CatalogProvider, project_id: String,
) -> Result<(), String> {
    match target_kind.as_str() {
        "server" => {
            let id: u32 = target_id.parse().map_err(|_| "Неверный ID сервера")?;
            let _operation = st.server_mgr.reserve_stopped(id)?;
            st.server_mgr.server(id)?;
            core::catalog::delete_catalog_file(&st.dirs.server_dir(id), &project_type, &file, &hash, source, &project_id)
        }
        "instance" => {
            let instances = st.instances.lock().unwrap();
            let instance = instances.iter().find(|i| i.id == target_id).ok_or("Профиль не найден")?;
            if instance.status != "stopped" { return Err("Сначала закройте Minecraft".into()); }
            core::catalog::delete_catalog_file(&st.dirs.instance_mc_dir(&target_id), &project_type, &file, &hash, source, &project_id)
        }
        _ => Err("Неверная цель".into()),
    }
}

// ---------------------------------------------------------------- Worlds
#[tauri::command]
fn list_worlds_cmd(st: State<AppState>, instance_id: String) -> Vec<WorldInfo> {
    let inst_name = st
        .instances
        .lock()
        .unwrap()
        .iter()
        .find(|i| i.id == instance_id)
        .map(|i| i.name.clone())
        .unwrap_or_else(|| instance_id.clone());
    let mut worlds = list_instance_worlds(&st.dirs.instance_mc_dir(&instance_id), &instance_id, &inst_name);
    core::world_icons::apply_icons(&st.dirs, &mut worlds);
    worlds
}

#[tauri::command]
fn list_server_worlds_cmd(st: State<AppState>, server_id: u32) -> Vec<WorldInfo> {
    let srv_name = st
        .server_mgr
        .servers
        .lock()
        .unwrap()
        .iter()
        .find(|s| s.id == server_id)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| format!("Сервер #{server_id}"));
    let mut worlds = list_server_worlds(&st.dirs.server_dir(server_id), server_id, &srv_name);
    core::world_icons::apply_icons(&st.dirs, &mut worlds);
    worlds
}

#[tauri::command]
async fn list_all_worlds_cmd(st: State<'_, AppState>) -> Result<Vec<WorldInfo>, String> {
    let inst_pairs: Vec<(String, String)> = st
        .instances
        .lock()
        .unwrap()
        .iter()
        .map(|i| (i.id.clone(), i.name.clone()))
        .collect();
    let srv_pairs: Vec<(u32, String)> = st
        .server_mgr
        .servers
        .lock()
        .unwrap()
        .iter()
        .map(|s| (s.id, s.name.clone()))
        .collect();

    let dirs = st.dirs.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::new();
        for (id, name) in inst_pairs {
            out.extend(list_instance_worlds(&dirs.instance_mc_dir(&id), &id, &name));
        }
        for (sid, name) in srv_pairs {
            out.extend(list_server_worlds(&dirs.server_dir(sid), sid, &name));
        }
        core::world_icons::apply_icons(&dirs, &mut out);
        out
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_world_icon() -> Result<Option<String>, String> {
    let picked = rfd::AsyncFileDialog::new().set_title("Выберите иконку мира (до 512 КБ)")
        .add_filter("Изображения", &["png", "jpg", "jpeg", "webp", "gif"]).pick_file().await;
    Ok(picked.map(|f| f.path().to_string_lossy().into_owned()))
}

#[tauri::command]
async fn set_world_icon_cmd(st: State<'_, AppState>, source_kind: String, source_id: String, folder: String, image_path: Option<String>) -> Result<(), String> {
    let dirs = st.dirs.clone();
    let world_root = match source_kind.as_str() {
        "instance" => {
            if !st.instances.lock().unwrap().iter().any(|i| i.id == source_id) { return Err("Профиль не найден".into()); }
            dirs.instance_mc_dir(&source_id)
        }
        "server" => {
            let id: u32 = source_id.parse().map_err(|_| "Неверный ID сервера")?;
            if source_id != id.to_string() || !st.server_mgr.servers.lock().unwrap().iter().any(|s| s.id == id) { return Err("Сервер не найден".into()); }
            dirs.server_dir(id)
        }
        _ => return Err("Неверный источник мира".into()),
    };
    tauri::async_runtime::spawn_blocking(move || {
        let worlds = if source_kind == "instance" { list_instance_worlds(&world_root, &source_id, "") }
            else { list_server_worlds(&world_root, source_id.parse().map_err(|_| "Неверный ID сервера")?, "") };
        if !worlds.iter().any(|w| w.folder == folder) { return Err("Мир больше не найден. Обновите список.".into()); }
        let path = image_path.as_deref().filter(|s| !s.is_empty()).map(std::path::Path::new);
        core::world_icons::set_icon(&dirs, &source_kind, &source_id, &folder, path)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn backup_world_cmd(st: State<AppState>, instance_id: String, world_folder: String) -> Result<String, String> {
    backup_world(
        &st.dirs.instance_mc_dir(&instance_id),
        &world_folder,
        &st.dirs.backups.join("worlds"),
    )
}

#[tauri::command]
async fn backup_server_world_cmd(
    st: State<'_, AppState>,
    server_id: u32,
    world_folder: String,
    dimension_folder: Option<String>,
) -> Result<String, String> {
    let dir = st.dirs.server_dir(server_id);
    let out = st.dirs.backups.join("worlds");
    tauri::async_runtime::spawn_blocking(move || {
        backup_server_world(&dir, &world_folder, dimension_folder.as_deref(), &out)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn preview_world_transfer_cmd(
    st: State<'_, AppState>,
    server_id: u32,
) -> Result<TransferPreview, String> {
    st.server_mgr.server(server_id)?;
    let server = st.dirs.server_dir(server_id);
    let history = st.dirs.world_history_dir(server_id);
    tauri::async_runtime::spawn_blocking(move || preview_world_transfer(&server, &history))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn transfer_world_to_server_cmd(
    st: State<'_, AppState>,
    instance_id: String,
    world_folder: String,
    server_id: u32,
    expected: TransferTarget,
) -> Result<TransferResult, String> {
    if !st
        .instances
        .lock()
        .unwrap()
        .iter()
        .any(|i| i.id == instance_id)
    {
        return Err("Профиль не найден".into());
    }
    if st
        .running_instances
        .lock()
        .unwrap()
        .contains_key(&instance_id)
    {
        return Err("Закройте игру в исходном профиле".into());
    }
    let manager = Arc::clone(&st.server_mgr);
    let mc = st.dirs.instance_mc_dir(&instance_id);
    let server = st.dirs.server_dir(server_id);
    let history = st.dirs.world_history_dir(server_id);
    tauri::async_runtime::spawn_blocking(move || {
        let _op = manager.reserve_stopped(server_id)?;
        manager.server(server_id)?;
        transfer_world_to_server(&mc, &world_folder, &server, &history, &expected)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn transfer_server_world_to_instance_cmd(
    st: State<'_, AppState>,
    server_id: u32,
    world_folder: String,
    instance_id: String,
    dimension_folder: Option<String>,
) -> Result<String, String> {
    if !st
        .instances
        .lock()
        .unwrap()
        .iter()
        .any(|i| i.id == instance_id)
    {
        return Err("Профиль для копирования не найден".to_owned());
    }
    let dir = st.dirs.server_dir(server_id);
    let mc_dir = st.dirs.instance_mc_dir(&instance_id);
    tauri::async_runtime::spawn_blocking(move || {
        transfer_server_world_to_instance(&dir, &world_folder, dimension_folder.as_deref(), &mc_dir)
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------- Built-in Servers
#[tauri::command]
async fn list_server_versions_cmd(st: State<'_, AppState>, core: String) -> Result<Vec<String>, String> {
    list_server_versions(&st.dirs, &core).await
}

#[tauri::command]
async fn inspect_server_core_cmd(
    st: State<'_, AppState>,
    server_id: u32,
) -> Result<crate::core::server_core::CoreStatus, String> {
    let dir = st.dirs.server_dir(server_id);
    let srv = st
        .server_mgr
        .servers
        .lock()
        .unwrap()
        .iter()
        .find(|s| s.id == server_id)
        .cloned()
        .ok_or("Сервер не найден")?;
    tauri::async_runtime::spawn_blocking(move || crate::core::server_core::inspect(&dir, &srv))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_server_properties_cmd(
    st: State<AppState>,
    server_id: u32,
) -> Result<HashMap<String, String>, String> {
    let srv = st
        .server_mgr
        .servers
        .lock()
        .unwrap()
        .iter()
        .find(|s| s.id == server_id)
        .cloned()
        .ok_or_else(|| "Сервер не найден".to_owned())?;
    Ok(read_server_properties_map(&st.dirs.server_dir(server_id), &srv))
}

#[tauri::command]
fn save_server_properties_cmd(
    st: State<AppState>,
    server_id: u32,
    props: HashMap<String, String>,
) -> Result<ServerEntry, String> {
    let _op = st.server_mgr.begin_operation(server_id)?; // Do not change level-name mid-install.
    st.server_mgr.server(server_id)?;
    let srv_dir = st.dirs.server_dir(server_id);
    save_server_properties_map(&srv_dir, &props)?;

    let updated = {
        let mut list = st.server_mgr.servers.lock().unwrap();
        let slot = list
            .iter_mut()
            .find(|s| s.id == server_id)
            .ok_or_else(|| "Сервер не найден".to_owned())?;

        if let Some(port) = props
            .get("server-port")
            .and_then(|v| v.trim().parse::<u16>().ok())
        {
            if port >= 1024 {
                slot.port = port;
            }
        }
        if let Some(mp) = props
            .get("max-players")
            .and_then(|v| v.trim().parse::<u32>().ok())
        {
            if mp >= 1 {
                slot.max_players = mp;
            }
        }
        if let Some(sd) = props.get("level-seed") {
            slot.seed = sd.clone();
        }
        for (prop_key, sw_key) in [
            ("online-mode", "onlineMode"),
            ("white-list", "whitelist"),
            ("pvp", "pvp"),
            ("enable-command-block", "commandBlocks"),
            ("allow-flight", "flight"),
        ] {
            if let Some(val) = props.get(prop_key) {
                slot.sw
                    .insert(sw_key.to_owned(), val.trim().eq_ignore_ascii_case("true"));
            }
        }
        slot.clone()
    };
    st.server_mgr.save(&st.dirs);
    Ok(updated)
}

#[tauri::command]
fn create_server_cmd(
    st: State<AppState>,
    name: String,
    core: String,
    mc_version: String,
    port: Option<u16>,
    ram_gb: f64,
) -> ServerEntry {
    let def_cpu = st.settings.lock().unwrap().default_cpu_limit;
    st.server_mgr
        .create_server(&st.dirs, name, core, mc_version, port, ram_gb, def_cpu, None)
}

#[tauri::command]
fn update_server_cmd(st: State<AppState>, server: ServerResources) -> Result<ServerEntry, String> {
    st.server_mgr.update_resources(&st.dirs, server)
}

#[tauri::command]
async fn delete_server_cmd(st: State<'_, AppState>, server_id: u32) -> Result<(), String> {
    let (manager, dirs) = (st.server_mgr.clone(), st.dirs.clone());
    tauri::async_runtime::spawn_blocking(move || manager.delete_server(&dirs, server_id))
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn install_server_core_cmd(
    app: AppHandle,
    st: State<'_, AppState>,
    server_id: u32,
    core: String,
    mc_version: String,
    loader_version: Option<String>,
    eula: bool,
) -> Result<ServerEntry, String> {
    st.server_mgr
        .install_core(
            Some(&app),
            &st.dirs,
            server_id,
            &core,
            &mc_version,
            loader_version.as_deref(),
            eula,
        )
        .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionSyncResp {
    pub server: ServerEntry,
    pub synced_mods: usize,
    pub skipped_client_mods: usize,
}

#[tauri::command]
async fn sync_companion_server_cmd(
    app: AppHandle,
    st: State<'_, AppState>,
    instance_id: String,
) -> Result<CompanionSyncResp, String> {
    let inst = {
        let list = st.instances.lock().unwrap();
        list.iter()
            .find(|x| x.id == instance_id)
            .cloned()
            .ok_or("Инстанс не найден")?
    };
    let def_cpu = st.settings.lock().unwrap().default_cpu_limit;
    let (srv, synced_mods, skipped_client_mods) = st
        .server_mgr
        .sync_companion_server(Some(&app), &st.dirs, &inst, def_cpu)
        .await?;
    {
        let mut list = st.instances.lock().unwrap();
        if let Some(slot) = list.iter_mut().find(|x| x.id == instance_id) {
            slot.companion_server_id = Some(srv.id);
        }
        let _ = save_json_atomic(&st.dirs.instances_file, &*list);
    }
    Ok(CompanionSyncResp {
        server: srv,
        synced_mods,
        skipped_client_mods,
    })
}

#[tauri::command]
async fn create_client_from_server_cmd(
    st: State<'_, AppState>,
    server_id: u32,
) -> Result<core::server_client::ClientSnapshot, String> {
    let (ram, cpu) = {
        let s = st.settings.lock().unwrap();
        (s.default_ram_mb, s.default_cpu_limit)
    };
    let (manager, dirs, instances) = (st.server_mgr.clone(), st.dirs.clone(), st.instances.clone());
    tauri::async_runtime::spawn_blocking(move || {
        core::server_client::create(&dirs, &manager, server_id, ram, cpu, &instances)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn start_server_cmd(app: AppHandle, st: State<AppState>, server_id: u32) -> Result<(), String> {
    let _activity = st.update_gate.activity()?;
    st.server_mgr.start_server(&app, &st.dirs, server_id)
}

#[tauri::command]
async fn stop_server_cmd(
    st: State<'_, AppState>, server_id: u32, force: Option<bool>,
) -> Result<(), String> {
    let (manager, dirs) = (st.server_mgr.clone(), st.dirs.clone());
    tauri::async_runtime::spawn_blocking(move || {
        manager.stop_server_with_mode(&dirs, server_id, force.unwrap_or(false))
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn set_server_quick_commands_cmd(st: State<'_, AppState>, server_id: u32, commands: Vec<String>) -> Result<ServerEntry, String> {
    st.server_mgr.set_quick_commands(&st.dirs, server_id, commands)
}

#[tauri::command]
fn send_server_command_cmd(st: State<AppState>, server_id: u32, command: String) -> Result<(), String> {
    st.server_mgr.send_command(server_id, &command)
}

#[tauri::command]
fn get_server_logs_cmd(st: State<AppState>, server_id: u32) -> String {
    read_server_log(&st.dirs, server_id, 24_000)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupResp {
    pub item: BackupItem,
    pub server: ServerEntry,
}

#[tauri::command]
async fn backup_server_cmd(st: State<'_, AppState>, server_id: u32) -> Result<BackupResp, String> {
    let (manager, dirs) = (st.server_mgr.clone(), st.dirs.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let (item, server) = manager.backup_server(&dirs, server_id)?;
        Ok(BackupResp { item, server })
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn restore_server_backup_cmd(
    st: State<'_, AppState>,
    server_id: u32,
    file: String,
) -> Result<ServerEntry, String> {
    let (manager, dirs) = (st.server_mgr.clone(), st.dirs.clone());
    tauri::async_runtime::spawn_blocking(move || {
        manager.restore_server_backup(&dirs, server_id, &file)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn delete_server_backup_cmd(
    st: State<'_, AppState>,
    server_id: u32,
    file: String,
) -> Result<ServerEntry, String> {
    let (manager, dirs) = (st.server_mgr.clone(), st.dirs.clone());
    tauri::async_runtime::spawn_blocking(move || {
        manager.delete_server_backup(&dirs, server_id, &file)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_server_backups_folder_cmd(st: State<AppState>, server_id: u32) -> Result<(), String> {
    st.server_mgr.server(server_id)?;
    let dir = st.dirs.server_backup_dir(server_id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_external_path_or_url(&dir.to_string_lossy())
}

#[tauri::command]
fn open_world_backups_folder_cmd(st: State<AppState>) -> Result<(), String> {
    let dir = st.dirs.backups.join("worlds");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_external_path_or_url(&dir.to_string_lossy())
}

#[tauri::command]
async fn probe_server_port_cmd(port: u16, check_wan: Option<bool>) -> Value {
    probe_port_with_wan(port, check_wan.unwrap_or(true)).await
}

#[tauri::command]
fn detect_tunnels_cmd() -> Vec<Value> {
    detect_tunnels()
}

#[tauri::command]
async fn get_network_info() -> Value {
    let lan = lan_ip();
    let tunnels = detect_tunnels();
    let wan = wan_ip().await.ok();
    json!({ "lanIp": lan, "wanIp": wan, "tunnels": tunnels })
}

pub fn maybe_run_update_helper() -> bool { update_helper::maybe_run() }

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--ms-oauth") {
        let out_path = args
            .get(pos + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("hostdeck-ms-oauth.json"));
        let cache_dir = args
            .get(pos + 2)
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("hostdeck-ms-oauth-webview"));
        run_ms_oauth_helper(out_path, cache_dir);
        return;
    }

    let cli_launch = parse_cli_launch(&args);

    let dirs = AppDirs::resolve(None);
    let settings: LauncherSettings = load_json_or(&dirs.settings_file, LauncherSettings::default());
    let ipc_port = settings.companion_ipc_port;
    if try_delegate_to_running_launcher(ipc_port, &dirs.root, cli_launch.as_ref()) {
        return;
    }

    let (accounts, account_store_error) = match load_accounts(&dirs.accounts_file) {
        Ok(accounts) => (accounts, None),
        Err(error) => {
            eprintln!("{error}");
            (Vec::new(), Some(error))
        }
    };
    let mut instances: Vec<Instance> = load_json_or(&dirs.instances_file, Vec::new());
    for i in &mut instances {
        i.status = "stopped".to_owned();
    }

    let initial_scale = settings.ui_scale;
    let mgr = Arc::new(ServerManager::load(&dirs));
    let accounts_arc = Arc::new(Mutex::new(accounts));
    let instances_arc = Arc::new(Mutex::new(instances));
    let settings_arc = Arc::new(Mutex::new(settings));
    let ui_health_arc = Arc::new(Mutex::new(UiHealthReport::default()));
    let app_handle_slot: Arc<Mutex<Option<AppHandle>>> = Arc::new(Mutex::new(None));

    spawn_companion_ipc_server(
        ipc_port,
        DiagContext {
            dirs: dirs.clone(),
            accounts: Arc::clone(&accounts_arc),
            instances: Arc::clone(&instances_arc),
            mgr: Arc::clone(&mgr),
            settings: Arc::clone(&settings_arc),
            ui_health: Arc::clone(&ui_health_arc),
            app_handle: Arc::clone(&app_handle_slot),
        },
    );

    let app_state = AppState {
        dirs: dirs.clone(),
        accounts: accounts_arc,
        account_store_error,
        instances: instances_arc,
        settings: settings_arc,
        ui_health: ui_health_arc,
        running_instances: Arc::new(Mutex::new(HashMap::new())),
        server_mgr: Arc::clone(&mgr),
        update_gate: core::update_gate::UpdateGate::default(),
    };

    let app_handle_for_setup = Arc::clone(&app_handle_slot);
    tauri::Builder::default()
        .manage(app_state)
        .manage(core::drop_files::DropSlot::default())
        .manage(core::server_pack::Slot::default())
        .manage(launcher_release::UpdateSlot::default())
        .setup(move |app| {
            *app_handle_for_setup.lock().unwrap() = Some(app.handle().clone());
            apply_ui_scale(app.handle(), initial_scale);

            // System Tray setup
            let show_i = MenuItem::with_id(app, "show", "Открыть HostDeck Launcher", true, None::<&str>)?;
            let reload_i = MenuItem::with_id(app, "reload_ui", "Перезагрузить интерфейс", true, None::<&str>)?;
            let stop_i = MenuItem::with_id(app, "stop_servers", "Остановить все серверы", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Выйти (остановить серверы)", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &reload_i, &stop_i, &quit_i])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("HostDeck Launcher")
                .show_menu_on_left_click(false)
                .on_menu_event(|app_h, ev| {
                    match ev.id.as_ref() {
                        "show" => {
                            if let Some(w) = app_h.get_webview_window("main") {
                                let _ = w.unminimize();
                                let _ = w.show();
                                let _ = w.set_focus();
                            }
                        }
                        "reload_ui" => {
                            if let Some(w) = app_h.get_webview_window("main") {
                                let _ = w.unminimize();
                                let _ = w.show();
                                let _ = w.set_focus();
                                let _ = w.eval("window.location.reload()");
                            }
                        }
                        "stop_servers" | "quit" => {
                            let quit = ev.id.as_ref() == "quit";
                            let app = app_h.clone();
                            tauri::async_runtime::spawn_blocking(move || {
                                if let Err(err) = stop_servers_for_tray(&app, quit) {
                                    if let Some(window) = app.get_webview_window("main") {
                                        let _ = window.show();
                                        let _ = window.set_focus();
                                    }
                                    let _ = app.emit("server-stop-error", err);
                                }
                            });
                        }
                        _ => {}
                    }
                })
                .on_tray_icon_event(|tray, ev| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = ev
                    {
                        let app_h = tray.app_handle();
                        if let Some(w) = app_h.get_webview_window("main") {
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder.build(app)?;

            if let Some((launch_id, launch_qp)) = parse_cli_launch(&std::env::args().collect::<Vec<_>>()) {
                spawn_remote_launch(app.handle().clone(), launch_id, launch_qp);
            }

            // Background server metrics watchdog (every 2s)
            let handle = app.handle().clone();
            let dirs_bg = dirs.clone();
            let mgr_bg = Arc::clone(&mgr);
            std::thread::spawn(move || {
                let mut tick = 0u64;
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    tick += 1;
                    mgr_bg.tick_metrics(&handle, &dirs_bg, tick);
                }
            });

            Ok(())
        })
        .on_window_event(|win, ev| {
            match ev {
                WindowEvent::CloseRequested { api, .. } if win.label() == "main" => {
                    let app_h = win.app_handle();
                    let st = app_h.state::<AppState>();
                    let close_to_tray = st.settings.lock().unwrap().close_to_tray;
                    let has_servers = !st.server_mgr.running.lock().unwrap().is_empty();
                    if close_to_tray || has_servers {
                        api.prevent_close();
                        let _ = win.hide();
                    }
                }
                WindowEvent::Resized(_) if win.label() == "main" => {
                    let app_h = win.app_handle();
                    let st = app_h.state::<AppState>();
                    let minimize_to_tray = st.settings.lock().unwrap().minimize_to_tray;
                    if minimize_to_tray {
                        if let Some(wv) = app_h.get_webview_window("main") {
                            if wv.is_visible().unwrap_or(false) && wv.is_minimized().unwrap_or(false) {
                                let _ = wv.hide();
                            }
                        }
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap,
            launcher_release::check_launcher_release,
            launcher_release::download_launcher_release,
            launcher_release::discard_launcher_release,
            launcher_release::install_launcher_release,
            open_data_dir,
            open_external_target,
            get_instance_storage_cmd,
            clear_instance_logs_cmd,
            open_crash_reports_cmd,
            save_text_file_cmd,
            update_settings,
            report_ui_health,
            hide_to_tray,
            quit_app,
            pick_import_archive,
            pick_export_mrpack,
            pick_instance_icon,
            pick_server_icon,
            read_server_icon_source_cmd,
            set_server_icon_cmd,
            login_offline,
            login_microsoft_webview,
            start_ms_device_code,
            poll_ms_device_code,
            refresh_account,
            select_account,
            delete_account,
            upload_skin_base64,
            list_javas,
            install_java,
            list_mc_versions,
            list_loader_versions_cmd,
            create_instance,
            set_instance_icon_cmd,
            clone_instance_cmd,
            copy_profile_template_cmd,
            create_desktop_shortcut_cmd,
            update_instance,
            delete_instance,
            launch_instance_cmd,
            get_instance_logs,
            import_modpack_cmd,
            begin_dropped_file,
            append_dropped_file,
            install_dropped_file,
            server_import::prepare_dropped_server_pack,
            server_import::prepare_catalog_server_pack,
            server_import::create_server_from_pack,
            server_import::discard_server_pack,
            install_repair_jar,
            discard_dropped_file,
            install_modpack_from_catalog,
            export_modpack_cmd,
            list_catalog_categories,
            search_catalog,
            get_catalog_description,
            find_modrinth_project_by_hash,
            resolve_pack_link,
            get_catalog_versions,
            mod_versions::list_mod_versions,
            mod_versions::change_mod_version,
            install_catalog_item,
            list_installed_content_cmd,
            set_mod_side_override_cmd,
            check_mod_sides_cmd,
            set_content_enabled_batch_cmd,
            delete_content_batch_cmd,
            analyze_logs_cmd,
            upload_log_mclogs_cmd,
            get_pending_cf_files,
            collect_pending_cf_from_downloads_cmd,
            collect_all_pending_cf_from_downloads_cmd,
            open_cf_webview_downloader,
            dismiss_pending_cf_files,
            toggle_content_cmd,
            delete_content_cmd,
            delete_catalog_file_cmd,
            list_worlds_cmd,
            list_server_worlds_cmd,
            list_all_worlds_cmd,
            pick_world_icon,
            set_world_icon_cmd,
            backup_world_cmd,
            backup_server_world_cmd,
            preview_world_transfer_cmd,
            transfer_world_to_server_cmd,
            transfer_server_world_to_instance_cmd,
            create_server_cmd,
            list_server_versions_cmd,
            inspect_server_core_cmd,
            get_server_properties_cmd,
            save_server_properties_cmd,
            update_server_cmd,
            delete_server_cmd,
            install_server_core_cmd,
            sync_companion_server_cmd,
            create_client_from_server_cmd,
            start_server_cmd,
            stop_server_cmd,
            send_server_command_cmd,
            set_server_quick_commands_cmd,
            get_server_logs_cmd,
            backup_server_cmd,
            restore_server_backup_cmd,
            delete_server_backup_cmd,
            open_server_backups_folder_cmd,
            open_world_backups_folder_cmd,
            probe_server_port_cmd,
            detect_tunnels_cmd,
            get_network_info,
        ])
        .run(tauri::generate_context!())
        .expect("error while running HostDeck Launcher");
}

#[cfg(test)]
mod tests {
    #[test]
    fn pending_window_opens_verified_file_page_instead_of_direct_download() {
        let mut item = super::PendingCfFile {
            project_id: 1, file_id: 2, mod_name: "Example".into(), slug: "example".into(),
            file_name: "example.zip".into(), sha1: None, subdir: "resourcepacks".into(),
            page_url: "https://www.curseforge.com/minecraft/texture-packs/example/files/2".into(),
            download_url: "https://www.curseforge.com/api/v1/mods/1/files/2/download".into(),
        };
        assert_eq!(super::pending_cf_page(&item).unwrap().as_str(), item.page_url);
        item.page_url = "https://www.curseforge.com.evil.example/files/2".into();
        assert!(super::pending_cf_page(&item).is_err());
    }

    use crate::core::auth::offline_uuid;
    use crate::core::java::parse_java_major;
    use crate::core::launch::ensure_native_paths;
    use crate::core::loaders::neoforge_mc_version;
    use crate::core::mc_meta::{classpath_artifact, maven_coords_to_relpath, merge_dedup_classpath};
    use crate::core::worlds::{parse_level_dat, NbtVal};
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;
    use std::path::PathBuf;

    #[test]
    fn offline_uuid_is_deterministic_v3() {
        let u1 = offline_uuid("Steve");
        let u2 = offline_uuid("Steve");
        assert_eq!(u1, u2);
        assert_eq!(u1.len(), 32);
        assert_ne!(u1, offline_uuid("Alex"));
    }

    #[test]
    fn maven_coords_parse_correctly() {
        assert_eq!(
            maven_coords_to_relpath("net.fabricmc:fabric-loader:0.16.10"),
            Some("net/fabricmc/fabric-loader/0.16.10/fabric-loader-0.16.10.jar".to_owned())
        );
        assert_eq!(
            maven_coords_to_relpath("org.lwjgl:lwjgl:3.3.3:natives-windows"),
            Some("org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar".to_owned())
        );
    }

    #[test]
    fn java_version_parser_handles_java8_and_java21() {
        assert_eq!(parse_java_major("java version \"1.8.0_401\""), Some(8));
        assert_eq!(parse_java_major("openjdk version \"21.0.5\" 2024-10-15"), Some(21));
    }

    #[test]
    fn nbt_level_dat_parser_reads_world_metadata() {
        // Build minimal gzipped NBT: Compound("") { Compound("Data") { String("LevelName") = "MyWorld", Int("GameType") = 1, Long("RandomSeed") = 42 } }
        let mut raw = Vec::new();
        raw.push(10); // root compound
        raw.extend_from_slice(&0i16.to_be_bytes());
        raw.push(10); // Data compound
        raw.extend_from_slice(&4i16.to_be_bytes());
        raw.extend_from_slice(b"Data");

        raw.push(8); // String LevelName
        raw.extend_from_slice(&9i16.to_be_bytes());
        raw.extend_from_slice(b"LevelName");
        raw.extend_from_slice(&7i16.to_be_bytes());
        raw.extend_from_slice(b"MyWorld");

        raw.push(3); // Int GameType
        raw.extend_from_slice(&8i16.to_be_bytes());
        raw.extend_from_slice(b"GameType");
        raw.extend_from_slice(&1i32.to_be_bytes());

        raw.push(4); // Long RandomSeed
        raw.extend_from_slice(&10i16.to_be_bytes());
        raw.extend_from_slice(b"RandomSeed");
        raw.extend_from_slice(&42i64.to_be_bytes());

        raw.push(0); // end Data
        raw.push(0); // end root

        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&raw).unwrap();
        let compressed = gz.finish().unwrap();

        let data = parse_level_dat(&compressed).unwrap();
        match data.get("LevelName") {
            Some(NbtVal::String(s)) => assert_eq!(s, "MyWorld"),
            other => panic!("unexpected: {other:?}"),
        }
        match data.get("GameType") {
            Some(NbtVal::Int(n)) => assert_eq!(*n, 1),
            other => panic!("unexpected: {other:?}"),
        }
        match data.get("RandomSeed") {
            Some(NbtVal::Long(n)) => assert_eq!(*n, 42),
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn repair_can_only_reserve_the_original_compatible_server() {
        use crate::core::{dirs::AppDirs, server_mgr::ServerManager};
        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::resolve(Some(tmp.path()));
        let manager = ServerManager::load(&dirs);
        let create = |mgr: &ServerManager| {
            mgr.create_server(
                &dirs,
                "SMP".into(),
                "fabric".into(),
                "1.20.1".into(),
                Some(25577),
                2.,
                80,
                None,
            )
            .id
        };
        let sid = create(&manager);
        let manager = ServerManager::load(&dirs); // Existing installations also seed the session ID counter.
        assert!(manager.reserve_mod_repair(sid, "forge", "1.20.1").is_err());
        assert!(manager.reserve_mod_repair(sid, "fabric", "1.21.1").is_err());
        let write = manager.reserve_mod_repair(sid, "fabric", "1.20.1").unwrap();
        assert!(manager.begin_operation(sid).is_err());
        assert!(manager.delete_server(&dirs, sid).is_err());
        drop(write);
        manager.delete_server(&dirs, sid).unwrap();
        assert_ne!(create(&manager), sid);
        assert!(manager.reserve_mod_repair(sid, "fabric", "1.20.1").is_err());
        assert!(!dirs.server_dir(sid).exists());
    }

    #[test]
    fn resource_edits_preserve_game_properties_and_installed_core() {
        use crate::core::{dirs::AppDirs, server_mgr::ServerManager};
        use std::fs;

        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::resolve(Some(tmp.path()));
        let manager = ServerManager::default();
        let srv = manager.create_server(
            &dirs,
            "SMP".into(),
            "fabric".into(),
            "1.20.1".into(),
            Some(25577),
            3.0,
            80,
            None,
        );
        let properties = dirs.server_dir(srv.id).join("server.properties");
        let custom =
            "# edited outside the launcher\nserver-port=25578\nmax-players=32\nview-distance=9\n";
        fs::write(&properties, custom).unwrap();

        // Even legacy clients sending the whole entry do not get to write fields
        // belonging to the properties editor, installation or metrics.
        let request = serde_json::json!({
            "id": srv.id, "name": "Updated", "ramGb": 5.5, "cpuLimit": 65, "jvmArgs": "-XX:+UseG1GC",
            "port": 25565, "maxPlayers": 100, "core": "paper", "command": [], "sw": {}, "status": "running"
        });
        let updated = manager
            .update_resources(&dirs, serde_json::from_value(request).unwrap())
            .unwrap();
        let mut expected = srv;
        expected.name = "Updated".into();
        expected.ram_gb = 5.5;
        expected.cpu_limit = 65;
        expected.jvm_args = "-XX:+UseG1GC".into();
        let expected = serde_json::to_value(expected).unwrap();
        assert_eq!(serde_json::to_value(updated).unwrap(), expected);
        let saved: Vec<serde_json::Value> =
            serde_json::from_slice(&fs::read(dirs.servers_file).unwrap()).unwrap();
        assert_eq!(saved, vec![expected]);
        assert_eq!(fs::read_to_string(properties).unwrap(), custom);
    }

    #[test]
    fn settings_show_tooltips_defaults_to_true_for_legacy_json() {
        let legacy = r#"{"uiScale":100,"minimizeToTray":true,"closeToTray":true,"hideOnGameLaunch":false,"defaultRamMb":4096,"defaultCpuLimit":80,"customMsClientId":"","playitEnabled":false,"zerotierEnabled":false,"companionIpcPort":29485}"#;
        let parsed: crate::models::LauncherSettings = serde_json::from_str(legacy).unwrap();
        assert!(parsed.show_tooltips);
    }

    #[test]
    fn java_version_matches_minecraft_release() {
        use crate::core::java::required_java_for_mc;
        assert_eq!(required_java_for_mc("1.16.5"), 8);
        assert_eq!(required_java_for_mc("1.17.1"), 16);
        assert_eq!(required_java_for_mc("1.20.4"), 17);
        assert_eq!(required_java_for_mc("1.20.5"), 21);
        assert_eq!(required_java_for_mc("1.21.4"), 21);
    }

    #[test]
    fn new_server_uses_random_seed_and_normalized_switches() {
        let tmp = std::env::temp_dir().join(format!("hd-test-srv-{}", uuid::Uuid::new_v4().simple()));
        let dirs = crate::core::dirs::AppDirs::resolve(Some(&tmp));
        let mgr = crate::core::server_mgr::ServerManager::default();
        let entry = mgr.create_server(&dirs, "Test".into(), "Paper".into(), "1.21.4".into(), Some(25599), 2.0, 65, None);
        assert_eq!(entry.seed, "");
        assert_eq!(entry.core, "paper");
        assert_eq!(entry.cpu_limit, 65);
        assert_eq!(entry.sw.get("onlineMode"), Some(&false));
        assert_eq!(entry.sw.get("commandBlocks"), Some(&false));
        assert_eq!(entry.sw.get("flight"), Some(&false));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn launch_vars_expand_legacy_and_modern_offline_placeholders() {
        use std::collections::HashMap;
        let mut vars = HashMap::new();
        vars.insert("auth_player_name", "PlayerOne".to_owned());
        vars.insert("auth_uuid", "0123456789abcdef0123456789abcdef".to_owned());
        vars.insert("auth_access_token", "0".to_owned());
        vars.insert("auth_xuid", "0".to_owned());
        vars.insert("clientid", "0".to_owned());
        vars.insert("user_properties", "{}".to_owned());
        vars.insert("user_type", "legacy".to_owned());

        let args = [
            "--username", "${auth_player_name}",
            "--uuid", "${auth_uuid}",
            "--accessToken", "${auth_access_token}",
            "--clientId", "${clientid}",
            "--xuid", "${auth_xuid}",
            "--userProperties", "${user_properties}",
            "--userType", "${user_type}",
        ];
        let expanded: Vec<String> = args
            .iter()
            .map(|a| crate::core::launch::expand_vars(a, &vars))
            .collect();
        assert!(!expanded.iter().any(|s| s.contains("${")));
        assert_eq!(expanded, vec![
            "--username", "PlayerOne",
            "--uuid", "0123456789abcdef0123456789abcdef",
            "--accessToken", "0",
            "--clientId", "0",
            "--xuid", "0",
            "--userProperties", "{}",
            "--userType", "legacy",
        ]);
    }

    #[test]
    fn classpath_keeps_lwjgl_classes_next_to_natives_jars() {
        // 1.20.1 on Windows: `lwjgl-3.3.1.jar` holds the Java classes, the three `natives-windows*`
        // jars hold only DLLs. Deduplicating by artifact alone kept just the x86 one, so the client
        // started without `org.lwjgl.system.MemoryUtil` (NoClassDefFoundError in RenderSystem).
        let lib = |rel: &str| PathBuf::from("D:/HostDeckData/libraries").join(rel);
        let cp = vec![
            lib("org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1.jar"),
            lib("org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-windows.jar"),
            lib("org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-windows-arm64.jar"),
            lib("org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-windows-x86.jar"),
        ];
        assert_eq!(merge_dedup_classpath(&cp), cp);
    }

    #[test]
    fn classpath_keeps_forge_universal_and_client_jars() {
        let lib = |rel: &str| PathBuf::from("C:/mc/libraries").join(rel);
        let cp = vec![
            lib("net/minecraftforge/forge/1.20.1-47.2.0/forge-1.20.1-47.2.0-universal.jar"),
            lib("net/minecraftforge/forge/1.20.1-47.2.0/forge-1.20.1-47.2.0-client.jar"),
        ];
        assert_eq!(merge_dedup_classpath(&cp), cp);
    }

    #[test]
    fn classpath_dedup_prefers_loader_build_of_same_artifact() {
        let lib = |rel: &str| PathBuf::from("C:/mc/libraries").join(rel);
        let loader_asm = lib("org/ow2/asm/asm/9.6/asm-9.6.jar");
        let vanilla_asm = lib("org/ow2/asm/asm/9.5/asm-9.5.jar");
        // Profile (loader) libraries are listed first and must win over the vanilla build.
        assert_eq!(
            merge_dedup_classpath(&[loader_asm.clone(), vanilla_asm.clone()]),
            vec![loader_asm]
        );
        // Exact duplicates still collapse to a single entry.
        assert_eq!(
            merge_dedup_classpath(&[vanilla_asm.clone(), vanilla_asm.clone()]),
            vec![vanilla_asm]
        );
    }

    #[test]
    fn natives_only_libraries_have_no_classpath_jar() {
        // 1.8.9: jinput-platform / twitch-platform list only natives classifiers. Guessing a main
        // jar from the name made the launcher request a file the JSON never mentions.
        let natives_only: serde_json::Value = serde_json::from_str(
            r#"{
                "downloads": {"classifiers": {"natives-windows": {"path": "net/java/jinput/jinput-platform/2.0.5/jinput-platform-2.0.5-natives-windows.jar", "url": "https://libraries.minecraft.net/net/java/jinput/jinput-platform/2.0.5/jinput-platform-2.0.5-natives-windows.jar"}}},
                "extract": {"exclude": ["META-INF/"]},
                "name": "net.java.jinput:jinput-platform:2.0.5",
                "natives": {"windows": "natives-windows"}
            }"#,
        )
        .unwrap();
        assert!(classpath_artifact(&natives_only).is_none());

        let with_artifact: serde_json::Value = serde_json::from_str(
            r#"{
                "downloads": {"artifact": {"path": "org/lwjgl/lwjgl/lwjgl/2.9.4-nightly-20150209/lwjgl-2.9.4-nightly-20150209.jar"}},
                "name": "org.lwjgl.lwjgl:lwjgl:2.9.4-nightly-20150209"
            }"#,
        )
        .unwrap();
        assert_eq!(
            classpath_artifact(&with_artifact).unwrap()["path"],
            "org/lwjgl/lwjgl/lwjgl/2.9.4-nightly-20150209/lwjgl-2.9.4-nightly-20150209.jar"
        );

        let named_classifier: serde_json::Value = serde_json::from_str(
            r#"{
                "downloads": {"classifiers": {"universal": {"path": "net/minecraftforge/forge/1.12.2-14.23.5.2860/forge-1.12.2-14.23.5.2860-universal.jar"}}},
                "name": "net.minecraftforge:forge:1.12.2-14.23.5.2860:universal"
            }"#,
        )
        .unwrap();
        assert_eq!(
            classpath_artifact(&named_classifier).unwrap()["path"],
            "net/minecraftforge/forge/1.12.2-14.23.5.2860/forge-1.12.2-14.23.5.2860-universal.jar"
        );
    }

    #[test]
    fn legacy_jvm_args_get_native_library_path() {
        // 1.8.9 has no arguments.jvm: the launcher has to add -Djava.library.path itself.
        let mut jvm = vec!["-Xmx2G".to_owned()];
        ensure_native_paths(&mut jvm, "C:/HostDeckData/versions/1.8.9/natives");
        assert!(jvm
            .iter()
            .any(|a| a == "-Djava.library.path=C:/HostDeckData/versions/1.8.9/natives"));

        // 1.20.1 already passes it - it must not be duplicated.
        let mut jvm = vec!["-Djava.library.path=C:/HostDeckData/versions/1.20.1/natives".to_owned()];
        ensure_native_paths(&mut jvm, "C:/HostDeckData/versions/1.20.1/natives");
        assert_eq!(
            jvm.iter().filter(|a| a.starts_with("-Djava.library.path=")).count(),
            1
        );

        // 26.x: sub-directories of the natives dir are created up front.
        let tmp = std::env::temp_dir().join(format!("hd-test-natives-{}", uuid::Uuid::new_v4().simple()));
        let natives = tmp.to_string_lossy().into_owned();
        let mut jvm = vec![
            format!("-Djava.library.path={natives}/java"),
            format!("-Dorg.lwjgl.system.SharedLibraryExtractPath={natives}/lwjgl"),
            "-Dfile.encoding=UTF-8".to_owned(),
        ];
        ensure_native_paths(&mut jvm, &natives);
        assert!(tmp.join("java").is_dir());
        assert!(tmp.join("lwjgl").is_dir());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn neoforge_versions_map_to_minecraft_versions() {
        assert_eq!(neoforge_mc_version("21.1.77").as_deref(), Some("1.21.1"));
        assert_eq!(neoforge_mc_version("21.0.66").as_deref(), Some("1.21"));
        assert_eq!(neoforge_mc_version("21.11.48").as_deref(), Some("1.21.11"));
        assert_eq!(neoforge_mc_version("20.2.93").as_deref(), Some("1.20.2"));
        assert_eq!(neoforge_mc_version("26.3.0.119").as_deref(), Some("26.3"));
        assert_eq!(neoforge_mc_version("26.2.0.95").as_deref(), Some("26.2"));
        assert_eq!(neoforge_mc_version("26.1.2.71").as_deref(), Some("26.1.2"));
        assert_eq!(neoforge_mc_version("26.1.0.71").as_deref(), Some("26.1"));
        assert_eq!(neoforge_mc_version("26.2.0.95-beta"), None);
        assert_eq!(neoforge_mc_version("0.25w14craftmine.3-beta"), None);
    }

    #[test]
    fn client_only_detection_keeps_libraries_and_reads_provides() {
        let tmp = std::env::temp_dir().join(format!("hd-test-client-mod-{}", uuid::Uuid::new_v4().simple()));
        let mods = tmp.join("mods");
        std::fs::create_dir_all(&mods).unwrap();

        let make_jar = |fname: &str, json_str: &str| {
            let f = std::fs::File::create(mods.join(fname)).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
            zw.write_all(json_str.as_bytes()).unwrap();
            zw.finish().unwrap();
        };

        // cloth-config style: no `environment`, only `client` entrypoint, `provides: ["cloth-config2"]`
        make_jar(
            "cloth-config.jar",
            r#"{"id":"cloth-config","entrypoints":{"client":["Example"]},"provides":["cloth-config2"],"custom":{"modmenu":{"badges":["library"]}}}"#,
        );
        // YACL style: explicit `environment: "*"` with only `client` entrypoint
        make_jar(
            "yacl.jar",
            r#"{"id":"yet_another_config_lib_v3","environment":"*","entrypoints":{"client":["Platform"]}}"#,
        );
        // Genuine client-only mod
        make_jar(
            "sodium.jar",
            r#"{"id":"sodium","environment":"client","entrypoints":{"client":["Sodium"]},"provides":["sodium-alias"]}"#,
        );

        assert!(!crate::core::catalog::is_client_only_mod(&tmp, "cloth-config.jar"));
        assert!(!crate::core::catalog::is_client_only_mod(&tmp, "yacl.jar"));
        assert!(crate::core::catalog::is_client_only_mod(&tmp, "sodium.jar"));

        let (ids, _) = crate::core::catalog::read_fabric_id_and_deps(&mods.join("sodium.jar")).unwrap();
        assert_eq!(ids, vec!["sodium".to_owned(), "sodium-alias".to_owned()]);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn tunnel_command_extraction_and_detection_smoke() {
        use crate::core::sys_win::extract_exe_from_cmd_line;

        assert_eq!(
            extract_exe_from_cmd_line(r#""C:\Program Files (x86)\Radmin VPN\RvControlSvc.exe" -service"#),
            Some(PathBuf::from(r"C:\Program Files (x86)\Radmin VPN\RvControlSvc.exe"))
        );
        assert_eq!(
            extract_exe_from_cmd_line(r#"C:\Program Files (x86)\ZeroTier\One\zerotier-one_x64.exe -q"#),
            Some(PathBuf::from(r"C:\Program Files (x86)\ZeroTier\One\zerotier-one_x64.exe"))
        );
        assert_eq!(
            extract_exe_from_cmd_line(r#""C:\Program Files\playit_gg\bin\playit.exe",0"#),
            Some(PathBuf::from(r"C:\Program Files\playit_gg\bin\playit.exe"))
        );
        let tunnels = crate::core::server_mgr::detect_tunnels();
        assert_eq!(tunnels.len(), 3);
        let sim_adapters = vec![
            crate::core::sys_win::WinAdapterIp {
                friendly_name: "Radmin VPN".into(),
                description: "Famatech Radmin VPN Ethernet Adapter".into(),
                ipv4: Some("26.108.65.13".into()),
            },
            crate::core::sys_win::WinAdapterIp {
                friendly_name: "ZeroTier One [8056c2e21c000001]".into(),
                description: "ZeroTier One Virtual Port".into(),
                ipv4: Some("10.147.20.42".into()),
            },
        ];
        assert_eq!(
            crate::core::server_mgr::find_adapter_ip(&sim_adapters, &["radmin", "famatech"]),
            (true, Some("26.108.65.13".into()))
        );
        assert_eq!(
            crate::core::server_mgr::find_adapter_ip(&sim_adapters, &["zerotier"]),
            (true, Some("10.147.20.42".into()))
        );
        use crate::core::server_mgr::eval_radmin_running;
        assert!(!eval_radmin_running(Some(false), true, true));
        assert!(eval_radmin_running(Some(true), false, true));
        assert!(eval_radmin_running(Some(true), true, false));
        assert!(!eval_radmin_running(None, false, true));
        assert!(eval_radmin_running(None, true, false));
        #[cfg(windows)]
        {
            let adapters = crate::core::sys_win::win_list_adapter_ips();
            assert!(!adapters.is_empty());
            for a in &adapters {
                if let Some(ref ip) = a.ipv4 {
                    assert!(ip.parse::<std::net::Ipv4Addr>().is_ok(), "invalid ipv4 from adapter: {ip}");
                }
            }
        }
    }

    #[test]
    fn side_override_and_jar_icon_extraction_work() {
        use crate::core::catalog::{
            extract_icon_bytes_from_archive, is_client_only_mod, set_content_enabled_batch,
            set_mod_side_override,
        };

        let tmp = std::env::temp_dir().join(format!("hd-test-icons-{}", uuid::Uuid::new_v4().simple()));
        let mods = tmp.join("mods");
        std::fs::create_dir_all(&mods).unwrap();

        // Valid 1x1 PNG bytes
        let png_bytes: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];

        let jar_path = mods.join("sodium.jar");
        {
            let f = std::fs::File::create(&jar_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("fabric.mod.json", opts).unwrap();
            zw.write_all(br#"{"id":"sodium","environment":"client","icon":"assets/sodium/icon.png"}"#)
                .unwrap();
            zw.start_file("assets/sodium/icon.png", opts).unwrap();
            zw.write_all(png_bytes).unwrap();
            zw.finish().unwrap();
        }

        let extracted = extract_icon_bytes_from_archive(&jar_path).unwrap();
        assert_eq!(extracted.as_slice(), png_bytes);

        // Default auto detects client-only
        assert!(is_client_only_mod(&tmp, "sodium.jar"));
        // Manual override -> both forces server inclusion
        set_mod_side_override(&tmp, "sodium.jar", "both").unwrap();
        assert!(!is_client_only_mod(&tmp, "sodium.jar"));
        // Batch disable/enable
        assert_eq!(
            set_content_enabled_batch(&tmp, "mod", &["sodium.jar".to_owned()], false).unwrap(),
            1
        );
        assert!(mods.join("sodium.jar.disabled").is_file());
        assert_eq!(
            set_content_enabled_batch(&tmp, "mod", &["sodium.jar.disabled".to_owned()], true).unwrap(),
            1
        );
        assert!(jar_path.is_file());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn crash_diagnosis_parses_mod_java_oom_and_port_errors() {
        use crate::core::diagnostics::parse_crash_diagnosis;

        let d_mod = parse_crash_diagnosis(
            "inst.log",
            "[main/WARN]: Mod resolution failed\n[main/ERROR]: Incompatible mods found!\nMod 'yungscavebiomes' requires version 11.1.136 or later of 'cloth-config'!",
            None,
        );
        assert!(d_mod.has_issue);
        assert!(d_mod.culprit_mod.as_deref().unwrap_or("").contains("yungscavebiomes"));

        let d_java = parse_crash_diagnosis(
            "inst.log",
            "java.lang.UnsupportedClassVersionError: net/example/Mod has been compiled by a more recent version of the Java Runtime (class file version 65.0)",
            None,
        );
        assert!(d_java.summary.contains("Java 21"));

        let d_oom = parse_crash_diagnosis("inst.log", "java.lang.OutOfMemoryError: Java heap space", None);
        assert!(d_oom.summary.contains("OutOfMemoryError"));

        let d_port = parse_crash_diagnosis("srv.log", "[Server thread/WARN]: **** FAILED TO BIND TO PORT!", None);
        assert!(d_port.has_issue);
    }

    #[test]
    fn servers_dat_nbt_clone_and_template_work() {
        use crate::core::dirs::AppDirs;
        use crate::core::importers::{clone_instance, copy_profile_template, encode_servers_dat_nbt};
        use crate::models::{Instance, LoaderKind};

        let nbt = encode_servers_dat_nbt("Zombie Server", "26.108.65.13:25566");
        let root = parse_level_dat(&nbt).unwrap();
        let Some(NbtVal::List(servers)) = root.get("servers") else { panic!("expected servers list") };
        assert_eq!(servers.len(), 1);
        let NbtVal::Compound(entry) = &servers[0] else { panic!("expected entry compound") };
        assert!(matches!(entry.get("ip"), Some(NbtVal::String(ip)) if ip == "26.108.65.13:25566"));

        let tmp = std::env::temp_dir().join(format!("hd-test-clone-{}", uuid::Uuid::new_v4().simple()));
        let dirs = AppDirs::resolve(Some(&tmp));
        let src_mc = dirs.instance_mc_dir("src-pack");
        std::fs::create_dir_all(src_mc.join("mods")).unwrap();
        std::fs::create_dir_all(src_mc.join("saves").join("MyWorld")).unwrap();
        std::fs::write(src_mc.join("options.txt"), "fov:90.0").unwrap();
        std::fs::write(src_mc.join("servers.dat"), &nbt).unwrap();
        std::fs::write(src_mc.join("mods").join("demo.jar"), b"jar").unwrap();

        let src_inst = Instance {
            id: "src-pack".into(),
            name: "Source Pack".into(),
            mc_version: "1.20.1".into(),
            loader: LoaderKind::Fabric,
            loader_version: Some("0.16.5".into()),
            ram_mb: 4096,
            jvm_args: String::new(),
            width: 1280,
            height: 720,
            cpu_limit: 90,
            java_path: None,
            companion_server_id: Some(2),
            source_server_id: None,
            companion_mod_enabled: true,
            status: "stopped".into(),
            last_played: None,
            play_time_sec: 120,
            icon: None,
        };
        let cloned = clone_instance(&dirs, &src_inst, Some("Test Copy"), false).unwrap();
        assert_eq!(cloned.name, "Test Copy");
        assert_eq!(cloned.companion_server_id, None);
        assert!(dirs.instance_mc_dir(&cloned.id).join("mods").join("demo.jar").is_file());
        assert!(!dirs.instance_mc_dir(&cloned.id).join("saves").join("MyWorld").exists());

        let dst_tpl = dirs.instance_mc_dir("fresh-pack");
        std::fs::create_dir_all(&dst_tpl).unwrap();
        assert_eq!(copy_profile_template(&dirs, "src-pack", "fresh-pack", true, true).unwrap(), 2);
        assert_eq!(std::fs::read_to_string(dst_tpl.join("options.txt")).unwrap(), "fov:90.0");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn shortcut_ico_uses_instance_icon_without_hardcode() {
        use crate::core::dirs::AppDirs;
        use crate::core::importers::{png_bytes_to_ico, prepare_instance_shortcut_ico};
        use crate::models::{Instance, LoaderKind};

        let png_1x1: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];

        let ico = png_bytes_to_ico(png_1x1).expect("valid 1x1 PNG converts to ICO");
        assert_eq!(&ico[0..6], &[0, 0, 1, 0, 1, 0]);
        assert_eq!(ico[6], 1);
        assert_eq!(ico[7], 1);

        let tmp = std::env::temp_dir().join(format!("hd-test-ico-{}", uuid::Uuid::new_v4().simple()));
        let dirs = AppDirs::resolve(Some(&tmp));
        let mut inst = Instance {
            id: "demo-pack".into(),
            name: "Demo".into(),
            mc_version: "1.20.1".into(),
            loader: LoaderKind::Quilt,
            loader_version: None,
            ram_mb: 4096,
            jvm_args: String::new(),
            width: 1280,
            height: 720,
            cpu_limit: 90,
            java_path: None,
            companion_server_id: None,
            source_server_id: None,
            companion_mod_enabled: false,
            status: "stopped".into(),
            last_played: None,
            play_time_sec: 0,
            icon: None,
        };
        assert!(prepare_instance_shortcut_ico(&dirs, &inst).is_none());

        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD.encode(png_1x1);
        inst.icon = Some(format!("data:image/png;base64,{b64}"));
        let (ico_path, raw_src) = prepare_instance_shortcut_ico(&dirs, &inst).expect("builds ico from instance icon");
        assert!(raw_src.is_none());
        assert!(ico_path.is_file());
        assert_eq!(&std::fs::read(&ico_path).unwrap()[0..6], &[0, 0, 1, 0, 1, 0]);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cli_launch_parse_and_ipc_delegation() {
        use crate::{parse_cli_launch, same_dir_path, try_delegate_to_running_launcher};
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let a1 = vec!["hd.exe".into(), "--launch".into(), "pack-1".into(), "--quick-play".into(), "3".into()];
        assert_eq!(parse_cli_launch(&a1), Some(("pack-1".into(), Some(3))));

        let a2 = vec!["hd.exe".into(), "--launch=pack-2".into()];
        assert_eq!(parse_cli_launch(&a2), Some(("pack-2".into(), None)));

        let a3 = vec!["hd.exe".into()];
        assert_eq!(parse_cli_launch(&a3), None);

        assert!(same_dir_path("D:/HostDeck/Data/", std::path::Path::new(r"d:\hostdeck\data")));
        assert!(!same_dir_path("D:\\Other\\Data", std::path::Path::new("D:\\HostDeck\\Data")));

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let tmp_dir = std::env::temp_dir().join(format!("hd-ipc-{}", uuid::Uuid::new_v4().simple()));
        let wrong_dir = std::env::temp_dir().join("hd-ipc-wrong");
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let diag_dir = tmp_dir.to_string_lossy().into_owned();

        let srv = std::thread::spawn(move || {
            let mut recorded = Vec::new();
            for _ in 0..5 {
                let (mut st, _) = listener.accept().unwrap();
                let mut buf = [0u8; 2048];
                let n = st.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let line = req.lines().next().unwrap_or("");
                let resp = if line.starts_with("GET /diag ") {
                    serde_json::json!({ "app": "HostDeckLauncher", "dataDir": diag_dir }).to_string()
                } else {
                    recorded.push(req);
                    serde_json::json!({ "accepted": true }).to_string()
                };
                let http = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp.len(),
                    resp
                );
                st.write_all(http.as_bytes()).unwrap();
            }
            recorded
        });

        let target = ("Sodium-Plus".to_owned(), Some(1u32));
        // Wrong dataDir must NOT delegate
        assert!(!try_delegate_to_running_launcher(port, &wrong_dir, Some(&target)));
        // Matching dataDir MUST delegate /diag/launch and /diag/show
        assert!(try_delegate_to_running_launcher(port, &tmp_dir, Some(&target)));
        assert!(try_delegate_to_running_launcher(port, &tmp_dir, None));

        let calls = srv.join().unwrap();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].contains("POST /diag/launch"));
        assert!(calls[0].contains("Sodium-Plus"));
        assert!(calls[0].contains("\"quickPlayServerId\":1"));
        assert!(calls[1].contains("POST /diag/show"));

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn public_ipv4_validation_filters_private_and_ipv6() {
        use crate::core::server_mgr::{
            extract_upnp_control_url, parse_portchecker_open, parse_public_ipv4,
        };

        assert_eq!(parse_public_ipv4("203.0.113.5\n"), Some("203.0.113.5".into()));
        assert_eq!(parse_public_ipv4("\"85.117.44.10\""), Some("85.117.44.10".into()));
        assert_eq!(parse_public_ipv4("192.168.3.2"), None);
        assert_eq!(parse_public_ipv4("127.0.0.1"), None);
        assert_eq!(parse_public_ipv4("10.0.0.1"), None);
        assert_eq!(parse_public_ipv4("2001:db8::1"), None);

        let xml = r#"<root><device><serviceList><service>
            <serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType>
            <controlURL>/ctl/IPConn</controlURL>
        </service></serviceList></device></root>"#;
        let (ctrl, svc) = extract_upnp_control_url("http://192.168.3.1:5000/rootDesc.xml", xml).unwrap();
        assert_eq!(ctrl, "http://192.168.3.1:5000/ctl/IPConn");
        assert_eq!(svc, "urn:schemas-upnp-org:service:WANIPConnection:1");

        let ok_json = r#"{"error":false,"check":[{"port":25568,"status":false}]}"#;
        assert_eq!(parse_portchecker_open(ok_json, 25568), Some(false));
        assert_eq!(parse_portchecker_open(r#"{"check":[{"port":25565,"status":true}]}"#, 25565), Some(true));
    }
}
