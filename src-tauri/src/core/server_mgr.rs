use crate::core::catalog::{is_client_only_mod, load_content_meta, save_content_meta};
use crate::core::dirs::{save_json_atomic, AppDirs};
use crate::core::fs_ops::{backup_zip, dir_size_bytes, extract_backup_zip, is_link};
use crate::core::loaders::prepare_server_core;
use crate::core::server_core::{inspect, CoreStatus};
use crate::core::sys_linux::{proc_rss_gb, proc_tree_cpu, throttle_loop};
use crate::core::sys_win::{
    find_running_processes, loaded_webview2_loader_path, proc_usage_raw, win_affinity_limit,
    win_close_handle, win_cpu_limit, win_cpu_limit_update, win_find_install_dirs,
    win_list_adapter_ips, win_radmin_power_on, win_service_image_path, RunningProcessMatch,
    WinAdapterIp,
};
use crate::models::{
    Account, BackupItem, CpuLimitApplied, CpuLimitCheck, Instance, LauncherSettings, ServerBackups,
    ServerEntry, ServerResources,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

// Keep the core installer’s command unchanged; override only its Java executable.
fn apply_server_java(command: &mut [String], java: Option<&str>) -> Result<(), String> {
    let Some(java) = java.filter(|p| !p.trim().is_empty()) else { return Ok(()); };
    let executable = command.first_mut().ok_or("Пустая команда запуска сервера")?;
    let name = Path::new(&*executable).file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !name.eq_ignore_ascii_case("java") && !name.eq_ignore_ascii_case("java.exe") && !name.eq_ignore_ascii_case("javaw.exe") {
        return Err("Команда сервера запускается не через Java напрямую; выбранную Java нельзя применить безопасно".into());
    }
    if !Path::new(java).is_file() {
        return Err(format!("Выбранная Java не найдена: {java}. Выберите другую Java в настройках сервера."));
    }
    *executable = java.to_owned();
    Ok(())
}

pub struct RunningServer {
    pub child: Child,
    pub pid: u32,
    pub started_at: Instant,
    pub job_handle: usize,
    pub linux_stop: Option<Arc<AtomicBool>>,
    pub linux_join: Option<JoinHandle<()>>,
    pub prev_cpu_ticks: Option<(u64, Instant)>,
    pub prev_linux_cpu: Option<(f64, Instant)>,
    pub cpu_peak: f64,
}

#[derive(Default)]
pub struct ServerManager {
    pub servers: Mutex<Vec<ServerEntry>>,
    pub running: Mutex<HashMap<u32, RunningServer>>,
    operations: Mutex<HashSet<u32>>,
    last_id: AtomicU32, // Never recycle a queued installation's destination during this session.
}

// Reserve one server across the entire operation, including HTTP awaits / JVM
// startup and shutdown. No mutex guard is held across an await.
pub(crate) struct ServerOperation<'a> {
    manager: &'a ServerManager,
    id: u32,
}
impl Drop for ServerOperation<'_> {
    fn drop(&mut self) {
        self.manager.operations.lock().unwrap().remove(&self.id);
    }
}

impl ServerManager {
    pub fn load(dirs: &AppDirs) -> Self {
        let mut list: Vec<ServerEntry> = crate::core::dirs::load_json_or(&dirs.servers_file, Vec::new());
        for s in &mut list {
            s.status = "stopped".to_owned();
            s.cpu = 0.0;
            s.ram_use_gb = 0.0;
            s.ping_ms = None;
            s.uptime_sec = 0;
            s.cpu_limit_applied = None;
            s.cpu_limit_check = None;
            s.core = s.core.to_lowercase();
            if !s.sw.contains_key("onlineMode") {
                if let Some(&v) = s.sw.get("online") {
                    s.sw.insert("onlineMode".into(), v);
                }
            }
            s.sw.entry("onlineMode".into()).or_insert(false);
            s.sw.entry("whitelist".into()).or_insert(false);
            s.sw.entry("pvp".into()).or_insert(true);
            s.sw.entry("commandBlocks".into()).or_insert(false);
            s.sw.entry("flight".into()).or_insert(false);
            refresh_backups(dirs, s);
        }
        Self {
            last_id: AtomicU32::new(list.iter().map(|s| s.id).max().unwrap_or(0)),
            servers: Mutex::new(list),
            ..Self::default()
        }
    }

