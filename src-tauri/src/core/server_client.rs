//! A client is a snapshot of one server on disk, not the latest catalog release
//! and not a companion sync target. Never copy or modify the whole server tree.
use super::{
    catalog::{read_content_meta, write_content_meta, InstalledModMeta},
    client_repair::PackBaseline,
    dirs::{save_json_atomic, AppDirs},
    fs_ops::is_link,
    importers::encode_servers_dat_nbt,
    mod_repair::{jar_name, manifest, physical_directory},
    pack_archive::{new_profile, safe_component, valid_version_id, CLIENT_RESOURCE_TREES},
    server_core::{inspect, CoreStatus},
    server_mgr::ServerManager,
};
use crate::models::{Instance, LoaderKind, ServerEntry};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::{self, ErrorKind, Read, Seek},
    path::Path,
    sync::Mutex,
    time::SystemTime,
};
use walkdir::WalkDir;
use zip::ZipArchive;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ClientSnapshot {
    pub instance: Instance,
    pub copied_mods: usize,
    pub skipped_server_mods: usize,
}

fn versions(
    root: &Path,
    server: &ServerEntry,
) -> Result<(String, LoaderKind, Option<String>), String> {
    let status = inspect(root, server);
    // A server pack can have confirmed versions before its first core install.
    // Never paper over conflicting evidence or substitute "latest" when unpinned.
    if !matches!(status, CoreStatus::Missing) {
        status.check_launch(server)?;
    }
    let detected = match &status {
        CoreStatus::Detected(id) => Some(id),
        _ => None,
    };
    let core = detected
        .map(|id| id.name)
        .unwrap_or(&server.core)
        .to_ascii_lowercase();
    let loader = match core.as_str() {
        "vanilla" | "paper" | "paperclip" | "purpur" | "spigot" | "folia" => LoaderKind::Vanilla,
        "fabric" => LoaderKind::Fabric,
        "quilt" => LoaderKind::Quilt,
        "forge" => LoaderKind::Forge,
        "neoforge" => LoaderKind::NeoForge,
        _ => return Err(format!("Неизвестно, какой клиент нужен для ядра «{core}»")),
    };
    let pinned = |s: &str| valid_version_id(s) && s.bytes().any(|b| b.is_ascii_digit());
    let mc = detected
        .and_then(|id| id.mc_version.as_deref())
        .unwrap_or(&server.mc_version);
    if !pinned(mc) {
        return Err("Нет точной версии Minecraft для клиента".into());
    }
    let version = if loader == LoaderKind::Vanilla {
        None
    } else {
        let v = detected
            .and_then(|id| id.loader_version.as_deref())
            .or(server.loader_version.as_deref());
        let v = v.filter(|s| pinned(s)).ok_or("Неизвестна точная версия загрузчика. Установите ядро сервера и повторите создание клиента.")?;
        Some(v.to_owned())
    };
    Ok((mc.to_owned(), loader, version))
}

fn server_only(
    input: &mut File,
    loader: &LoaderKind,
    record: Option<&InstalledModMeta>,
) -> Result<bool, String> {
    match record.and_then(|m| m.side_override.as_deref()) {
        Some("server") => return Ok(true),
        Some("client" | "both") => return Ok(false),
        _ => (),
    }
    if record.and_then(|m| m.client_side.as_deref()) == Some("unsupported") {
        return Ok(true);
    }
    let mut jar = ZipArchive::new(input).map_err(|_| "файл не является JAR-архивом".to_owned())?;
    let (desc, key) =
        if *loader == LoaderKind::Quilt && jar.index_for_name("quilt.mod.json").is_some() {
            ("quilt.mod.json", "/minecraft/environment")
        } else if matches!(loader, LoaderKind::Fabric | LoaderKind::Quilt)
            && jar.index_for_name("fabric.mod.json").is_some()
        {
            ("fabric.mod.json", "/environment")
        } else {
            // An unknown side (common for Forge libraries) is not evidence of server-only.
            // In particular neither a filename nor a dependency's side describes this mod.
            return Ok(false);
        };
    let body = manifest(&mut jar, desc)?;
    let v: Value = serde_json::from_str(body.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("{desc}: {e}"))?;
    Ok(matches!(
        v.pointer(key).and_then(Value::as_str),
        Some("server" | "dedicated_server")
    ))
}

