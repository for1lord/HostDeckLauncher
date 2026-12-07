use crate::core::{
    catalog::{
        mod_versions::{Kind, Target},
        repair, CatalogVersion,
    },
    catalog_progress::CatalogProgress,
    dirs::AppDirs,
    drop_files::DropSlot,
    mod_repair::physical_directory,
    server_core::{inspect, CoreStatus},
    server_mgr::ServerManager,
};
use crate::{models::Instance, resolve_cf_key, AppState};
use serde::Deserialize;
use std::{path::Path, sync::Mutex};
use tauri::{AppHandle, Manager, State};

/// Resolve the registry ID (never a caller-supplied path). Reserve only while
/// inspecting/publishing on disk, not while the user picks a version or downloads.
async fn with_stopped<T: Send + 'static>(
    app: &AppHandle,
    target: &Target,
    work: impl FnOnce(&Target, &Path) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let app = app.clone();
    let target = target.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        in_target(&target, &st.dirs, &st.instances, &st.server_mgr, work)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn in_target<T>(
    target: &Target,
    dirs: &AppDirs,
    profiles: &Mutex<Vec<Instance>>,
    servers: &ServerManager,
    work: impl FnOnce(&Target, &Path) -> Result<T, String>,
) -> Result<T, String> {
    match target.target_kind {
        Kind::Instance => {
            let list = profiles.lock().unwrap(); // same lock that reserves launch/delete
            let inst = list
                .iter()
                .find(|i| i.id == target.target_id)
                .ok_or("Профиль не найден")?;
            if inst.status != "stopped" {
                return Err("Сначала закройте Minecraft".into());
            }
            if inst.loader.as_str() != target.loader || inst.mc_version != target.mc_version {
                return Err("Настройки профиля изменились. Откройте список версий заново.".into());
            }
            if !physical_directory(&dirs.instances)
                || !physical_directory(&dirs.instance_dir(&inst.id))
            {
                return Err("Папка профиля перенаправлена".into());
            }
            work(target, &dirs.instance_mc_dir(&inst.id))
        }
        Kind::Server => {
            let id = target
                .target_id
                .parse()
                .map_err(|_| "Неверный ID сервера")?;
            let _op = servers.reserve_mod_repair(id, &target.loader, &target.mc_version)?;
            let root = dirs.server_dir(id);
            if !physical_directory(&dirs.servers) || !physical_directory(&root) {
                return Err("Папка сервера перенаправлена".into());
            }
            let server = servers.server(id)?;
            if server.status != "stopped" {
                return Err("Сначала остановите сервер".into());
            }
            let core = inspect(&root, &server);
            if !matches!(core, CoreStatus::Missing) {
                core.check_launch(&server)?;
            }
            work(target, &root)
        }
    }
}