    pub(crate) fn begin_operation(&self, sid: u32) -> Result<ServerOperation<'_>, String> {
        if !self.operations.lock().unwrap().insert(sid) {
            return Err("Сервер занят: дождитесь завершения текущей операции".into());
        }
        Ok(ServerOperation {
            manager: self,
            id: sid,
        })
    }

    pub(crate) fn reserve_stopped(&self, sid: u32) -> Result<ServerOperation<'_>, String> {
        let op = self.begin_operation(sid)?;
        if self.running.lock().unwrap().contains_key(&sid) {
            return Err("Сначала остановите сервер".into());
        }
        Ok(op)
    }

    pub(crate) fn reserve_mod_repair(
        &self,
        sid: u32,
        loader: &str,
        mc: &str,
    ) -> Result<ServerOperation<'_>, String> {
        let op = self.reserve_stopped(sid)?;
        let server = self.server(sid)?;
        if !matches!(loader, "fabric" | "quilt" | "forge" | "neoforge") {
            return Err("Выберите сервер с загрузчиком модов".into());
        }
        if !server.core.eq_ignore_ascii_case(loader) || mc.is_empty() || server.mc_version != mc {
            return Err("Загрузчик или версия Minecraft изменились. Проверьте новый лог сервера.".into());
        }
        Ok(op)
    }

    pub fn save(&self, dirs: &AppDirs) {
        let list = self.servers.lock().unwrap();
        let _ = save_json_atomic(&dirs.servers_file, &*list);
    }

    // Pick and assign the port under the same registry lock for all new servers.
    fn next_free_port(list: &[ServerEntry], preferred: u16) -> Option<u16> {
        (preferred..=u16::MAX)
            .find(|p| !list.iter().any(|s| s.port == *p) && TcpListener::bind(("127.0.0.1", *p)).is_ok())
    }

    pub fn create_server(
        &self,
        dirs: &AppDirs,
        name: String,
        core: String,
        mc_version: String,
        port: Option<u16>,
        ram_gb: f64,
        cpu_limit: u32,
        linked_instance_id: Option<String>,
    ) -> ServerEntry {
        let mut list = self.servers.lock().unwrap();
        let chosen_port = port.or_else(|| Self::next_free_port(&list, 25565)).unwrap_or(25565);
        let id = self.last_id.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = fs::remove_file(dirs.logs.join(format!("srv-{id}.log"))); // May belong to a previous session.
        let mut entry = Self::new_entry(id, name, core, mc_version, chosen_port, ram_gb, cpu_limit, linked_instance_id);
        let srv_dir = dirs.server_dir(id);
        let _ = fs::create_dir_all(&srv_dir);
        write_server_properties(&srv_dir, &entry);
        refresh_backups(dirs, &mut entry);
        list.push(entry.clone());
        let _ = save_json_atomic(&dirs.servers_file, &*list);
        entry
    }

    fn new_entry(
        id: u32,
        name: String,
        core: String,
        mc_version: String,
        chosen_port: u16,
        ram_gb: f64,
        cpu_limit: u32,
        linked_instance_id: Option<String>,
    ) -> ServerEntry {
        let mut sw = HashMap::new();
        sw.insert("onlineMode".into(), false);
        sw.insert("whitelist".into(), false);
        sw.insert("pvp".into(), true);
        sw.insert("commandBlocks".into(), false);
        sw.insert("flight".into(), false);

        ServerEntry {
            id,
            name: if name.trim().is_empty() {
                format!("Minecraft Server #{id}")
            } else {
                name
            },
            core: core.to_lowercase(),
            mc_version,
            loader_version: None,
            port: chosen_port,
            ram_gb: ram_gb.clamp(0.5, 32.0),
            max_players: 20,
            seed: String::new(),
            cpu_limit: cpu_limit.clamp(15, 100),
            status: "stopped".into(),
            cpu: 0.0,
            ram_use_gb: 0.0,
            disk_gb: 0.0,
            ping_ms: None,
            uptime_sec: 0,
            linked_instance_id,
            command: vec![
                "java".into(),
                format!("-Xmx{}M", (ram_gb.clamp(0.5, 32.0) * 1024.0) as u32),
                "-jar".into(),
                "server.jar".into(),
                "nogui".into(),
            ],
            sw,
            backups: ServerBackups {
                mode: "weekly".into(),
                count: 0,
                keep: 10,
                size_mb: 0.0,
                last: "—".into(),
                items: Vec::new(),
            },
            cpu_limit_applied: None,
            cpu_limit_check: None,
            jvm_args: String::new(),
            java_path: None,
            icon: None,
            quick_commands: Vec::new(),
        }
    }

    /// Publish a fully staged pack. Reserve a fresh directory (even an orphaned
    /// directory from an older session is not ours). Readers see the new entry
    /// only after both the files and the registry have been saved successfully.
    pub fn publish_server_pack(
        &self,
        dirs: &AppDirs,
        pack: super::server_pack::Prepared,
        choice: super::server_pack::Versions,
        ram_mb: u32,
        cpu_limit: u32,
    ) -> Result<ServerEntry, String> {
        let (core, mc, loader) = pack.info.versions.confirmed(choice)?;
        let mut list = self.servers.lock().unwrap();
        let port = Self::next_free_port(&list, 25565).ok_or("Нет свободного порта для сервера")?;
        let (id, dest) = loop {
            let id = self.last_id.fetch_add(1, Ordering::Relaxed) + 1;
            let dest = dirs.server_dir(id);
            if dirs.server_backup_dir(id).exists() {
                continue;
            }
            match fs::create_dir(&dest) {
                Ok(()) => break (id, dest),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        };
        let mut entry = Self::new_entry(
            id,
            pack.info.name,
            core,
            mc,
            port,
            f64::from(ram_mb) / 1024.0,
            cpu_limit,
            None,
        );
        entry.loader_version = loader;
        let result = (|| {
            for file in fs::read_dir(pack.dir.path()).map_err(|e| e.to_string())? {
                let file = file.map_err(|e| e.to_string())?;
                fs::rename(file.path(), dest.join(file.file_name())).map_err(|e| e.to_string())?;
            }
            try_write_server_properties(&dest, &entry).map_err(|e| e.to_string())?;
            list.push(entry.clone());
            if let Err(e) = save_json_atomic(&dirs.servers_file, &*list) {
                list.pop();
                return Err(e);
            }
            let _ = fs::remove_file(dirs.logs.join(format!("srv-{id}.log")));
            Ok(entry)
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(dest);
        }
        result
    }

    pub async fn install_core(
        &self,
        app: Option<&AppHandle>,
        dirs: &AppDirs,
        sid: u32,
        core: &str,
        mc: &str,
        loader: Option<&str>,
        eula: bool,
    ) -> Result<ServerEntry, String> {
        let op = self.reserve_stopped(sid)?;
        let srv = self.server(sid)?;
        // A pack can pin a loader before its core has been installed.
        let loader = loader.or_else(|| srv.loader_version.as_deref().filter(|_| {
            srv.core == core && srv.mc_version == mc && matches!(inspect(&dirs.server_dir(sid), &srv), CoreStatus::Missing)
        }));
        self.install_reserved(&op, app, dirs, core, mc, loader, eula)
            .await
    }

    pub(crate) fn server(&self, sid: u32) -> Result<ServerEntry, String> {
        self.servers
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.id == sid)
            .cloned()
            .ok_or_else(|| "Сервер не найден".into())
    }

    async fn install_reserved(
        &self,
        op: &ServerOperation<'_>,
        app: Option<&AppHandle>,
        dirs: &AppDirs,
        core: &str,
        mc: &str,
        loader: Option<&str>,
        eula: bool,
    ) -> Result<ServerEntry, String> {
        self.server(op.id)?;
        let dir = dirs.server_dir(op.id);
        let ready = prepare_server_core(app, dirs, &dir, core, mc, loader).await?;

        if eula {
            fs::write(dir.join("eula.txt"), "eula=true\n").map_err(|e| e.to_string())?;
        }
        let mut servers = self.servers.lock().unwrap();
        ready.activate(dirs, &mut servers, op.id, core, mc)
    }

    pub async fn sync_companion_server(
        &self,
        app: Option<&AppHandle>,
        dirs: &AppDirs,
        inst: &Instance,
        default_cpu_limit: u32,
    ) -> Result<(ServerEntry, usize, usize), String> {
        let existing_id = inst.companion_server_id;
        let core_name = match inst.loader {
            crate::models::LoaderKind::Vanilla => "paper",
            crate::models::LoaderKind::Fabric | crate::models::LoaderKind::Quilt => "fabric",
            crate::models::LoaderKind::NeoForge => "neoforge",
            crate::models::LoaderKind::Forge => "forge",
        };

        let sid = {
            let list = self.servers.lock().unwrap();
            existing_id.filter(|id| list.iter().any(|s| s.id == *id))
        }
        .unwrap_or_else(|| {
            self.create_server(
                dirs,
                format!("{} (Сервер)", inst.name),
                core_name.to_owned(),
                inst.mc_version.clone(),
                None,
                (inst.ram_mb as f64 / 1024.0).max(2.0),
                default_cpu_limit,
                Some(inst.id.clone()),
            ).id
        });

        let op = self.reserve_stopped(sid)?;
        let entry = self.server(sid)?;
        let srv_dir = dirs.server_dir(sid);
        let status = inspect(&srv_dir, &entry);
        if matches!(status, CoreStatus::Missing) {
            let compatible_loader = inst.loader_version.as_deref().filter(|_| {
                entry.core == inst.loader.as_str() && entry.mc_version == inst.mc_version
            });
            let loader = entry.loader_version.as_deref().or(compatible_loader);
            self.install_reserved(&op, app, dirs, &entry.core, &entry.mc_version, loader, true).await?;
        } else {
            status.check_launch(&entry)?;
        }

        // Sync non-client-only mods from instance `.minecraft/mods` -> `server/mods`
        let mc_dir = dirs.instance_mc_dir(&inst.id);
        let src_mods = mc_dir.join("mods");
        let dst_mods = srv_dir.join("mods");
        fs::create_dir_all(&dst_mods).map_err(|e| e.to_string())?;

        // Clean existing synced jars first so disabled/deleted mods stay in sync
        if let Ok(rd) = fs::read_dir(&dst_mods) {
            for ent in rd.flatten() {
                if ent.path().is_file() {
                    let _ = fs::remove_file(ent.path());
                }
            }
        }

        let mut synced = 0usize;
        let mut skipped_client = 0usize;
        if src_mods.is_dir() {
            let inst_meta = load_content_meta(&mc_dir);
            let mut srv_meta = HashMap::new();
            let mut candidates: Vec<(String, std::path::PathBuf, bool, Option<(Vec<String>, Vec<String>)>)> = Vec::new();
            if let Ok(rd) = fs::read_dir(&src_mods) {
                for ent in rd.flatten() {
                    let p = ent.path();
                    if !p.is_file() {
                        continue;
                    }
                    let fname = ent.file_name().to_string_lossy().into_owned();
                    if fname.ends_with(".disabled") || fname.starts_with('.') {
                        continue;
                    }
                    let client_only = is_client_only_mod(&mc_dir, &fname);
                    let fabric_info = crate::core::catalog::read_fabric_id_and_deps(&p);
                    candidates.push((fname, p, client_only, fabric_info));
                }
            }

            // Transitive closure: any mod that depends on a client-only mod (including its `provides`
            // aliases) is also skipped so dedicated server never fails on missing client dependencies.
            let mut client_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
            for (_, _, co, info) in &candidates {
                if *co {
                    if let Some((ids, _)) = info {
                        for id in ids {
                            client_ids.insert(id.clone());
                        }
                    }
                }
            }

            loop {
                let mut changed = false;
                for (_, _, co, info) in &mut candidates {
                    if *co {
                        continue;
                    }
                    if let Some((ids, deps)) = info {
                        if deps.iter().any(|d| client_ids.contains(d)) {
                            *co = true;
                            for id in ids {
                                if client_ids.insert(id.clone()) {
                                    changed = true;
                                }
                            }
                        }
                    }
                }
                if !changed {
                    break;
                }
            }

            for (fname, p, client_only, _) in candidates {
                if client_only {
                    skipped_client += 1;
                    continue;
                }
                if fs::copy(&p, dst_mods.join(&fname)).is_ok() {
                    synced += 1;
                    if let Some(m) = inst_meta.get(&fname) {
                        srv_meta.insert(fname, m.clone());
                    }
                }
            }
            save_content_meta(&srv_dir, &srv_meta);
        }

        Ok((self.server(sid)?, synced, skipped_client))
    }

    pub fn start_server(&self, app: &AppHandle, dirs: &AppDirs, sid: u32) -> Result<(), String> {
        let _op = self.begin_operation(sid)?;
        {
            let run = self.running.lock().unwrap();
            if run.contains_key(&sid) {
                return Err("Сервер уже запущен".to_owned());
            }
        }
        let s = self.server(sid)?;
        let srv_dir = dirs.server_dir(sid);
        inspect(&srv_dir, &s).check_launch(&s)?;

        write_server_properties(&srv_dir, &s);
        let _ = fs::write(dirs.logs.join(format!("srv-{sid}.log")), "");
        let _ = app.emit("server-log-reset", sid);

        let mut cmd_parts = apply_ram_flags(&s.command, s.ram_gb);
        apply_server_java(&mut cmd_parts, s.java_path.as_deref())?;
        if !cmd_parts.iter().any(|a| a == "-Dfile.encoding=UTF-8") {
            cmd_parts.insert(1.min(cmd_parts.len()), "-Dfile.encoding=UTF-8".into());
        }
        let extra_jvm: Vec<String> = s
            .jvm_args
            .split_whitespace()
            .filter(|tok| !tok.starts_with("-Xmx") && !tok.starts_with("-Xms"))
            .map(str::to_owned)
            .collect();
        if !extra_jvm.is_empty() && !cmd_parts.is_empty() {
            let insert_at = 1.min(cmd_parts.len());
            cmd_parts.splice(insert_at..insert_at, extra_jvm);
        }

        let mut cmd = Command::new(&cmd_parts[0]);
        cmd.args(&cmd_parts[1..])
            .current_dir(&srv_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);

        let mut child = cmd.spawn().map_err(|e| format!("Не удалось запустить сервер: {e}"))?;
        let pid = child.id();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let (applied, job_handle, linux_stop, linux_join) = apply_cpu_cap(pid, s.cpu_limit);

        {
            let mut run = self.running.lock().unwrap();
            run.insert(
                sid,
                RunningServer {
                    child,
                    pid,
                    started_at: Instant::now(),
                    job_handle,
                    linux_stop,
                    linux_join,
                    prev_cpu_ticks: None,
                    prev_linux_cpu: None,
                    cpu_peak: 0.0,
                },
            );
        }
        {
            let mut list = self.servers.lock().unwrap();
            if let Some(item) = list.iter_mut().find(|x| x.id == sid) {
                item.status = "running".to_owned();
                item.cpu_limit_applied = Some(applied);
                item.cpu_limit_check = None;
            }
            let _ = save_json_atomic(&dirs.servers_file, &*list);
        }

        for stream_opt in [
            stdout.map(|st| Box::new(st) as Box<dyn Read + Send>),
            stderr.map(|st| Box::new(st) as Box<dyn Read + Send>),
        ] {
            if let Some(stream) = stream_opt {
                let app_ev = app.clone();
                let dirs_c = dirs.clone();
                std::thread::spawn(move || {
                    let reader = BufReader::new(stream);
                    for line in reader.lines().flatten() {
                        append_server_log(&dirs_c, sid, &line);
                        let _ = app_ev.emit("server-log", json!({ "id": sid, "line": line }));
                    }
                });
            }
        }

        let app_net = app.clone();
        let port = s.port;
        std::thread::spawn(move || {
            let lan = lan_ip();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let (upnp_ok, wan, wan_open) = if let Ok(rt) = rt {
                rt.block_on(async {
                    let upnp = try_upnp_forward(&lan, port).await;
                    let wip = wan_ip().await.ok();
                    let open = match wip.as_deref() {
                        Some(ip) => check_wan_port_open(ip, port).await,
                        None => None,
                    };
                    (upnp, wip, open)
                })
            } else {
                (false, None, None)
            };
            let _ = app_net.emit(
                "server-net-probe",
                json!({
                    "serverId": sid,
                    "port": port,
                    "upnpOk": upnp_ok,
                    "wanIp": wan,
                    "wanOpen": wan_open,
                }),
            );
        });
        Ok(())
    }

    pub fn send_command(&self, sid: u32, command: &str) -> Result<(), String> {
        let mut run = self.running.lock().unwrap();
        let rs = run.get_mut(&sid).ok_or("Сервер остановлен")?;
        if let Some(ref mut stdin) = rs.child.stdin {
            let line = format!("{}\n", command.trim_end());
            stdin.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
            stdin.flush().map_err(|e| e.to_string())?;
            Ok(())
        } else {
            Err("stdin недоступен".to_owned())
        }
    }

    pub fn delete_server(&self, dirs: &AppDirs, sid: u32) -> Result<(), String> {
        let _op = self.begin_operation(sid)?;
        self.server(sid)?;
        self.stop_server_inner(dirs, sid)?;
        // Keep the entry until its directory has been removed successfully.
        if let Err(e) = fs::remove_dir_all(dirs.server_dir(sid)) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(e.to_string());
            }
        }
        let mut list = self.servers.lock().unwrap();
        list.retain(|s| s.id != sid);
        save_json_atomic(&dirs.servers_file, &*list)
    }

    pub fn stop_server(&self, dirs: &AppDirs, sid: u32) -> Result<(), String> {
        self.stop_server_with_mode(dirs, sid, false)
    }

    pub fn stop_server_with_mode(&self, dirs: &AppDirs, sid: u32, force: bool) -> Result<(), String> {
        let _op = self.begin_operation(sid)?;
        self.stop_server_inner_with_timeout(dirs, sid, force, server_stop_timeout())
    }

    fn stop_server_inner(&self, dirs: &AppDirs, sid: u32) -> Result<(), String> {
        self.stop_server_inner_with_timeout(dirs, sid, false, server_stop_timeout())
    }

    fn stop_server_inner_with_timeout(
        &self, dirs: &AppDirs, sid: u32, force: bool, grace_period: Duration,
    ) -> Result<(), String> {
        // Keep the child in the map until the process exits, including on a
        // timeout. This prevents a second start and allows an explicit retry.
        let was_running = {
            let mut running = self.running.lock().unwrap();
            if let Some(rs) = running.get_mut(&sid) {
                if rs.child.try_wait().map_err(|e| e.to_string())?.is_none() {
                    if force {
                        kill_process_tree(rs.pid);
                        if let Err(e) = rs.child.kill() {
                            if rs.child.try_wait().map_err(|e| e.to_string())?.is_none() {
                                return Err(format!("Не удалось завершить сервер: {e}"));
                            }
                        }
                    } else {
                        let stdin = rs.child.stdin.as_mut().ok_or("Нет доступа к консоли сервера")?;
                        let sent = stdin.write_all(b"stop\n").and_then(|_| stdin.flush());
                        if let Err(e) = sent {
                            if e.kind() != std::io::ErrorKind::BrokenPipe {
                                return Err(format!("Не удалось отправить команду stop: {e}"));
                            }
                            // The JVM may already be shutting down.
                        }
                    }
                    release_running_cap(rs);
                }
                true
            } else {
                false
            }
        };
        if was_running {
            {
                let mut servers = self.servers.lock().unwrap();
                if let Some(item) = servers.iter_mut().find(|x| x.id == sid) {
                    item.status = "stopping".into();
                    item.cpu_limit_applied = None;
                    item.cpu_limit_check = None;
                }
            }

            let timeout = if force { Duration::from_secs(10) } else { grace_period };
            let result = self.wait_for_server_exit(sid, timeout);
            if !matches!(result, Ok(true)) {
                let running = self.running.lock().unwrap();
                if running.contains_key(&sid) {
                    let mut servers = self.servers.lock().unwrap();
                    if let Some(item) = servers.iter_mut().find(|x| x.id == sid) {
                        item.status = "running".into();
                    }
                    return Err(match result {
                        Err(err) => err,
                        _ if force => "Не удалось дождаться завершения процесса сервера".into(),
                        _ => format!(
                            "Сервер не остановился за {} с. Процесс не завершён принудительно. Дождитесь сохранения или выберите «Принудительно остановить».",
                            timeout.as_secs(),
                        ),
                    });
                }
                // A background tick may have observed the exit just after timeout.
            }
        }

        let mut list = self.servers.lock().unwrap();
        if let Some(item) = list.iter_mut().find(|x| x.id == sid) {
            item.status = "stopped".to_owned();
            item.cpu = 0.0;
            item.ram_use_gb = 0.0;
            item.ping_ms = None;
            item.uptime_sec = 0;
            item.cpu_limit_applied = None;
            item.cpu_limit_check = None;
        }
        let _ = save_json_atomic(&dirs.servers_file, &*list);
        Ok(())
    }

    fn wait_for_server_exit(&self, sid: u32, timeout: Duration) -> Result<bool, String> {
        let deadline = Instant::now() + timeout;
        loop {
            let exited = {
                let mut running = self.running.lock().unwrap();
                let exited = match running.get_mut(&sid) {
                    None => true, // A metrics tick already reaped the process.
                    Some(rs) => rs.child.try_wait().map_err(|e| e.to_string())?.is_some(),
                };
                if exited {
                    if let Some(mut rs) = running.remove(&sid) {
                        release_running_cap(&mut rs);
                    }
                }
                exited
            };
            if exited {
                return Ok(true);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(false);
            }
            std::thread::sleep(remaining.min(Duration::from_millis(200)));
        }
    }

    pub fn stop_all(&self, dirs: &AppDirs) -> Result<(), String> {
        let sids: Vec<u32> = self.running.lock().unwrap().keys().copied().collect();
        let failures = std::thread::scope(|scope| {
            let workers: Vec<_> = sids.into_iter().map(|sid| {
                (sid, scope.spawn(move || self.stop_server(dirs, sid)))
            }).collect();
            workers.into_iter().filter_map(|(sid, worker)| {
                match worker.join() {
                    Ok(Ok(())) => None,
                    Ok(Err(err)) => Some(format!("S{sid}: {err}")),
                    Err(_) => Some(format!("S{sid}: ошибка остановки")),
                }
            }).collect::<Vec<_>>()
        });
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("\n"))
        }
    }

    /// Read a selected image for browser-side conversion; never trust its extension.
    pub fn read_server_icon_source(path: &Path) -> Result<String, String> {
        const LIMIT: u64 = 512 * 1024;
        let file = fs::File::open(path).map_err(|e| format!("Не открыть изображение: {e}"))?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.len() > LIMIT { return Err("Размер иконки не должен превышать 512 КБ".into()); }
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        crate::core::catalog::bytes_to_data_url(&bytes)
            .ok_or_else(|| "Поддерживаются только PNG, JPEG, WEBP или GIF размером до 512 КБ".into())
    }

    /// Update the launcher avatar and Minecraft icon together. Reset only clears
    /// the launcher avatar: Minecraft's current icon is never silently deleted.
    pub fn set_server_icon(&self, dirs: &AppDirs, sid: u32, png: Option<&str>) -> Result<ServerEntry, String> {
        use base64::Engine as _;
        let _operation = self.begin_operation(sid)?;
        let bytes = match png {
            None => None,
            Some(data) => {
                let encoded = data.strip_prefix("data:image/png;base64,").ok_or("Ожидается PNG")?;
                if encoded.len() > 128 * 1024 { return Err("Изображение слишком велико".into()); }
                let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).map_err(|_| "Некорректное изображение")?;
                let dimensions = image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png)
                    .into_dimensions().map_err(|e| format!("Некорректный PNG: {e}"))?;
                if dimensions != (64, 64) { return Err("Иконка Minecraft должна быть 64×64 пикселя".into()); }
                image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
                    .map_err(|e| format!("Некорректный PNG: {e}"))?;
                Some(bytes)
            }
        };
        let mut list = self.servers.lock().unwrap();
        let idx = list.iter().position(|s| s.id == sid).ok_or("Сервер не найден")?;
        let icon_path = dirs.server_dir(sid).join("server-icon.png");
        let mut backup = None;
        let mut created_icon = false;
        if let Some(ref bytes) = bytes {
            let dir = dirs.server_dir(sid);
            if !dir.is_dir() { return Err("Папка сервера не найдена".into()); }
            match fs::symlink_metadata(&icon_path) {
                Ok(meta) => {
                    if !meta.file_type().is_file() { return Err("server-icon.png не является обычным файлом".into()); }
                    let backup_dir = dirs.root.join("server-icon-backups").join(sid.to_string());
                    fs::create_dir_all(&backup_dir).map_err(|e| format!("Не создать папку резервных копий: {e}"))?;
                    let path = backup_dir.join(format!("{}.png", uuid::Uuid::new_v4()));
                    fs::copy(&icon_path, &path).map_err(|e| format!("Не сохранить прежнюю иконку: {e}"))?;
                    backup = Some(path);
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => created_icon = true,
                Err(e) => return Err(format!("Не проверить иконку сервера: {e}")),
            }
            let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
            tmp.write_all(bytes).map_err(|e| format!("Не записать иконку: {e}"))?;
            tmp.persist(&icon_path).map_err(|e| format!("Не установить server-icon.png: {}", e.error))?;
        }
        let old = std::mem::replace(&mut list[idx].icon, png.map(str::to_owned));
        if let Err(e) = save_json_atomic(&dirs.servers_file, &*list) {
            list[idx].icon = old;
            let rollback = if let Some(ref path) = backup { fs::copy(path, &icon_path).map(|_| ()) }
                else if created_icon { fs::remove_file(&icon_path) } else { Ok(()) };
            return Err(match rollback { Ok(()) => e, Err(r) => format!("{e}; не удалось восстановить server-icon.png: {r}. Резервная копия: {}", backup.as_ref().map(|p| p.display().to_string()).unwrap_or_default()) });
        }
        Ok(list[idx].clone())
    }

    pub fn set_quick_commands(&self, dirs: &AppDirs, sid: u32, commands: Vec<String>) -> Result<ServerEntry, String> {
        if commands.len() > 30 { return Err("Можно сохранить не более 30 команд".into()); }
        let mut clean = Vec::new();
        for command in commands {
            let command = command.trim();
            if command.is_empty() || command.len() > 256 || command.chars().any(char::is_control) {
                return Err("Команда должна быть непустой, не длиннее 256 байт и без управляющих символов".into());
            }
            if clean.iter().any(|c: &String| c == command) { return Err("Такая команда уже добавлена".into()); }
            clean.push(command.to_owned());
        }
        let mut list = self.servers.lock().unwrap();
        let idx = list.iter().position(|s| s.id == sid).ok_or("Сервер не найден")?;
        let old = std::mem::replace(&mut list[idx].quick_commands, clean);
        if let Err(error) = save_json_atomic(&dirs.servers_file, &*list) {
            list[idx].quick_commands = old;
            return Err(error);
        }
        Ok(list[idx].clone())
    }

    pub fn update_resources(
        &self,
        dirs: &AppDirs,
        resources: ServerResources,
    ) -> Result<ServerEntry, String> {
        {
            let mut list = self.servers.lock().unwrap();
            let server = list
                .iter_mut()
                .find(|s| s.id == resources.id)
                .ok_or("Сервер не найден")?;
            server.name = resources.name;
            server.ram_gb = resources.ram_gb;
            server.jvm_args = resources.jvm_args;
            if let Some(java) = resources.java_path {
                server.java_path = if java.trim().is_empty() { None } else { Some(java) };
            }
            if server.cpu_limit == resources.cpu_limit {
                let updated = server.clone();
                save_json_atomic(&dirs.servers_file, &*list)?;
                return Ok(updated);
            }
        }
        self.update_cpu_limit_live(dirs, resources.id, resources.cpu_limit)?;
        self.server(resources.id)
    }

    pub fn update_cpu_limit_live(&self, dirs: &AppDirs, sid: u32, new_limit: u32) -> Result<(), String> {
        let clean = new_limit.clamp(5, 100);
        let mut applied_opt = None;
        {
            let mut run = self.running.lock().unwrap();
            if let Some(rs) = run.get_mut(&sid) {
                if clean >= 100 {
                    release_running_cap(rs);
                    applied_opt = Some(CpuLimitApplied {
                        limit: 100,
                        how: "off".into(),
                        note: "без ограничения — сервер может занять все ядра".into(),
                    });
                } else if rs.job_handle != 0 && win_cpu_limit_update(rs.job_handle, clean) {
                    rs.cpu_peak = 0.0;
                    applied_opt = Some(CpuLimitApplied {
                        limit: clean,
                        how: "job".into(),
                        note: format!("жёсткий лимит {clean}% от всего процессора (Windows Job Object)"),
                    });
                } else {
                    release_running_cap(rs);
                    let (app, jh, ls, lj) = apply_cpu_cap(rs.pid, clean);
                    rs.job_handle = jh;
                    rs.linux_stop = ls;
                    rs.linux_join = lj;
                    rs.cpu_peak = 0.0;
                    applied_opt = Some(app);
                }
            }
        }
        {
            let mut list = self.servers.lock().unwrap();
            if let Some(item) = list.iter_mut().find(|x| x.id == sid) {
                item.cpu_limit = clean;
                if applied_opt.is_some() {
                    item.cpu_limit_applied = applied_opt;
                    item.cpu_limit_check = None;
                }
            }
            save_json_atomic(&dirs.servers_file, &*list)?;
        }
        Ok(())
    }

    pub fn backup_server(&self, dirs: &AppDirs, sid: u32) -> Result<(BackupItem, ServerEntry), String> {
        let _op = self.begin_operation(sid)?;
        let srv_dir = dirs.server_dir(sid);
        let bkp_dir = dirs.server_backup_dir(sid);
        fs::create_dir_all(&bkp_dir).map_err(|e| e.to_string())?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let file = format!("backup-{now}-{}.zip", uuid::Uuid::new_v4().simple());
        let dst = bkp_dir.join(&file);
        let stats = backup_zip(&srv_dir, Some(&bkp_dir), &dst)?;
        let item = BackupItem {
            file,
            size_mb: (stats.zip_bytes as f64 / 1048576.0 * 100.0).round() / 100.0,
            mtime: now as i64,
        };
        let updated = {
            let mut list = self.servers.lock().unwrap();
            let slot = list
                .iter_mut()
                .find(|x| x.id == sid)
                .ok_or_else(|| "Сервер не найден".to_owned())?;
            refresh_backups(dirs, slot);
            let snap = slot.clone();
            let _ = save_json_atomic(&dirs.servers_file, &*list);
            snap
        };
        Ok((item, updated))
    }

    fn backup_archive_path(bdir: &Path, file: &str) -> Result<PathBuf, String> {
        let bad = file.is_empty()
            || file.trim() != file
            || !file.starts_with("backup-")
            || !file.ends_with(".zip")
            || file.contains('/')
            || file.contains('\\')
            || file.contains(':')
            || file.contains('\0')
            || file.contains("..");
        if bad {
            return Err("Некорректное имя резервной копии".into());
        }
        let path = bdir.join(file);
        let meta = fs::symlink_metadata(&path).map_err(|_| "Резервная копия не найдена".to_owned())?;
        if !meta.is_file() || is_link(&meta) {
            return Err("Некорректный файл резервной копии".into());
        }
        Ok(path)
    }

    pub fn restore_server_backup(
        &self,
        dirs: &AppDirs,
        sid: u32,
        file: &str,
    ) -> Result<ServerEntry, String> {
        let _op = self.reserve_stopped(sid)?;
        self.server(sid)?;
        let bdir = dirs.server_backup_dir(sid);
        let archive = Self::backup_archive_path(&bdir, file)?;
        fs::create_dir_all(&dirs.servers).map_err(|e| e.to_string())?;
        let stage = dirs.servers.join(format!(".hostdeck-restore-{sid}-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir(&stage).map_err(|e| format!("Не создать папку восстановления: {e}"))?;
        let restore = (|| -> Result<(), String> {
            extract_backup_zip(&archive, &stage)?;
            let srv_dir = dirs.server_dir(sid);
            let had_server = srv_dir.exists();
            if had_server {
                // Keep the previous state as a regular backup before replacing files.
                fs::create_dir_all(&bdir).map_err(|e| e.to_string())?;
                let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
                let safety = bdir.join(format!("backup-{now}-{}.zip", uuid::Uuid::new_v4().simple()));
                backup_zip(&srv_dir, Some(&bdir), &safety)?;
            }
            let old = dirs.servers.join(format!(".hostdeck-old-{sid}-{}", uuid::Uuid::new_v4().simple()));
            if had_server {
                fs::rename(&srv_dir, &old).map_err(|e| format!("Не удалось подготовить замену папки сервера: {e}"))?;
            }
            if let Err(e) = fs::rename(&stage, &srv_dir) {
                if had_server {
                    let _ = fs::rename(&old, &srv_dir);
                }
                return Err(format!("Не удалось применить резервную копию: {e}"));
            }
            if had_server {
                let _ = fs::remove_dir_all(&old);
            }
            Ok(())
        })();
        if let Err(e) = restore {
            let _ = fs::remove_dir_all(&stage);
            return Err(e);
        }
        let updated = {
            let mut list = self.servers.lock().unwrap();
            let slot = list
                .iter_mut()
                .find(|x| x.id == sid)
                .ok_or_else(|| "Сервер не найден".to_owned())?;
            refresh_backups(dirs, slot);
            let snap = slot.clone();
            let _ = save_json_atomic(&dirs.servers_file, &*list);
            snap
        };
        Ok(updated)
    }

    pub fn delete_server_backup(
        &self,
        dirs: &AppDirs,
        sid: u32,
        file: &str,
    ) -> Result<ServerEntry, String> {
        let _op = self.begin_operation(sid)?;
        self.server(sid)?;
        let bdir = dirs.server_backup_dir(sid);
        let archive = Self::backup_archive_path(&bdir, file)?;
        fs::remove_file(&archive).map_err(|e| format!("Не удалось удалить резервную копию: {e}"))?;
        let updated = {
            let mut list = self.servers.lock().unwrap();
            let slot = list
                .iter_mut()
                .find(|x| x.id == sid)
                .ok_or_else(|| "Сервер не найден".to_owned())?;
            refresh_backups(dirs, slot);
            let snap = slot.clone();
            let _ = save_json_atomic(&dirs.servers_file, &*list);
            snap
        };
        Ok(updated)
    }

    pub fn tick_metrics(&self, app: &AppHandle, dirs: &AppDirs, tick_num: u64) {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
        let mut exited_sids = Vec::new();
        let mut updates: HashMap<u32, (f64, f64, u64, f64)> = HashMap::new();

        {
            let mut run = self.running.lock().unwrap();
            for (&sid, rs) in run.iter_mut() {
                if let Ok(Some(_)) = rs.child.try_wait() {
                    exited_sids.push(sid);
                    continue;
                }
                let mut cpu = 0.0;
                let mut ram_gb = 0.0;

                if cfg!(windows) {
                    if let Some((ticks, ram)) = proc_usage_raw(rs.pid) {
                        ram_gb = ram;
                        let now = Instant::now();
                        if let Some((pt, pw)) = rs.prev_cpu_ticks {
                            let dt = now.duration_since(pw).as_secs_f64().max(0.01);
                            cpu = ((ticks.saturating_sub(pt)) as f64 / 1e7 / dt * 100.0 / cores).clamp(0.0, 100.0);
                        }
                        rs.prev_cpu_ticks = Some((ticks, now));
                    }
                } else {
                    ram_gb = proc_rss_gb(rs.pid as i32);
                    let csec = proc_tree_cpu(rs.pid as i32);
                    let now = Instant::now();
                    if let Some((pc, pw)) = rs.prev_linux_cpu {
                        let dt = now.duration_since(pw).as_secs_f64().max(0.01);
                        cpu = ((csec - pc) / dt * 100.0 / cores).clamp(0.0, 100.0);
                    }
                    rs.prev_linux_cpu = Some((csec, now));
                }
                if cpu > rs.cpu_peak {
                    rs.cpu_peak = cpu;
                }
                updates.insert(sid, ((cpu * 10.0).round() / 10.0, (ram_gb * 1000.0).round() / 1000.0, rs.started_at.elapsed().as_secs(), rs.cpu_peak));
            }
            for sid in &exited_sids {
                if let Some(mut rs) = run.remove(sid) {
                    release_running_cap(&mut rs);
                }
            }
        }

        let snapshot = {
            let mut list = self.servers.lock().unwrap();
            for s in list.iter_mut() {
                if exited_sids.contains(&s.id) {
                    s.status = "stopped".into();
                    s.cpu = 0.0;
                    s.ram_use_gb = 0.0;
                    s.ping_ms = None;
                    s.uptime_sec = 0;
                    s.cpu_limit_applied = None;
                    s.cpu_limit_check = None;
                } else if let Some(&(cpu, ram, up, peak)) = updates.get(&s.id) {
                    s.cpu = cpu;
                    s.ram_use_gb = ram;
                    s.uptime_sec = up;
                    if tick_num % 3 == 0 {
                        s.ping_ms = tcp_ping_ms(s.port);
                    }
                    if tick_num % 30 == 0 {
                        s.disk_gb = (dir_size_bytes(&dirs.server_dir(s.id)) as f64 / (1024.0 * 1024.0 * 1024.0) * 100.0).round() / 100.0;
                    }
                    if let Some(ref applied) = s.cpu_limit_applied {
                        if applied.limit < 100 && applied.how != "off" && applied.how != "none" {
                            let over = peak > (applied.limit as f64 + 12.0).min(96.0);
                            s.cpu_limit_check = Some(CpuLimitCheck {
                                ok: !over,
                                limit: applied.limit,
                                how: applied.how.clone(),
                                peak: Some((peak * 10.0).round() / 10.0),
                                note: if over {
                                    format!("под нагрузкой занято {:.1}% из {}% — лимит НЕ держится", peak, applied.limit)
                                } else {
                                    format!("под нагрузкой занято {:.1}% из {}% — лимит держится", peak, applied.limit)
                                },
                            });
                        }
                    }
                }
            }
            if !exited_sids.is_empty() {
                let _ = save_json_atomic(&dirs.servers_file, &*list);
            }
            list.clone()
        };

        let _ = app.emit("servers-tick", snapshot);
    }
}

fn apply_cpu_cap(pid: u32, limit: u32) -> (CpuLimitApplied, usize, Option<Arc<AtomicBool>>, Option<JoinHandle<()>>) {
    let clean = limit.clamp(5, 100);
    if clean >= 100 {
        return (
            CpuLimitApplied {
                limit: 100,
                how: "off".into(),
                note: "без ограничения — сервер может занять все ядра".into(),
            },
            0,
            None,
            None,
        );
    }
    if cfg!(windows) {
        if let Some(job) = win_cpu_limit(pid, clean) {
            return (
                CpuLimitApplied {
                    limit: clean,
                    how: "job".into(),
                    note: format!("жёсткий лимит {clean}% от всего процессора (Windows Job Object)"),
                },
                job,
                None,
                None,
            );
        }
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as u32;
        let want = (((clean as f64 / 100.0) * cores as f64).round() as u32).clamp(1, cores);
        if win_affinity_limit(pid, want) {
            return (
                CpuLimitApplied {
                    limit: clean,
                    how: "affinity".into(),
                    note: format!("{clean}% ≈ {want} из {cores} потоков"),
                },
                0,
                None,
                None,
            );
        }
    } else {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let p_i32 = pid as i32;
        let join = std::thread::spawn(move || {
            throttle_loop(p_i32, p_i32, clean as f64, cores, &flag);
        });
        return (
            CpuLimitApplied {
                limit: clean,
                how: "throttle".into(),
                note: format!("лимит {clean}% (SIGSTOP/SIGCONT троттлинг)"),
            },
            0,
            Some(stop),
            Some(join),
        );
    }

    (
        CpuLimitApplied {
            limit: clean,
            how: "none".into(),
            note: "система не разрешила ограничение".into(),
        },
        0,
        None,
        None,
    )
}

fn server_stop_timeout() -> Duration {
    let seconds = std::env::var("HOSTDECK_SERVER_STOP_TIMEOUT_SECS").ok();
    parse_server_stop_timeout(seconds.as_deref())
}

fn parse_server_stop_timeout(seconds: Option<&str>) -> Duration {
    Duration::from_secs(seconds.and_then(|s| s.parse::<u64>().ok()).unwrap_or(60).clamp(30, 120))
}

fn release_running_cap(rs: &mut RunningServer) {
    if rs.job_handle != 0 {
        win_cpu_limit_update(rs.job_handle, 100);
        win_close_handle(rs.job_handle);
        rs.job_handle = 0;
    }
    if let Some(ref stop) = rs.linux_stop {
        stop.store(true, Ordering::Release);
    }
    if let Some(j) = rs.linux_join.take() {
        let _ = j.join();
    }
}

fn kill_process_tree(pid: u32) {
    if cfg!(windows) {
        let mut c = Command::new("taskkill");
        c.args(["/F", "/T", "/PID", &pid.to_string()]);
        #[cfg(windows)]
        c.creation_flags(CREATE_NO_WINDOW);
        let _ = c.output();
    }
}

fn apply_ram_flags(cmd: &[String], ram_gb: f64) -> Vec<String> {
    let mb = (ram_gb.clamp(0.5, 32.0) * 1024.0) as u32;
    let mut out = Vec::new();
    for tok in cmd {
        if tok.starts_with("-Xmx") {
            out.push(format!("-Xmx{mb}M"));
        } else if tok.starts_with("-Xms") {
            out.push(format!("-Xms{}M", (mb / 2).max(512)));
        } else {
            out.push(tok.clone());
        }
    }
    out
}

fn java_prop_escape(val: &str) -> String {
    let mut out = String::new();
    for ch in val.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push_str("\\t"),
            c if (c as u32) > 0x7E => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn java_prop_unescape(val: &str) -> String {
    let chars: Vec<char> = val.chars().collect();
    let mut out = String::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                'n' => {
                    out.push('\n');
                    i += 2;
                }
                'r' => {
                    out.push('\r');
                    i += 2;
                }
                't' => {
                    out.push('\t');
                    i += 2;
                }
                'u' if i + 5 < chars.len() => {
                    let hex: String = chars[i + 2..i + 6].iter().collect();
                    if let Ok(code) = u32::from_str_radix(&hex, 16) {
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                            i += 6;
                            continue;
                        }
                    }
                    out.push(chars[i + 1]);
                    i += 2;
                }
                other => {
                    out.push(other);
                    i += 2;
                }
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

pub fn write_server_properties(srv_dir: &Path, s: &ServerEntry) {
    let _ = try_write_server_properties(srv_dir, s);
}

fn try_write_server_properties(srv_dir: &Path, s: &ServerEntry) -> std::io::Result<()> {
    fs::create_dir_all(srv_dir)?;
    let path = srv_dir.join("server.properties");
    let mut lines: Vec<String> = fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .map(|l| l.to_owned())
        .collect();
    let has_custom_motd = lines.iter().any(|l| {
        l.strip_prefix("motd=")
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
    });
    let mut pairs = vec![
        ("server-port", s.port.to_string()),
        ("max-players", s.max_players.to_string()),
        ("level-seed", java_prop_escape(&s.seed)),
    ];
    if !has_custom_motd {
        pairs.push(("motd", java_prop_escape(&s.name)));
    }
    if let Some(&v) = s.sw.get("onlineMode").or_else(|| s.sw.get("online")) {
        pairs.push(("online-mode", if v { "true" } else { "false" }.into()));
    }
    if let Some(&v) = s.sw.get("whitelist") {
        pairs.push(("white-list", if v { "true" } else { "false" }.into()));
    }
    if let Some(&v) = s.sw.get("pvp") {
        pairs.push(("pvp", if v { "true" } else { "false" }.into()));
    }
    if let Some(&v) = s.sw.get("commandBlocks") {
        pairs.push(("enable-command-block", if v { "true" } else { "false" }.into()));
    }
    if let Some(&v) = s.sw.get("flight") {
        pairs.push(("allow-flight", if v { "true" } else { "false" }.into()));
    }

    for (k, v) in pairs {
        let prefix = format!("{k}=");
        if let Some(slot) = lines.iter_mut().find(|l| l.starts_with(&prefix)) {
            *slot = format!("{k}={v}");
        } else {
            lines.push(format!("{k}={v}"));
        }
    }
    fs::write(path, lines.join("\n") + "\n")
}

pub fn read_server_properties_map(srv_dir: &Path, s: &ServerEntry) -> HashMap<String, String> {
    let bool_str = |b: bool| -> String { if b { "true" } else { "false" }.to_owned() };
    let mut map: HashMap<String, String> = HashMap::new();
    let defaults: &[(&str, &str)] = &[
        ("view-distance", "10"),
        ("simulation-distance", "10"),
        ("entity-broadcast-range-percentage", "100"),
        ("pause-when-empty-seconds", "60"),
        ("max-tick-time", "60000"),
        ("network-compression-threshold", "256"),
        ("max-chained-neighbor-updates", "1000000"),
        ("sync-chunk-writes", "true"),
        ("use-native-transport", "true"),
        ("gamemode", "survival"),
        ("force-gamemode", "false"),
        ("difficulty", "easy"),
        ("hardcore", "false"),
        ("pvp", "true"),
        ("allow-flight", "false"),
        ("enable-command-block", "false"),
        ("spawn-protection", "16"),
        ("player-idle-timeout", "0"),
        ("op-permission-level", "4"),
        ("function-permission-level", "2"),
        ("level-name", "world"),
        ("level-seed", ""),
        ("level-type", "minecraft:normal"),
        ("generator-settings", "{}"),
        ("max-world-size", "29999984"),
        ("generate-structures", "true"),
        ("allow-nether", "true"),
        ("spawn-monsters", "true"),
        ("spawn-animals", "true"),
        ("spawn-npcs", "true"),
        ("server-ip", ""),
        ("online-mode", "false"),
        ("enforce-secure-profile", "false"),
        ("white-list", "false"),
        ("enforce-whitelist", "false"),
        ("hide-online-players", "false"),
        ("enable-status", "true"),
        ("prevent-proxy-connections", "false"),
        ("accepts-transfers", "false"),
        ("log-ips", "true"),
        ("rate-limit", "0"),
        ("resource-pack", ""),
        ("resource-pack-sha1", ""),
        ("require-resource-pack", "false"),
        ("resource-pack-prompt", ""),
        ("enable-query", "false"),
        ("enable-rcon", "false"),
        ("rcon.port", "25575"),
        ("rcon.password", ""),
        ("broadcast-console-to-ops", "true"),
        ("broadcast-rcon-to-ops", "true"),
    ];
    for &(k, v) in defaults {
        map.insert(k.to_owned(), v.to_owned());
    }

    map.insert("server-port".to_owned(), s.port.to_string());
    map.insert("query.port".to_owned(), s.port.to_string());
    map.insert("max-players".to_owned(), s.max_players.to_string());
    map.insert("level-seed".to_owned(), s.seed.clone());
    map.insert("motd".to_owned(), s.name.clone());
    if let Some(&v) = s.sw.get("onlineMode").or_else(|| s.sw.get("online")) {
        map.insert("online-mode".to_owned(), bool_str(v));
    }
    if let Some(&v) = s.sw.get("whitelist") {
        map.insert("white-list".to_owned(), bool_str(v));
    }
    if let Some(&v) = s.sw.get("pvp") {
        map.insert("pvp".to_owned(), bool_str(v));
    }
    if let Some(&v) = s.sw.get("commandBlocks") {
        map.insert("enable-command-block".to_owned(), bool_str(v));
    }
    if let Some(&v) = s.sw.get("flight") {
        map.insert("allow-flight".to_owned(), bool_str(v));
    }

    let path = srv_dir.join("server.properties");
    if let Ok(raw) = fs::read_to_string(&path) {
        for line in raw.lines() {
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                let key = k.trim();
                if !key.is_empty() {
                    map.insert(key.to_owned(), java_prop_unescape(v));
                }
            }
        }
    }
    map
}

pub fn save_server_properties_map(
    srv_dir: &Path,
    props: &HashMap<String, String>,
) -> Result<(), String> {
    fs::create_dir_all(srv_dir).map_err(|e| e.to_string())?;
    let path = srv_dir.join("server.properties");
    let mut lines: Vec<String> = fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .map(|l| l.to_owned())
        .collect();
    if lines.is_empty() {
        lines.push("#Minecraft server properties".to_owned());
    }

    let mut written = std::collections::HashSet::new();
    for line in &mut lines {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
            continue;
        }
        if let Some((k, _)) = trimmed.split_once('=') {
            let key = k.trim().to_owned();
            if let Some(val) = props.get(&key) {
                *line = format!("{key}={}", java_prop_escape(val));
                written.insert(key);
            }
        }
    }

    let mut remaining: Vec<(&String, &String)> = props
        .iter()
        .filter(|(k, _)| !k.trim().is_empty() && !written.contains(*k))
        .collect();
    remaining.sort_by(|a, b| a.0.cmp(b.0));
    for (k, v) in remaining {
        let clean_key = k.trim().replace(['\n', '\r', '='], "");
        if !clean_key.is_empty() {
            lines.push(format!("{clean_key}={}", java_prop_escape(v)));
        }
    }

    fs::write(path, lines.join("\n") + "\n").map_err(|e| format!("Не удалось записать server.properties: {e}"))
}