// Only enabled, top-level mod JARs; plugins, .disabled files, caches and launcher
// companions are not client pack input. Check again before publishing in case a
// catalog install or a manual edit changed the source during a long copy.
fn inventory(mods: &Path) -> Result<BTreeMap<String, (u64, Option<SystemTime>)>, String> {
    let mut files = BTreeMap::new();
    match mods.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(files),
        Ok(m) if m.is_dir() && !is_link(&m) => (),
        _ => return Err("Папка mods сервера недоступна или является ссылкой".into()),
    }
    let mut spelling = HashSet::new();
    for e in fs::read_dir(mods).map_err(|e| e.to_string())? {
        let e = e.map_err(|e| e.to_string())?;
        let filename = e.file_name();
        let lower = filename.to_string_lossy().to_ascii_lowercase();
        if lower.starts_with('.')
            || !lower.ends_with(".jar")
            || matches!(
                lower.as_str(),
                "hostdeck-companion.jar" | "hostdeck-companion-fabric.jar"
            )
        {
            continue;
        }
        let name = filename
            .into_string()
            .map_err(|_| "Некорректная кодировка имени JAR в mods")?;
        jar_name(&name)?;
        if !spelling.insert(lower) {
            return Err(format!("Конфликт имён файлов в mods: {name}"));
        }
        let m = e.path().symlink_metadata().map_err(|e| e.to_string())?;
        if !m.is_file() || is_link(&m) {
            return Err(format!("mods/{name} не является обычным файлом"));
        }
        files.insert(name, (m.len(), m.modified().ok()));
    }
    Ok(files)
}

fn copy_file(input: File, dst: &Path, len: u64) -> io::Result<()> {
    fs::create_dir_all(dst.parent().unwrap())?;
    let mut output = File::create_new(dst)?;
    if io::copy(&mut input.take(len.saturating_add(1)), &mut output)? != len {
        return Err(io::Error::other(
            "Размер файла изменился во время копирования",
        ));
    }
    Ok(())
}

// These are pack resources, not live server configuration. In particular config/
// can contain authentication databases, integration tokens and server-only mod lists.
const SHARED_FILES: &[&str] = &[
    "config/fabric_loader_dependencies.json",
    "config/quilt-loader-overrides.json",
];
fn resource_file(rel: &Path) -> bool {
    SHARED_FILES.iter().any(|p| rel == Path::new(p))
        || CLIENT_RESOURCE_TREES
            .iter()
            .any(|p| rel.starts_with(p) && rel != Path::new(p))
}

fn copy_resources(root: &Path, mc: &Path) -> Result<(), String> {
    let entries = WalkDir::new(root).follow_root_links(false).into_iter().filter_entry(|e| {
        let rel = e.path().strip_prefix(root).unwrap();
        let on_path = CLIENT_RESOURCE_TREES.iter().chain(SHARED_FILES).any(|p| Path::new(p).starts_with(rel));
        !e.file_name().to_string_lossy().starts_with('.') && (on_path || resource_file(rel))
            // level-name can point at a nonstandard directory, even "resources".
            && !(e.depth() > 0 && e.file_type().is_dir() && e.path().join("level.dat").symlink_metadata().is_ok())
    });
    for e in entries {
        let e = e.map_err(|e| e.to_string())?;
        let rel = e.path().strip_prefix(root).unwrap();
        let m = e.path().symlink_metadata().map_err(|e| e.to_string())?;
        if e.depth() != 0 && !e.file_name().to_str().is_some_and(safe_component) {
            return Err(format!("Недопустимое имя файла: {}", rel.display()));
        }
        if is_link(&m) {
            return Err(format!("Ссылка в данных сборки: {}", rel.display()));
        }
        if m.is_dir() {
            continue;
        }
        if !m.is_file() || !resource_file(rel) {
            return Err(format!(
                "Недопустимый файл в данных сборки: {}",
                rel.display()
            ));
        }
        File::open(e.path())
            .and_then(|f| copy_file(f, &mc.join(rel), m.len()))
            .map_err(|e| format!("Не скопировать {}: {e}", rel.display()))?;
    }
    Ok(())
}