#[tauri::command]
pub(crate) async fn list_mod_versions(
    app: AppHandle,
    st: State<'_, AppState>,
    target: Target,
) -> Result<Vec<CatalogVersion>, String> {
    let record = with_stopped(&app, &target, Target::inspect).await?;
    let (source, project) = target.project(&record).await?;
    repair::compatible_versions(
        &target.loader,
        &target.mc_version,
        source,
        &resolve_cf_key(&st),
        &project,
    )
    .await
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Selection {
    Catalog {
        version_id: String,
        #[serde(default)]
        automatic: bool,
        #[serde(default)]
        expected_sha1: Option<String>,
    },
    Local {
        token: String,
    },
    Pin {
        pinned: bool,
    },
}

#[tauri::command]
pub(crate) async fn change_mod_version(
    app: AppHandle,
    st: State<'_, AppState>,
    slot: State<'_, DropSlot>,
    target: Target,
    selection: Selection,
) -> Result<String, String> {
    match selection {
        Selection::Pin { pinned } => {
            with_stopped(&app, &target, move |t, root| t.pin(root, pinned)).await
        }
        Selection::Local { token } => {
            let upload = slot.take(&token)?;
            with_stopped(&app, &target, move |t, root| {
                let upload = upload;
                t.replace(root, &upload.path, None, false)
            })
            .await
        }
        Selection::Catalog {
            version_id,
            automatic,
            expected_sha1,
        } => {
            let record = with_stopped(&app, &target, Target::inspect).await?;
            if automatic && record.version_pinned {
                return Err("Версия закреплена".into());
            }
            let (source, project) = target.project(&record).await?;
            let file = repair::download(
                &target.loader,
                &target.mc_version,
                source,
                &resolve_cf_key(&st),
                &project,
                Some(&version_id),
                &CatalogProgress::default(),
            )
            .await?;
            if let Some(expected) = expected_sha1 {
                verify_preview_hash(file.staged_path(), &expected)?;
            }
            with_stopped(&app, &target, move |t, root| {
                file.replace(t, root, automatic)
            })
            .await
        }
    }
}



fn verify_preview_hash(path: &Path, expected: &str) -> Result<(), String> {
    if expected.len() != 40 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) ||
        !crate::core::fs_ops::sha1_file(path)?.eq_ignore_ascii_case(expected) {
        return Err("Файл версии изменился после проверки. Повторите подбор.".into());
    }
    Ok(())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VerifiedModVersion {
    version: String,
    sha1: String,
}

// Catalog version_number is an arbitrary publisher label (e.g. Sodium uses
// mc1.20.1-0.5.8). Only the actual JAR manifest has the loader version.
#[tauri::command]
pub(crate) async fn verify_suggested_mod_version(
    app: AppHandle, st: State<'_, AppState>, target: Target, version_id: String,
) -> Result<VerifiedModVersion, String> {
    let record = with_stopped(&app, &target, Target::inspect).await?;
    let (source, project) = target.project(&record).await?;
    let file = repair::download_with_limit(&target.loader, &target.mc_version, source, &resolve_cf_key(&st),
        &project, Some(&version_id), &CatalogProgress::default(), 64 * 1024 * 1024).await?;
    with_stopped(&app, &target, move |t, root| verify_staged_version(t, root, file.staged_path())).await
}

fn verify_staged_version(t: &Target, root: &Path, staged: &Path) -> Result<VerifiedModVersion, String> {
    t.inspect(root)?; // hash, location and target status are checked again after the download
    let old = crate::core::mod_repair::jar_identity(&root.join("mods").join(&t.file), &t.loader, Some(&t.mc_version))?;
    let new = crate::core::mod_repair::jar_identity(staged, &t.loader, Some(&t.mc_version))?;
    if old.primary.is_empty() || old.primary != new.primary ||
        matches!((t.target_kind, new.environment.as_deref()),
            (Kind::Server, Some("client")) | (Kind::Instance, Some("server" | "dedicated_server"))) {
        return Err("Версия не соответствует установленному моду или стороне запуска".into());
    }
    let version = new.version.filter(|s| !s.is_empty()).ok_or("В JAR не указана версия мода")?;
    Ok(VerifiedModVersion { version, sha1: crate::core::fs_ops::sha1_file(staged)? })
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConflictTarget {
    target_kind: Kind,
    target_id: String,
    loader: String,
    mc_version: String,
}

impl ConflictTarget {
    fn as_target(&self) -> Target {
        Target { target_kind: self.target_kind, target_id: self.target_id.clone(),
            loader: self.loader.clone(), mc_version: self.mc_version.clone(), file: String::new(), sha1: String::new() }
    }
    fn kind(&self) -> &'static str { if self.target_kind == Kind::Server { "server" } else { "instance" } }
}

#[tauri::command]
pub(crate) async fn plan_mod_conflicts(app: AppHandle, st: State<'_, AppState>, target: ConflictTarget)
    -> Result<Vec<crate::core::conflict_repair::ConflictFile>, String> {
    let dirs = st.dirs.clone();
    let t = target.as_target();
    with_stopped(&app, &t, move |_, root| {
        let (_, log) = crate::core::diagnostics::collect_diagnostic_log_text(&dirs, target.kind(), &target.target_id)?;
        crate::core::conflict_repair::plan(root, &target.loader, &target.mc_version, &log)
    }).await
}

#[tauri::command]
pub(crate) async fn find_conflict_mod(app: AppHandle, target: ConflictTarget, id: String)
    -> Result<Option<crate::core::conflict_repair::ConflictFile>, String> {
    let t = target.as_target();
    with_stopped(&app, &t, move |_, root| {
        crate::core::conflict_repair::find_by_id(root, &target.loader, &target.mc_version, &id)
    }).await
}

#[tauri::command]
pub(crate) async fn disable_conflicting_mod(app: AppHandle, st: State<'_, AppState>, target: ConflictTarget,
    selected: crate::core::conflict_repair::ConflictFile) -> Result<(), String> {
    let dirs = st.dirs.clone();
    let t = target.as_target();
    with_stopped(&app, &t, move |_, root| {
        let (_, log) = crate::core::diagnostics::collect_diagnostic_log_text(&dirs, target.kind(), &target.target_id)?;
        crate::core::conflict_repair::disable(root, &target.loader, &target.mc_version, &log, &selected)
    }).await
}

#[tauri::command]
pub(crate) async fn delete_conflicting_mod(app: AppHandle, st: State<'_, AppState>, target: ConflictTarget,
    selected: crate::core::conflict_repair::ConflictFile) -> Result<(), String> {
    let dirs = st.dirs.clone();
    let t = target.as_target();
    with_stopped(&app, &t, move |_, root| {
        let (_, log) = crate::core::diagnostics::collect_diagnostic_log_text(&dirs, target.kind(), &target.target_id)?;
        crate::core::conflict_repair::delete(root, &target.loader, &target.mc_version, &log, &selected)
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn suggested_version_uses_manifest_not_catalog_label_and_rejects_changed_jar() {
        use std::{fs, io::Write};
        use zip::{write::SimpleFileOptions, ZipWriter};
        fn jar(path: &Path, id: &str, version: &str, environment: &str) {
            let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
            zip.start_file("fabric.mod.json", SimpleFileOptions::default()).unwrap();
            write!(zip, r#"{{"id":"{}","version":"{}","environment":"{}"}}"#, id, version, environment).unwrap();
            zip.finish().unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods"); fs::create_dir(&mods).unwrap();
        let old = mods.join("sodium.jar"); let staged = dir.path().join("new.jar");
        jar(&old, "sodium", "0.5.13+mc1.20.1", "client");
        jar(&staged, "sodium", "0.5.8+mc1.20.1", "client");
        let mut target = Target { target_kind: Kind::Instance, target_id: "profile".into(), loader: "fabric".into(),
            mc_version: "1.20.1".into(), file: "sodium.jar".into(), sha1: crate::core::fs_ops::sha1_file(&old).unwrap() };
        let preview = verify_staged_version(&target, dir.path(), &staged).unwrap();
        assert_eq!(preview.version, "0.5.8+mc1.20.1");
        assert!(verify_preview_hash(&staged, &preview.sha1).is_ok());
        target.target_kind = Kind::Server;
        assert!(verify_staged_version(&target, dir.path(), &staged).is_err());
        target.target_kind = Kind::Instance;
        jar(&staged, "other", "0.5.8", "client");
        assert!(verify_staged_version(&target, dir.path(), &staged).is_err());
        assert!(verify_preview_hash(&staged, &preview.sha1).is_err());
        jar(&old, "sodium", "0.5.14", "client");
        assert!(verify_staged_version(&target, dir.path(), &staged).is_err());
    }

    #[test]
    fn changes_only_the_registered_stopped_target_and_rechecks_a_changed_loader_or_status() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::resolve(Some(tmp.path()));
        let servers = ServerManager::default();
        let srv = servers.create_server(
            &dirs,
            "S1".into(),
            "fabric".into(),
            "1.20.1".into(),
            Some(25565),
            4.0,
            80,
            Some("client".into()),
        );
        let inst: Instance = serde_json::from_value(json!({"id":"client", "name":"Client", "loader":"fabric", "mcVersion":"1.20.1", "ramMb":4096,"jvmArgs":"","width":1280,"height":720,"cpuLimit":80,"companionModEnabled":true,"companionServerId":srv.id,"status":"stopped","playTimeSec":0})).unwrap();
        std::fs::create_dir_all(dirs.instance_mc_dir(&inst.id)).unwrap();
        let profiles = Mutex::new(vec![inst]);
        let open =
            |t: &Target| in_target(t, &dirs, &profiles, &servers, |_, root| Ok(root.to_owned()));
        let mut t = Target {
            target_kind: Kind::Instance,
            target_id: "client".into(),
            loader: "fabric".into(),
            mc_version: "1.20.1".into(),
            file: "row.jar".into(),
            sha1: "0".repeat(40),
        };
        assert_eq!(open(&t).unwrap(), dirs.instance_mc_dir("client"));
        profiles.lock().unwrap()[0].status = "preparing".into();
        assert!(open(&t).is_err());
        profiles.lock().unwrap().clear();
        assert!(open(&t).is_err());
        t.target_kind = Kind::Server;
        t.target_id = srv.id.to_string();
        assert_eq!(open(&t).unwrap(), dirs.server_dir(srv.id));
        {
            let _op = servers.begin_operation(srv.id).unwrap();
            assert!(open(&t).is_err());
        }
        t.loader = "quilt".into();
        assert!(open(&t).is_err());
        t.loader = "fabric".into();
        servers.servers.lock().unwrap()[0].status = "running".into();
        assert!(open(&t).is_err());
        servers.servers.lock().unwrap().clear();
        assert!(open(&t).is_err());
    }
}