pub fn append_server_log(dirs: &AppDirs, sid: u32, line: &str) {
    let p = dirs.logs.join(format!("srv-{sid}.log"));
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{line}");
    }
}

pub fn read_server_log(dirs: &AppDirs, sid: u32, tail_bytes: usize) -> String {
    let p = dirs.logs.join(format!("srv-{sid}.log"));
    let Ok(bytes) = fs::read(p) else { return String::new(); };
    let slice = if bytes.len() > tail_bytes { &bytes[bytes.len() - tail_bytes..] } else { &bytes[..] };
    String::from_utf8_lossy(slice).into_owned()
}

pub fn refresh_backups(dirs: &AppDirs, s: &mut ServerEntry) {
    let bdir = dirs.server_backup_dir(s.id);
    let mut items = Vec::new();
    let mut total_mb = 0.0;
    if let Ok(rd) = fs::read_dir(&bdir) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("zip") {
                if let Ok(m) = ent.metadata() {
                    let mb = m.len() as f64 / 1048576.0;
                    total_mb += mb;
                    let mt = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    items.push(BackupItem {
                        file: ent.file_name().to_string_lossy().into_owned(),
                        size_mb: (mb * 100.0).round() / 100.0,
                        mtime: mt,
                    });
                }
            }
        }
    }
    items.sort_by(|a, b| b.mtime.cmp(&a.mtime));
    let last = items.first().map(|x| x.file.clone()).unwrap_or_else(|| "—".into());
    s.backups.count = items.len();
    s.backups.size_mb = (total_mb * 10.0).round() / 10.0;
    s.backups.last = last;
    s.backups.items = items;
}