/// Resolve the source by ID under its lifecycle reservation. A running server
/// need not stop, but an install, companion sync or delete cannot race the copy.
pub(crate) fn create(
    dirs: &AppDirs,
    manager: &ServerManager,
    id: u32,
    ram_mb: u32,
    cpu_limit: u32,
    instances: &Mutex<Vec<Instance>>,
) -> Result<ClientSnapshot, String> {
    let _op = manager.begin_operation(id)?;
    snapshot(dirs, &manager.server(id)?, ram_mb, cpu_limit, instances)
}

/// The tempdir is also the unique final directory; only the registry publishes it.
fn snapshot(
    dirs: &AppDirs,
    server: &ServerEntry,
    ram_mb: u32,
    cpu_limit: u32,
    instances: &Mutex<Vec<Instance>>,
) -> Result<ClientSnapshot, String> {
    let root = dirs.server_dir(server.id);
    if !physical_directory(&root) {
        return Err("Папка сервера недоступна".into());
    }
    let (mc_version, loader, loader_version) = versions(&root, server)?;
    let (stage, id, mc) = new_profile(dirs, &format!("server-{}-client", server.id))?;
    let dest = mc.join("mods");
    fs::create_dir(&dest).map_err(|e| e.to_string())?;
    let (mut copied_mods, mut skipped_server_mods) = (0, 0);
    if loader != LoaderKind::Vanilla {
        let src = root.join("mods");
        let files = inventory(&src)?;
        let mut meta = read_content_meta(&root)?;
        let mut kept = HashMap::new();
        for (name, (len, _)) in &files {
            let mut input =
                File::open(src.join(name)).map_err(|e| format!("Не открыть mods/{name}: {e}"))?;
            if server_only(&mut input, &loader, meta.get(name))
                .map_err(|e| format!("{name}: {e}"))?
            {
                skipped_server_mods += 1;
                continue;
            }
            // Classify and copy the same open file. Never link a client JAR to its server.
            input
                .rewind()
                .and_then(|()| copy_file(input, &dest.join(name), *len))
                .map_err(|e| format!("Не скопировать mods/{name}: {e}"))?;
            copied_mods += 1;
            if let Some(record) = meta.remove(name) {
                kept.insert(name.clone(), record);
            }
        }
        if !kept.is_empty() {
            write_content_meta(&mc, &kept)?;
        }
        copy_resources(&root, &mc)?;
        PackBaseline::from_bundled(&mc, &mc_version, loader.as_str())?.save(stage.path())?;
        if inventory(&src)? != files {
            return Err("Набор модов сервера изменился. Повторите создание клиента.".into());
        }
    }
    fs::write(
        mc.join("servers.dat"),
        encode_servers_dat_nbt(&server.name, &format!("127.0.0.1:{}", server.port)),
    )
    .map_err(|e| e.to_string())?;
    let instance = Instance {
        id,
        name: format!("{} (Клиент)", server.name),
        mc_version,
        loader,
        loader_version,
        ram_mb: ram_mb.clamp(512, 32768),
        cpu_limit: cpu_limit.clamp(15, 100),
        width: 1280,
        height: 720,
        java_path: None,
        jvm_args: String::new(),
        source_server_id: Some(server.id),
        companion_server_id: None,
        companion_mod_enabled: false,
        icon: None,
        status: "stopped".into(),
        last_played: None,
        play_time_sec: 0,
    };
    let mut list = instances.lock().unwrap();
    if list.iter().any(|i| i.id == instance.id) {
        return Err("ID профиля уже занят".into());
    }
    list.push(instance.clone());
    if let Err(e) = save_json_atomic(&dirs.instances_file, &*list) {
        list.pop();
        return Err(e);
    }
    let _ = stage.keep();
    Ok(ClientSnapshot {
        instance,
        copied_mods,
        skipped_server_mods,
    })
}

#[cfg(test)]
mod tests;