pub fn tcp_ping_ms(port: u16) -> Option<u32> {
    let t0 = Instant::now();
    if TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(350)).is_ok() {
        Some(t0.elapsed().as_millis().max(1) as u32)
    } else {
        None
    }
}

pub fn probe_port(port: u16) -> Value {
    let tcp_ok = tcp_ping_ms(port).is_some();
    let udp_bind_free = UdpSocket::bind(("0.0.0.0", port)).is_ok();
    json!({
        "port": port,
        "tcpListening": tcp_ok,
        "udpFree": udp_bind_free
    })
}

pub fn extract_xml_tag<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].trim())
}

pub fn extract_upnp_control_url(base_url: &str, xml: &str) -> Option<(String, String)> {
    for svc_type in [
        "urn:schemas-upnp-org:service:WANIPConnection:1",
        "urn:schemas-upnp-org:service:WANIPConnection:2",
        "urn:schemas-upnp-org:service:WANPPPConnection:1",
    ] {
        if let Some(pos) = xml.find(svc_type) {
            let chunk = &xml[pos..];
            let end = chunk.find("</service>").unwrap_or(chunk.len());
            if let Some(ctrl) = extract_xml_tag(&chunk[..end], "controlURL") {
                let full = if ctrl.starts_with("http://") || ctrl.starts_with("https://") {
                    ctrl.to_owned()
                } else {
                    let origin = reqwest::Url::parse(base_url)
                        .ok()
                        .map(|u| format!("{}://{}", u.scheme(), u.authority()))?;
                    if ctrl.starts_with('/') {
                        format!("{origin}{ctrl}")
                    } else {
                        format!("{origin}/{ctrl}")
                    }
                };
                return Some((full, svc_type.to_owned()));
            }
        }
    }
    None
}

pub async fn try_upnp_forward(lan: &str, port: u16) -> bool {
    let Ok(bind_ip) = lan.parse::<std::net::Ipv4Addr>() else {
        return false;
    };
    if bind_ip.is_loopback() {
        return false;
    }
    let Ok(udp) = UdpSocket::bind((bind_ip, 0)) else {
        return false;
    };
    let _ = udp.set_read_timeout(Some(Duration::from_millis(1200)));
    let req = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\r\n";
    if udp.send_to(req.as_bytes(), "239.255.255.250:1900").is_err() {
        return false;
    }
    let mut buf = [0u8; 2048];
    let Ok((n, _)) = udp.recv_from(&mut buf) else {
        return false;
    };
    let resp = String::from_utf8_lossy(&buf[..n]);
    let Some(loc) = resp.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        if k.trim().eq_ignore_ascii_case("location") {
            Some(v.trim().to_owned())
        } else {
            None
        }
    }) else {
        return false;
    };

    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_millis(1800))
        .build()
    else {
        return false;
    };
    let Ok(xml_resp) = client.get(&loc).send().await else {
        return false;
    };
    let Ok(xml) = xml_resp.text().await else {
        return false;
    };
    let Some((control_url, service_type)) = extract_upnp_control_url(&loc, &xml) else {
        return false;
    };

    let mut any_ok = false;
    for proto in ["TCP", "UDP"] {
        let soap = format!(
            "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:AddPortMapping xmlns:u=\"{service_type}\"><NewRemoteHost></NewRemoteHost><NewExternalPort>{port}</NewExternalPort><NewProtocol>{proto}</NewProtocol><NewInternalPort>{port}</NewInternalPort><NewInternalClient>{lan}</NewInternalClient><NewEnabled>1</NewEnabled><NewPortMappingDescription>HostDeck</NewPortMappingDescription><NewLeaseDuration>0</NewLeaseDuration></u:AddPortMapping></s:Body></s:Envelope>"
        );
        let action = format!("\"{service_type}#AddPortMapping\"");
        if let Ok(r) = client
            .post(&control_url)
            .header("Content-Type", "text/xml; charset=\"utf-8\"")
            .header("SOAPAction", action)
            .body(soap)
            .send()
            .await
        {
            if r.status().is_success() {
                any_ok = true;
            }
        }
    }
    any_ok
}

pub fn parse_portchecker_open(body: &str, port: u16) -> Option<bool> {
    let v: Value = serde_json::from_str(body).ok()?;
    let arr = v.get("check")?.as_array()?;
    for item in arr {
        if item.get("port").and_then(|p| p.as_u64()) == Some(port as u64) {
            return item.get("status").and_then(|s| s.as_bool());
        }
    }
    None
}

pub async fn check_wan_port_open(wan: &str, port: u16) -> Option<bool> {
    let clean_ip = parse_public_ipv4(wan)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(3500))
        .build()
        .ok()?;
    let resp = client
        .post("https://portchecker.io/api/v1/query")
        .json(&json!({ "host": clean_ip, "ports": [port] }))
        .send()
        .await
        .ok()?;
    let txt = resp.text().await.ok()?;
    parse_portchecker_open(&txt, port)
}

pub async fn probe_port_with_wan(port: u16, check_wan: bool) -> Value {
    let mut base = probe_port(port);
    let tcp_listening = base
        .get("tcpListening")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut upnp_ok: Option<bool> = None;
    let mut wan_ip_val: Option<String> = None;
    let mut wan_open: Option<bool> = None;

    if check_wan {
        let lan = lan_ip();
        if tcp_listening {
            upnp_ok = Some(try_upnp_forward(&lan, port).await);
        }
        wan_ip_val = wan_ip().await.ok();
        if let (true, Some(ref wip)) = (tcp_listening, wan_ip_val.as_ref()) {
            wan_open = check_wan_port_open(wip, port).await;
        }
    }

    if let Some(obj) = base.as_object_mut() {
        obj.insert("upnpOk".into(), json!(upnp_ok));
        obj.insert("wanIp".into(), json!(wan_ip_val));
        obj.insert("wanOpen".into(), json!(wan_open));
    }
    base
}

pub fn lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_owned()
}

pub fn parse_public_ipv4(raw: &str) -> Option<String> {
    let clean = raw.trim().trim_matches('"');
    let ipv4: std::net::Ipv4Addr = clean.parse().ok()?;
    if ipv4.is_private()
        || ipv4.is_loopback()
        || ipv4.is_link_local()
        || ipv4.is_multicast()
        || ipv4.is_broadcast()
        || ipv4.is_unspecified()
    {
        return None;
    }
    Some(ipv4.to_string())
}

pub async fn wan_ip() -> Result<String, String> {
    let client = reqwest::Client::builder()
        .local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
        .timeout(Duration::from_millis(2500))
        .build()
        .map_err(|e| e.to_string())?;
    for url in [
        "https://api.ipify.org?format=json",
        "https://ipv4.icanhazip.com",
        "https://ipinfo.io/ip",
        "https://ident.me",
    ] {
        if let Ok(resp) = client.get(url).send().await {
            if let Ok(txt) = resp.text().await {
                if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                    if let Some(ip) = v.get("ip").and_then(|x| x.as_str()).and_then(parse_public_ipv4) {
                        return Ok(ip);
                    }
                } else if let Some(ip) = parse_public_ipv4(&txt) {
                    return Ok(ip);
                }
            }
        }
    }
    Err("Не удалось определить внешний IP".to_owned())
}

fn find_in_path(bins: &[&str]) -> Option<PathBuf> {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for bin in bins {
                let p = dir.join(bin);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn find_exe_in_dirs(dirs: &[PathBuf], file_names: &[&str]) -> Option<PathBuf> {
    for name in file_names {
        for d in dirs {
            let p = d.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn scan_flat_dir_for_exe(dir: &Path, prefix_lower: &str) -> Option<PathBuf> {
    let rd = fs::read_dir(dir).ok()?;
    for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_file() {
            continue;
        }
        let fname = p
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if fname.starts_with(prefix_lower)
            && fname.ends_with(".exe")
            && !fname.contains("setup")
            && !fname.contains("install")
            && !fname.contains("unins")
        {
            return Some(p);
        }
    }
    None
}

fn prefer_running_exe(
    procs: &[RunningProcessMatch],
    preferred_names_lower: &[&str],
) -> Option<PathBuf> {
    for pref in preferred_names_lower {
        if let Some(p) = procs
            .iter()
            .find(|m| m.name_lower == *pref)
            .and_then(|m| m.exe_path.as_ref())
            .filter(|p| p.is_file())
        {
            return Some(p.clone());
        }
    }
    procs
        .iter()
        .find_map(|m| m.exe_path.as_ref().filter(|p| p.is_file()).cloned())
}

fn push_dir_if_new(dirs: &mut Vec<PathBuf>, dir: PathBuf) {
    if !dir.as_os_str().is_empty() && !dirs.iter().any(|existing| existing == &dir) {
        dirs.push(dir);
    }
}

fn push_service_dir(dirs: &mut Vec<PathBuf>, svc_names: &[&str]) -> Option<PathBuf> {
    let mut first_exe = None;
    for svc in svc_names {
        if let Some(exe) = win_service_image_path(svc) {
            if let Some(parent) = exe.parent() {
                push_dir_if_new(dirs, parent.to_path_buf());
            }
            if first_exe.is_none() && exe.is_file() {
                first_exe = Some(exe);
            }
        }
    }
    first_exe
}

pub(crate) fn find_adapter_ip(
    adapters: &[WinAdapterIp],
    keywords_lower: &[&str],
) -> (bool, Option<String>) {
    let mut found = false;
    let mut ip: Option<String> = None;
    for a in adapters {
        let f_lower = a.friendly_name.to_ascii_lowercase();
        let d_lower = a.description.to_ascii_lowercase();
        if keywords_lower
            .iter()
            .any(|kw| f_lower.contains(kw) || d_lower.contains(kw))
        {
            found = true;
            if ip.is_none() {
                if let Some(ref addr) = a.ipv4 {
                    ip = Some(addr.clone());
                }
            }
        }
    }
    (found, ip)
}

fn query_zerotier_cli_ip(zt_cli: &Path) -> Option<String> {
    let mut cmd = Command::new(zt_cli);
    cmd.args(["-j", "listnetworks"]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let arr = serde_json::from_slice::<Vec<Value>>(&out.stdout).ok()?;
    for net in arr {
        if let Some(addrs) = net.get("assignedAddresses").and_then(|v| v.as_array()) {
            for a in addrs {
                if let Some(s) = a.as_str() {
                    let ip_only = s.split('/').next().unwrap_or(s);
                    if ip_only.contains('.') && !ip_only.starts_with("169.254.") {
                        return Some(ip_only.to_owned());
                    }
                }
            }
        }
    }
    None
}

pub fn eval_radmin_running(power_on: Option<bool>, has_gui_proc: bool, has_adapter_ip: bool) -> bool {
    match power_on {
        Some(false) => false,
        Some(true) => has_gui_proc || has_adapter_ip,
        None => has_gui_proc,
    }
}

pub fn detect_tunnels() -> Vec<Value> {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let pf = std::env::var_os("ProgramFiles").map(PathBuf::from);
    let pf86 = std::env::var_os("ProgramFiles(x86)").map(PathBuf::from);
    let program_data = std::env::var_os("ProgramData").map(PathBuf::from);
    let adapters = win_list_adapter_ips();

    // 1. Playit.gg
    let playit_procs: Vec<RunningProcessMatch> = find_running_processes(
        &[
            "playit.exe",
            "playitd.exe",
            "playit-windows-x86_64.exe",
            "playit-windows-x86.exe",
        ],
        &["playit-", "playit_"],
    )
    .into_iter()
    .filter(|m| {
        !m.name_lower.contains("setup")
            && !m.name_lower.contains("install")
            && !m.name_lower.contains("unins")
    })
    .collect();
    let playit_running = !playit_procs.is_empty();
    let mut playit_dirs = win_find_install_dirs(&["SOFTWARE\\DevelopedMethods\\playit"], &["playit"]);
    let playit_svc_exe = push_service_dir(&mut playit_dirs, &["playitd", "playit"]);
    if let Some(ref p) = pf {
        push_dir_if_new(&mut playit_dirs, p.join("playit_gg").join("bin"));
        push_dir_if_new(&mut playit_dirs, p.join("playit_gg"));
        push_dir_if_new(&mut playit_dirs, p.join("Playit"));
    }
    if let Some(ref p) = pf86 {
        push_dir_if_new(&mut playit_dirs, p.join("playit_gg").join("bin"));
        push_dir_if_new(&mut playit_dirs, p.join("playit_gg"));
    }
    if let Some(ref l) = local {
        push_dir_if_new(&mut playit_dirs, l.join("Programs").join("playit"));
        push_dir_if_new(&mut playit_dirs, l.join("playit_gg"));
        push_dir_if_new(&mut playit_dirs, l.join("Microsoft").join("WinGet").join("Links"));
    }
    if let Some(ref d) = program_data {
        push_dir_if_new(&mut playit_dirs, d.join("playit_gg"));
    }
    if let Some(ref h) = home {
        push_dir_if_new(&mut playit_dirs, h.join("scoop").join("shims"));
    }
    let playit_exe = prefer_running_exe(&playit_procs, &["playit.exe", "playit-windows-x86_64.exe"])
        .or_else(|| {
            find_exe_in_dirs(
                &playit_dirs,
                &[
                    "playit.exe",
                    "playit-windows-x86_64.exe",
                    "playit-windows-x86.exe",
                    "playit",
                ],
            )
        })
        .or_else(|| {
            find_in_path(&[
                if cfg!(windows) { "playit.exe" } else { "playit" },
                "playit-windows-x86_64.exe",
            ])
        })
        .or_else(|| {
            local
                .as_ref()
                .and_then(|l| scan_flat_dir_for_exe(&l.join("Programs").join("playit"), "playit"))
                .or_else(|| {
                    home.as_ref().and_then(|h| {
                        scan_flat_dir_for_exe(&h.join("Desktop"), "playit")
                            .or_else(|| scan_flat_dir_for_exe(&h.join("Downloads"), "playit"))
                    })
                })
        })
        .or_else(|| find_exe_in_dirs(&playit_dirs, &["playitd.exe"]))
        .or(playit_svc_exe);

    // 2. ZeroTier One
    let zt_procs = find_running_processes(
        &[
            "zerotier-one_x64.exe",
            "zerotier-one_x86.exe",
            "zerotier_desktop_ui.exe",
            "zerotier desktop ui.exe",
            "zerotier.exe",
        ],
        &["zerotier"],
    );
    let zt_running = !zt_procs.is_empty();
    let mut zt_dirs =
        win_find_install_dirs(&["SOFTWARE\\ZeroTier, Inc.\\ZeroTier One"], &["zerotier"]);
    let zt_svc_exe = push_service_dir(&mut zt_dirs, &["ZeroTierOneService"]);
    if let Some(ref p) = pf86 {
        push_dir_if_new(&mut zt_dirs, p.join("ZeroTier").join("One"));
    }
    if let Some(ref p) = pf {
        push_dir_if_new(&mut zt_dirs, p.join("ZeroTier").join("One"));
    }
    if let Some(ref d) = program_data {
        push_dir_if_new(&mut zt_dirs, d.join("ZeroTier").join("One"));
    }
    let zt_cli = find_exe_in_dirs(
        &zt_dirs,
        if cfg!(windows) {
            &["zerotier-cli.bat", "zerotier-cli.exe", "zerotier-one_x64.exe"]
        } else {
            &["zerotier-cli"]
        },
    )
    .or_else(|| {
        find_in_path(&[if cfg!(windows) {
            "zerotier-cli.bat"
        } else {
            "zerotier-cli"
        }])
    });
    let zt_ui_exe = prefer_running_exe(
        &zt_procs,
        &["zerotier_desktop_ui.exe", "zerotier desktop ui.exe"],
    )
    .or_else(|| {
        find_exe_in_dirs(
            &zt_dirs,
            &[
                "zerotier_desktop_ui.exe",
                "ZeroTier Desktop UI.exe",
                "zerotier-one_x64.exe",
                "zerotier-one_x86.exe",
                "zerotier-cli.bat",
            ],
        )
    })
    .or(zt_svc_exe)
    .or_else(|| zt_cli.clone());
    let (zt_adapter_seen, mut zt_ip) = find_adapter_ip(&adapters, &["zerotier"]);
    if zt_ip.is_none() && zt_running {
        if let Some(ref cli) = zt_cli {
            zt_ip = query_zerotier_cli_ip(cli);
        }
    }
    let zt_active = zt_running || zt_ip.is_some();
    let zt_installed = zt_active || zt_adapter_seen || zt_ui_exe.is_some() || zt_cli.is_some();

    // 3. Radmin VPN
    // Exclude background service `rvcontrolsvc.exe` when judging live activity: it stays alive
    // even while Radmin VPN is powered off (`PowerOn = 0`) and its UI is closed.
    let radmin_procs = find_running_processes(
        &[
            "rvgui.exe",
            "rvpnservice.exe",
            "radminvpn.exe",
            "radmin vpn.exe",
            "radmin_vpn.exe",
        ],
        &["radmin vpn", "radminvpn"],
    );
    let mut radmin_dirs = win_find_install_dirs(
        &["SOFTWARE\\Famatech\\RadminVPN\\1.0"],
        &["radmin vpn", "famatech radmin vpn"],
    );
    let radmin_svc_exe = push_service_dir(&mut radmin_dirs, &["RvControlSvc", "RadminVPN"]);
    if let Some(ref p) = pf86 {
        push_dir_if_new(&mut radmin_dirs, p.join("Radmin VPN"));
    }
    if let Some(ref p) = pf {
        push_dir_if_new(&mut radmin_dirs, p.join("Radmin VPN"));
    }
    let radmin_exec = prefer_running_exe(&radmin_procs, &["rvgui.exe", "radminvpn.exe", "radmin vpn.exe"])
        .or_else(|| {
            find_exe_in_dirs(
                &radmin_dirs,
                &[
                    "RvGui.exe",
                    "RadminVPN.exe",
                    "RvControl.exe",
                    "RvControlSvc.exe",
                ],
            )
        })
        .or(radmin_svc_exe);
    let (radmin_adapter_seen, radmin_adapter_ip) = find_adapter_ip(&adapters, &["radmin", "famatech"]);
    let radmin_running = eval_radmin_running(
        win_radmin_power_on(),
        !radmin_procs.is_empty(),
        radmin_adapter_ip.is_some(),
    );
    let radmin_ip = if radmin_running { radmin_adapter_ip } else { None };
    let radmin_installed = radmin_running || radmin_adapter_seen || radmin_exec.is_some();

    vec![
        json!({
            "id": "playit",
            "name": "Playit.gg",
            "hint": "Туннель без белого IP и проброса портов",
            "installed": playit_running || playit_exe.is_some(),
            "running": playit_running,
            "address": Value::Null,
            "execPath": playit_exe.map(|p| p.to_string_lossy().into_owned()),
            "downloadUrl": "https://playit.gg/download"
        }),
        json!({
            "id": "zerotier",
            "name": "ZeroTier One",
            "hint": "Виртуальная LAN-сеть между друзьями",
            "installed": zt_installed,
            "running": zt_active,
            "address": zt_ip,
            "execPath": zt_ui_exe.map(|p| p.to_string_lossy().into_owned()),
            "downloadUrl": "https://www.zerotier.com/download/"
        }),
        json!({
            "id": "radmin",
            "name": "Radmin VPN",
            "hint": "Игровая VPN-сеть для прямого LAN-входа",
            "installed": radmin_installed,
            "running": radmin_running,
            "address": radmin_ip,
            "execPath": radmin_exec.map(|p| p.to_string_lossy().into_owned()),
            "downloadUrl": "https://www.radmin-vpn.com/"
        }),
    ]
}

pub fn open_external_path_or_url(target: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg(target)
            .spawn()
            .map_err(|e| format!("Не удалось открыть {target}: {e}"))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(target)
            .spawn()
            .map_err(|e| format!("Не удалось открыть {target}: {e}"))?;
        return Ok(());
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| format!("Не удалось открыть {target}: {e}"))?;
        return Ok(());
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiHealthReport {
    pub mounted: bool,
    pub active_view: String,
    pub root_html_len: usize,
    pub client_width: u32,
    pub client_height: u32,
    pub last_error: Option<String>,
    pub updated_at_unix: i64,
}

#[derive(Clone)]
pub struct DiagContext {
    pub dirs: AppDirs,
    pub accounts: Arc<Mutex<Vec<Account>>>,
    pub instances: Arc<Mutex<Vec<Instance>>>,
    pub mgr: Arc<ServerManager>,
    pub settings: Arc<Mutex<LauncherSettings>>,
    pub ui_health: Arc<Mutex<UiHealthReport>>,
    pub app_handle: Arc<Mutex<Option<AppHandle>>>,
}

fn write_http_json(stream: &mut TcpStream, status: &str, body: String) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn read_http_request(st: &mut TcpStream) -> Option<(String, String, String)> {
    let _ = st.set_read_timeout(Some(Duration::from_millis(250)));
    let mut raw = Vec::with_capacity(2048);
    let mut chunk = [0u8; 1024];
    let mut header_end = None;
    while raw.len() < 16_384 {
        let n = st.read(&mut chunk).unwrap_or(0);
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&chunk[..n]);
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = Some(pos + 4);
            break;
        }
    }
    let hend = header_end?;
    let headers = String::from_utf8_lossy(&raw[..hend]).into_owned();
    let content_len = headers
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            if k.trim().eq_ignore_ascii_case("content-length") {
                v.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0)
        .min(16_384);
    while raw.len() < hend + content_len {
        let n = st.read(&mut chunk).unwrap_or(0);
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&chunk[..n]);
    }
    let first_line = headers.lines().next().unwrap_or("GET / HTTP/1.1");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_owned();
    let path = parts
        .next()
        .unwrap_or("/")
        .split('?')
        .next()
        .unwrap_or("/")
        .to_owned();
    let body_end = (hend + content_len).min(raw.len());
    let body = String::from_utf8_lossy(&raw[hend..body_end]).into_owned();
    Some((method, path, body))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteLaunchReq {
    id: String,
    quick_play_server_id: Option<u32>,
}

/// Starts a localhost HTTP JSON endpoint (`127.0.0.1:<port>`) serving:
/// - `GET /` for the optional universal companion inside Minecraft
/// - `GET /diag` & `POST /diag/reload|view/...|show|launch` for diagnostics & shortcut delegation.
pub fn spawn_companion_ipc_server(port: u16, ctx: DiagContext) {
    use tauri::Manager;

    std::thread::spawn(move || {
        let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) else {
            return;
        };
        for stream in listener.incoming().flatten() {
            let mut st = stream;
            let Some((method, path, req_body)) = read_http_request(&mut st) else {
                continue;
            };

            if method == "POST" && path == "/diag/show" {
                let mut shown = false;
                if let Some(app) = ctx.app_handle.lock().unwrap().clone() {
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.unminimize();
                        let _ = w.show();
                        let _ = w.set_focus();
                        shown = true;
                    }
                }
                write_http_json(&mut st, "200 OK", json!({ "shown": shown }).to_string());
                continue;
            }

            if method == "POST" && path == "/diag/launch" {
                let Ok(req_payload) = serde_json::from_str::<RemoteLaunchReq>(&req_body) else {
                    write_http_json(
                        &mut st,
                        "400 Bad Request",
                        json!({ "error": "Invalid JSON payload" }).to_string(),
                    );
                    continue;
                };
                let exists = ctx
                    .instances
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|x| x.id == req_payload.id);
                if !exists {
                    write_http_json(
                        &mut st,
                        "404 Not Found",
                        json!({ "error": "Инстанс не найден" }).to_string(),
                    );
                    continue;
                }
                let Some(app) = ctx.app_handle.lock().unwrap().clone() else {
                    write_http_json(
                        &mut st,
                        "503 Service Unavailable",
                        json!({ "error": "Инициализация" }).to_string(),
                    );
                    continue;
                };
                crate::spawn_remote_launch(app, req_payload.id, req_payload.quick_play_server_id);
                write_http_json(&mut st, "200 OK", json!({ "accepted": true }).to_string());
                continue;
            }

            if method == "POST" && path == "/diag/reload" {
                let mut reloaded = false;
                if let Some(app) = ctx.app_handle.lock().unwrap().clone() {
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.unminimize();
                        let _ = w.show();
                        let _ = w.set_focus();
                        reloaded = w.eval("window.location.reload()").is_ok();
                    }
                }
                write_http_json(&mut st, "200 OK", json!({ "reloaded": reloaded }).to_string());
                continue;
            }

            if method == "POST" && path.starts_with("/diag/view/") {
                let view = path.trim_start_matches("/diag/view/").trim();
                let mut emitted = false;
                if let Some(app) = ctx.app_handle.lock().unwrap().clone() {
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.unminimize();
                        let _ = w.show();
                        emitted = app.emit("diag-switch-view", view.to_owned()).is_ok();
                    }
                }
                write_http_json(&mut st, "200 OK", json!({ "view": view, "emitted": emitted }).to_string());
                continue;
            }

            if path == "/diag" {
                let exe_path = std::env::current_exe()
                    .ok()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let wv_loader = loaded_webview2_loader_path();
                let ui_health = ctx.ui_health.lock().unwrap().clone();
                let accs: Vec<Value> = ctx
                    .accounts
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|a| {
                        json!({
                            "id": a.id,
                            "kind": a.kind,
                            "username": a.username,
                            "active": a.active,
                            "skinVariant": a.skin_variant,
                            "hasSkin": a.skin_url.is_some(),
                            "hasToken": a.access_token.is_some(),
                        })
                    })
                    .collect();
                let insts: Vec<Value> = ctx
                    .instances
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|i| {
                        json!({
                            "id": i.id,
                            "name": i.name,
                            "mcVersion": i.mc_version,
                            "loader": i.loader,
                            "status": i.status,
                            "companionServerId": i.companion_server_id,
                        })
                    })
                    .collect();
                let srvs = ctx.mgr.servers.lock().unwrap().clone();
                let win_info = ctx
                    .app_handle
                    .lock()
                    .unwrap()
                    .as_ref()
                    .and_then(|app| app.get_webview_window("main"))
                    .map(|w| {
                        json!({
                            "visible": w.is_visible().unwrap_or(false),
                            "focused": w.is_focused().unwrap_or(false),
                            "title": w.title().unwrap_or_default(),
                            "url": w.url().map(|u| u.to_string()).unwrap_or_default(),
                        })
                    });

                let body = json!({
                    "app": "HostDeckLauncher",
                    "version": env!("CARGO_PKG_VERSION"),
                    "pid": std::process::id(),
                    "exePath": exe_path,
                    "dataDir": ctx.dirs.root.to_string_lossy(),
                    "ipcPort": port,
                    "webView2LoaderPath": wv_loader,
                    "uiHealth": ui_health,
                    "window": win_info,
                    "accounts": accs,
                    "instances": insts,
                    "servers": srvs,
                })
                .to_string();
                write_http_json(&mut st, "200 OK", body);
                continue;
            }

            let servers_json: Vec<Value> = {
                let list = ctx.mgr.servers.lock().unwrap();
                list.iter()
                    .map(|s| {
                        json!({
                            "id": s.id,
                            "name": s.name,
                            "core": s.core,
                            "mcVersion": s.mc_version,
                            "port": s.port,
                            "status": s.status,
                            "cpu": s.cpu,
                            "ramUseGb": s.ram_use_gb,
                            "uptimeSec": s.uptime_sec,
                            "lanAddr": format!("{}:{}", lan_ip(), s.port),
                        })
                    })
                    .collect()
            };
            let _ = &ctx.settings;
            let body = json!({ "app": "HostDeckLauncher", "servers": servers_json }).to_string();
            write_http_json(&mut st, "200 OK", body);
        }
    });
}

#[cfg(test)]
mod server_java_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn override_changes_only_java_and_missing_path_fails() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_str().unwrap();
        let mut command = vec!["java".into(), "-Xmx4G".into(), "-jar".into(), "server.jar".into()];
        apply_server_java(&mut command, Some(path)).unwrap();
        assert_eq!(command, vec![path, "-Xmx4G", "-jar", "server.jar"]);
        let mut default_command = vec!["java".to_owned(), "-jar".to_owned()];
        apply_server_java(&mut default_command, None).unwrap();
        assert_eq!(default_command[0], "java");
        assert!(apply_server_java(&mut default_command, Some("nonexistent-java-test")).is_err());
        let mut script = vec!["start.bat".to_owned()];
        assert!(apply_server_java(&mut script, Some(path)).is_err());
    }

    #[test]
    fn java_selection_is_per_server_persisted_and_resettable() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::resolve(Some(tmp.path()));
        let mgr = ServerManager::default();
        let one = mgr.create_server(&dirs, "one".into(), "paper".into(), "1.20.1".into(), None, 2.0, 80, None);
        let two = mgr.create_server(&dirs, "two".into(), "paper".into(), "1.20.1".into(), None, 2.0, 80, None);
        let request = |java: Option<&str>| -> ServerResources {
            let mut value = json!({"id":one.id,"name":"one","ramGb":2,"cpuLimit":80,"jvmArgs":""});
            if let Some(path) = java { value["javaPath"] = json!(path); }
            serde_json::from_value(value).unwrap()
        };
        mgr.update_resources(&dirs, request(Some("/example/java"))).unwrap();
        mgr.update_resources(&dirs, request(None)).unwrap(); // legacy caller must not clear it
        assert_eq!(ServerManager::load(&dirs).server(one.id).unwrap().java_path.as_deref(), Some("/example/java"));
        assert_eq!(mgr.server(two.id).unwrap().java_path, None);
        mgr.update_resources(&dirs, request(Some(""))).unwrap();
        assert_eq!(mgr.server(one.id).unwrap().java_path, None);
    }
}

#[cfg(test)]
mod server_icon_tests {
    use super::*;
    #[test]
    fn icon_updates_minecraft_with_backup_and_reset_preserves_it() {
        use base64::Engine as _;
        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::resolve(Some(tmp.path()));
        let mgr = ServerManager::default();
        let first = mgr.create_server(&dirs, "one".into(), "paper".into(), "1.20.1".into(), None, 2.0, 80, None);
        let second = mgr.create_server(&dirs, "two".into(), "paper".into(), "1.20.1".into(), None, 2.0, 80, None);
        let server_icon = dirs.server_dir(first.id).join("server-icon.png");
        fs::write(&server_icon, b"previous minecraft icon").unwrap();
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(64, 64).write_to(&mut out, image::ImageFormat::Png).unwrap();
        let png = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(out.into_inner()));
        let updated = mgr.set_server_icon(&dirs, first.id, Some(&png)).unwrap();
        assert_eq!(updated.icon.as_deref(), Some(png.as_str()));
        assert_eq!(ServerManager::load(&dirs).server(first.id).unwrap().icon, updated.icon);
        assert_eq!(image::open(&server_icon).unwrap().width(), 64);
        assert_eq!(mgr.server(second.id).unwrap().icon, None);
        let backups: Vec<_> = fs::read_dir(dirs.root.join("server-icon-backups").join(first.id.to_string())).unwrap().collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(backups[0].as_ref().unwrap().path()).unwrap(), b"previous minecraft icon");
        assert!(mgr.set_server_icon(&dirs, first.id, Some("data:image/png;base64,AAAA")).is_err());
        assert!(mgr.set_server_icon(&dirs, 99999, Some(&png)).is_err());
        let minecraft = fs::read(&server_icon).unwrap();
        mgr.set_server_icon(&dirs, first.id, None).unwrap();
        assert_eq!(ServerManager::load(&dirs).server(first.id).unwrap().icon, None);
        assert_eq!(fs::read(server_icon).unwrap(), minecraft);
    }

}

#[cfg(test)]
mod quick_command_tests {
    use super::*;
    #[test]
    fn commands_are_persisted_per_server_and_invalid_input_does_not_replace_them() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::resolve(Some(tmp.path()));
        let mgr = ServerManager::default();
        let one = mgr.create_server(&dirs, "one".into(), "paper".into(), "1.20.1".into(), None, 2.0, 80, None);
        let two = mgr.create_server(&dirs, "two".into(), "paper".into(), "1.20.1".into(), None, 2.0, 80, None);
        mgr.set_quick_commands(&dirs, one.id, vec!["/my:command value".into()]).unwrap();
        assert_eq!(ServerManager::load(&dirs).server(one.id).unwrap().quick_commands, vec!["/my:command value"]);
        assert!(mgr.server(two.id).unwrap().quick_commands.is_empty());
        assert!(mgr.set_quick_commands(&dirs, one.id, vec!["say hi\nstop".into()]).is_err());
        assert_eq!(mgr.server(one.id).unwrap().quick_commands, vec!["/my:command value"]);
        mgr.set_quick_commands(&dirs, one.id, vec![]).unwrap();
        assert!(ServerManager::load(&dirs).server(one.id).unwrap().quick_commands.is_empty());
    }
}

#[cfg(test)]
mod backup_restore_tests {
    use super::*;
    use zip::ZipArchive;

    #[test]
    fn restore_replaces_server_keeps_current_state_and_delete_validates_name() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::resolve(Some(tmp.path()));
        let mgr = ServerManager::default();
        let srv = mgr.create_server(&dirs, "test".into(), "paper".into(), "1.20.1".into(), None, 1.0, 100, None);
        let srv_dir = dirs.server_dir(srv.id);
        fs::write(srv_dir.join("state.txt"), b"before").unwrap();
        let (item, _) = mgr.backup_server(&dirs, srv.id).unwrap();
        fs::write(srv_dir.join("state.txt"), b"after").unwrap();
        fs::write(srv_dir.join("extra.txt"), b"extra").unwrap();

        let updated = mgr.restore_server_backup(&dirs, srv.id, &item.file).unwrap();
        assert_eq!(fs::read(srv_dir.join("state.txt")).unwrap(), b"before");
        assert!(!srv_dir.join("extra.txt").exists());
        assert_eq!(updated.backups.items.len(), 2);
        let safety = updated.backups.items.iter().find(|b| b.file != item.file).unwrap();
        let mut archive = ZipArchive::new(std::fs::File::open(dirs.server_backup_dir(srv.id).join(&safety.file)).unwrap()).unwrap();
        let mut saved = String::new();
        archive.by_name("state.txt").unwrap().read_to_string(&mut saved).unwrap();
        assert_eq!(saved, "after");

        assert!(mgr.restore_server_backup(&dirs, srv.id, "../escape.zip").is_err());
        assert!(mgr.delete_server_backup(&dirs, srv.id, &safety.file).is_ok());
        assert!(!dirs.server_backup_dir(srv.id).join(&safety.file).exists());
        assert_eq!(ServerManager::load(&dirs).server(srv.id).unwrap().backups.items.len(), 1);
    }
}

#[cfg(test)]
mod shutdown_tests {
    use super::*;

    #[test]
    fn graceful_stop_timeout_is_sixty_seconds_by_default_and_clamped() {
        assert_eq!(parse_server_stop_timeout(None), Duration::from_secs(60));
        assert_eq!(parse_server_stop_timeout(Some("bad")), Duration::from_secs(60));
        assert_eq!(parse_server_stop_timeout(Some("4")), Duration::from_secs(30));
        assert_eq!(parse_server_stop_timeout(Some("90")), Duration::from_secs(90));
        assert_eq!(parse_server_stop_timeout(Some("999")), Duration::from_secs(120));
    }

    #[test]
    fn shutdown_fixture_child() {
        let Some(root) = std::env::var_os("HOSTDECK_SHUTDOWN_TEST_FIXTURE") else {
            return; // Normal runs of the test suite do not set up a child.
        };
        let root = PathBuf::from(root);
        fs::write(root.join("ready"), b"ready").unwrap();
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "stop");
        fs::write(root.join("received"), b"stop").unwrap();
        // Keep simulating a JVM that is busy saving; the parent must not kill it.
        line.clear();
        let _ = std::io::stdin().read_line(&mut line);
    }

    #[test]
    fn graceful_timeout_does_not_kill_or_forget_the_process() {
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirs::resolve(Some(root.path()));
        let manager = ServerManager::default();
        let entry = manager.create_server(&dirs, "test".into(), "vanilla".into(), "1.21".into(), None, 1.0, 100, None);
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["shutdown_fixture_child", "--nocapture"])
            .env("HOSTDECK_SHUTDOWN_TEST_FIXTURE", root.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn().unwrap();
        let pid = child.id();
        manager.running.lock().unwrap().insert(entry.id, RunningServer {
            child, pid, started_at: Instant::now(), job_handle: 0,
            linux_stop: None, linux_join: None, prev_cpu_ticks: None,
            prev_linux_cpu: None, cpu_peak: 0.0,
        });

        let ready_deadline = Instant::now() + Duration::from_secs(5);
        let ready = root.path().join("ready");
        while !ready.exists() && Instant::now() < ready_deadline {
            std::thread::sleep(Duration::from_millis(20));
        }

        let result = manager.stop_server_inner_with_timeout(
            &dirs, entry.id, false, Duration::from_millis(750),
        );
        let still_running = manager.running.lock().unwrap().get_mut(&entry.id)
            .is_some_and(|rs| rs.child.try_wait().unwrap().is_none());

        // Reap the child before assertions, even if a regression changed the result.
        manager.stop_server_with_mode(&dirs, entry.id, true).unwrap();
        assert!(ready.exists(), "fixture did not start");
        assert!(root.path().join("received").exists(), "fixture did not receive stop");
        let err = result.unwrap_err();
        assert!(err.contains("Процесс не завершён принудительно"));
        assert!(still_running);
        assert!(manager.running.lock().unwrap().is_empty());
    }
}
