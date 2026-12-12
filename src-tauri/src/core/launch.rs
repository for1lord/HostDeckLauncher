use crate::core::dirs::AppDirs;
use crate::core::java::{
    emit_progress, install_temurin_java, java_major_from_metadata, pick_best_java, validate_client_java,
};
use crate::core::loaders::resolve_or_install_client_loader;
use crate::core::mc_meta::{ensure_vanilla_json, eval_rules, merge_dedup_classpath, prepare_client_files};
use crate::core::sys_win::{win_close_handle, win_cpu_limit};
use crate::models::{Account, AccountKind, Instance, LauncherSettings, LoaderKind};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct RunningInstance {
    pub child: Child,
    pub job_handle: usize,
    pub started_at: std::time::Instant,
}

pub(crate) fn expand_vars(input: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = input.to_owned();
    for (k, v) in vars {
        out = out.replace(&format!("${{{k}}}"), v);
    }
    out
}

// Forge installs its patched client and loader modules under the instance's library root.
// Some dependencies may instead already be in the shared cache: resolve each module path
// independently rather than silently passing nonexistent paths to Java.
fn resolve_module_paths(jvm: &mut [String], library_root: &Path, shared_root: &Path, sep: &str) -> Result<(), String> {
    for i in 0..jvm.len() {
        if jvm[i] != "-p" && jvm[i] != "--module-path" { continue; }
        if i + 1 >= jvm.len() { return Err("Не указан путь к модулям Java".to_owned()); }
        let mut resolved = Vec::new();
        for entry in jvm[i + 1].split(sep) {
            let path = PathBuf::from(entry);
            if path.exists() { resolved.push(entry.to_owned()); continue; }
            if let Ok(relative) = path.strip_prefix(library_root) {
                let fallback = shared_root.join(relative);
                if fallback.exists() { resolved.push(fallback.to_string_lossy().into_owned()); continue; }
            }
            return Err(format!("Не найден модуль Java для запуска: {}", path.display()));
        }
        jvm[i + 1] = resolved.join(sep);
    }
    Ok(())
}

// Preserve paths containing spaces without interpreting ordinary Windows backslashes as escapes.
fn parse_jvm_args(input: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut started = false;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            let mut count = 1;
            while chars.peek() == Some(&'\\') { chars.next(); count += 1; }
            if chars.peek() == Some(&'"') && quote != Some('\'') {
                current.extend(std::iter::repeat('\\').take(count / 2));
                if count % 2 == 1 { current.push('"'); chars.next(); }
            } else { current.extend(std::iter::repeat('\\').take(count)); }
            started = true;
        } else if (ch == '"' || ch == '\'') && (quote.is_none() || quote == Some(ch)) {
            quote = if quote.is_some() { None } else { Some(ch) };
            started = true;
        } else if ch.is_whitespace() && quote.is_none() {
            if started { args.push(std::mem::take(&mut current)); started = false; }
        } else { current.push(ch); started = true; }
    }
    if quote.is_some() { return Err("Незакрытые кавычки в дополнительных аргументах JVM".to_owned()); }
    if started { args.push(current); }
    Ok(args)
}

fn push_rule_args(
    items: &[Value],
    features: &HashSet<&str>,
    vars: &HashMap<&str, String>,
    out: &mut Vec<String>,
) {
    for item in items {
        if let Some(s) = item.as_str() {
            out.push(expand_vars(s, vars));
        } else if let Some(obj) = item.as_object() {
            if !eval_rules(obj.get("rules"), features) {
                continue;
            }
            if let Some(val) = obj.get("value") {
                if let Some(s) = val.as_str() {
                    out.push(expand_vars(s, vars));
                } else if let Some(arr) = val.as_array() {
                    for x in arr {
                        if let Some(sx) = x.as_str() {
                            out.push(expand_vars(sx, vars));
                        }
                    }
                }
            }
        }
    }
}

/// Makes sure the JVM can find the natives the launcher prepared in `natives_dir`.
///
/// 1.7.10-1.12.2 ship no `arguments.jvm`, so nothing points the JVM at the extracted natives and
/// LWJGL 2 dies with "no lwjgl in java.library.path"; 1.13+ pass the argument themselves. 26.x point
/// java.library.path / jna.tmpdir / the LWJGL extract path / the Netty workdir at sub-directories of
/// the natives dir, which have to exist before those libraries write into them.
pub(crate) fn ensure_native_paths(jvm: &mut Vec<String>, natives_dir: &str) {
    if !jvm.iter().any(|a| a.starts_with("-Djava.library.path=")) {
        jvm.push(format!("-Djava.library.path={natives_dir}"));
    }
    for arg in jvm.iter() {
        if let Some((_, value)) = arg.strip_prefix("-D").and_then(|a| a.split_once('=')) {
            // single directory only - a `;`-separated list is not one path
            if value.starts_with(natives_dir) && !value.contains(';') {
                let _ = fs::create_dir_all(value);
            }
        }
    }
}

pub fn append_instance_log(dirs: &AppDirs, inst_id: &str, line: &str) {
    let log_path = dirs.logs.join(format!("inst-{inst_id}.log"));
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = writeln!(f, "{line}");
    }
}

pub fn read_instance_log(dirs: &AppDirs, inst_id: &str, tail_bytes: usize) -> String {
    let log_path = dirs.logs.join(format!("inst-{inst_id}.log"));
    let Ok(bytes) = fs::read(log_path) else {
        return String::new();
    };
    let slice = if bytes.len() > tail_bytes {
        &bytes[bytes.len() - tail_bytes..]
    } else {
        &bytes[..]
    };
    String::from_utf8_lossy(slice).into_owned()
}

pub fn emit_instance_status(
    app: &AppHandle,
    instances_state: &Arc<Mutex<Vec<Instance>>>,
    inst_id: &str,
    status: &str,
    last_played: Option<i64>,
    play_time_sec: Option<u64>,
) {
    {
        if let Ok(mut list) = instances_state.lock() {
            if let Some(item) = list.iter_mut().find(|x| x.id == inst_id) {
                item.status = status.to_owned();
                if let Some(lp) = last_played {
                    item.last_played = Some(lp);
                }
                if let Some(pt) = play_time_sec {
                    item.play_time_sec = pt;
                }
            }
        }
    }
    let _ = app.emit(
        "instance-status",
        serde_json::json!({
            "id": inst_id,
            "status": status,
            "lastPlayed": last_played,
            "playTimeSec": play_time_sec,
        }),
    );
}

struct PreparingResetGuard {
    active: bool,
    app: AppHandle,
    instances_state: Arc<Mutex<Vec<Instance>>>,
    inst_id: String,
}

impl PreparingResetGuard {
    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for PreparingResetGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        emit_instance_status(&self.app, &self.instances_state, &self.inst_id, "stopped", None, None);
        emit_progress(Some(&self.app), "launch", "Запуск прерван", 100, 100, true, Some("Ошибка запуска".to_owned()));
    }
}

pub async fn launch_instance(
    app: AppHandle,
    dirs: AppDirs,
    inst: Instance,
    account: Account,
    settings: LauncherSettings,
    cf_key: String,
    quick_play_addr: Option<String>,
    running_map: Arc<Mutex<HashMap<String, RunningInstance>>>,
    instances_state: Arc<Mutex<Vec<Instance>>>,
) -> Result<(), String> {
    {
        let map = running_map.lock().unwrap();
        let mut list = instances_state.lock().unwrap();
        let slot = list.iter_mut().find(|x| x.id == inst.id).ok_or("Инстанс не найден")?;
        if map.contains_key(&inst.id) || matches!(slot.status.as_str(), "running" | "preparing") {
            return Err("Этот инстанс уже запущен или подготавливается".to_owned());
        }
        slot.status = "preparing".into(); // reserve under the same lock as the busy check
    }

    emit_instance_status(&app, &instances_state, &inst.id, "preparing", None, None);
    let mut prep_guard = PreparingResetGuard {
        active: true,
        app: app.clone(),
        instances_state: Arc::clone(&instances_state),
        inst_id: inst.id.clone(),
    };

    let mc_dir = dirs.instance_mc_dir(&inst.id);
    fs::create_dir_all(&mc_dir).map_err(|e| e.to_string())?;
    let log_file = dirs.logs.join(format!("inst-{}.log", inst.id));
    let _ = fs::write(&log_file, "");

    if settings.repair_client_pack_mods && inst.loader != LoaderKind::Vanilla {
        let log = |text: &str| {
            let line = format!("[HostDeck] {text}");
            append_instance_log(&dirs, &inst.id, &line);
            let _ = app.emit("instance-log", serde_json::json!({ "id": inst.id, "line": line }));
        };
        let report = super::client_repair::before_launch(
            &dirs.instance_dir(&inst.id),
            &inst.mc_version,
            inst.loader.as_str(),
            &cf_key,
            |label| emit_progress(Some(&app), "launch", label, 2, 100, false, None),
            log,
        )
        .await
        .inspect_err(|e| log(e))?;
        if report.restored > 0 {
            let _ = app.emit("client-pack-restored", serde_json::json!({ "id": inst.id, "count": report.restored }));
        }
        if let Some(e) = report.incomplete {
            log(&e);
            return Err(e);
        }
    }

    // Resolve Java once so a Forge/NeoForge installer and the game use the same JVM.
    let metadata = ensure_vanilla_json(&dirs, &inst.mc_version).await?;
    let java_major = java_major_from_metadata(&metadata, &inst.mc_version);
    let java_bin = if let Some(ref custom_j) = inst.java_path.as_ref().filter(|s| !s.trim().is_empty()) {
        let rt = validate_client_java(
            Path::new(custom_j),
            java_major,
            &inst.mc_version,
            &inst.loader,
        )?;
        PathBuf::from(rt.path)
    } else {
        match pick_best_java(&dirs, java_major) {
            Some(rt) => PathBuf::from(rt.path),
            None => {
                let rt = install_temurin_java(Some(&app), &dirs, java_major).await?;
                PathBuf::from(rt.path)
            }
        }
    };

    emit_progress(Some(&app), "launch", "Подготовка загрузчика...", 5, 100, false, None);

    let (profile_json, extra_libs, _resolved_lver) = resolve_or_install_client_loader(
        Some(&app),
        &dirs,
        &mc_dir,
        &inst.mc_version,
        &inst.loader,
        inst.loader_version.as_deref(),
        &java_bin,
    )
    .await?;

    let prep = prepare_client_files(
        Some(&app),
        &dirs,
        "launch",
        &inst.mc_version,
        &profile_json,
        &extra_libs,
    )
    .await?;

    // Prepare the optional universal companion: a normal mod on Fabric/Quilt and a JVM agent
    // on Vanilla, Forge and NeoForge.
    let companion_agent = prepare_companion_agent(&app, &dirs, &mc_dir, &inst);

    let cp_list = merge_dedup_classpath(&prep.classpath);
    // A missing classpath entry is silently ignored by the JVM and only shows up as a confusing
    // NoClassDefFoundError / ClassNotFoundException inside the game, so fail early with a clear message.
    let missing_libs: Vec<String> = cp_list
        .iter()
        .filter(|p| !p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    if !missing_libs.is_empty() {
        return Err(format!(
            "Не найдены библиотеки для запуска ({}): {}",
            missing_libs.len(),
            missing_libs.join(", ")
        ));
    }
    let sep = if cfg!(windows) { ";" } else { ":" };
    let classpath_str = cp_list
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(sep);

    let mut features = HashSet::new();
    features.insert("has_custom_resolution");
    if quick_play_addr.is_some() {
        features.insert("is_quick_play_multiplayer");
    }

    let token = account
        .access_token
        .clone()
        .unwrap_or_else(|| "0".to_owned());
    let user_type = match account.kind {
        AccountKind::Microsoft => "msa",
        AccountKind::Offline => "legacy",
    };

    let mut vars: HashMap<&str, String> = HashMap::new();
    vars.insert("natives_directory", prep.natives_dir.to_string_lossy().into_owned());
    vars.insert("launcher_name", "HostDeckLauncher".to_owned());
    vars.insert("launcher_version", env!("CARGO_PKG_VERSION").to_owned());
    vars.insert("classpath", classpath_str);
    let library_root = extra_libs.first().unwrap_or(&dirs.libraries);
    vars.insert("library_directory", library_root.to_string_lossy().into_owned());
    vars.insert("classpath_separator", sep.to_owned());
    vars.insert("version_name", inst.mc_version.clone());
    vars.insert("auth_player_name", account.username.clone());
    vars.insert("game_directory", mc_dir.to_string_lossy().into_owned());
    vars.insert("assets_root", dirs.assets.to_string_lossy().into_owned());
    vars.insert("game_assets", dirs.assets.to_string_lossy().into_owned());
    vars.insert("assets_index_name", prep.assets_index_id.clone());
    vars.insert("auth_uuid", account.uuid.clone());
    vars.insert("auth_session", token.clone());
    vars.insert("auth_access_token", token);
    vars.insert("auth_xuid", "0".to_owned());
    vars.insert("clientid", "0".to_owned());
    vars.insert("user_properties", "{}".to_owned());
    vars.insert("user_type", user_type.to_owned());
    vars.insert("version_type", "release".to_owned());
    vars.insert("resolution_width", inst.width.max(640).to_string());
    vars.insert("resolution_height", inst.height.max(480).to_string());
    if let Some(ref addr) = quick_play_addr {
        vars.insert("quickPlayMultiplayer", addr.clone());
    }

    let mut jvm: Vec<String> = vec![
        format!("-Xmx{}M", inst.ram_mb.max(512)),
        format!("-Xms{}M", (inst.ram_mb / 2).max(512)),
        "-Dfile.encoding=UTF-8".to_owned(),
        format!("-Dhostdeck.ipcPort={}", settings.companion_ipc_port),
    ];
    if let Some(sid) = inst.companion_server_id {
        jvm.push(format!("-Dhostdeck.serverId={sid}"));
    }
    if let Some(ref jar) = companion_agent {
        // A Java agent is loader-independent: it works on Vanilla, Fabric, Quilt, Forge and
        // NeoForge, and on every Minecraft/Java version supported by the launcher.
        jvm.push(format!("-javaagent:{}", jar.display()));
    }
    jvm.extend(parse_jvm_args(&inst.jvm_args)?);
    push_rule_args(&prep.jvm_args, &features, &vars, &mut jvm);
    resolve_module_paths(&mut jvm, library_root, &dirs.libraries, sep)?;
    ensure_native_paths(&mut jvm, &vars["natives_directory"]);
    // Guarantee -cp is present even for custom profiles
    if !jvm.iter().any(|a| a == "-cp" || a == "-classpath") {
        jvm.push("-cp".to_owned());
        jvm.push(vars["classpath"].clone());
    }

    let mut game: Vec<String> = Vec::new();
    if !prep.game_args.is_empty() {
        push_rule_args(&prep.game_args, &features, &vars, &mut game);
    } else if let Some(ref leg) = prep.legacy_args {
        for tok in leg.split_whitespace() {
            game.push(expand_vars(tok, &vars));
        }
        if let Some(ref addr) = quick_play_addr {
            if let Some((h, p)) = addr.split_once(':') {
                game.push("--server".to_owned());
                game.push(h.to_owned());
                game.push("--port".to_owned());
                game.push(p.to_owned());
            }
        }
    }

    emit_progress(Some(&app), "launch", "Запуск Minecraft...", 100, 100, true, None);

    // Diagnostics: log the JVM command line (game args are omitted on purpose - they carry the
    // access token). The classpath in here is what to inspect when the client dies on start-up.
    let cmd_line = format!(
        "[HostDeck] {} {} {}",
        java_bin.display(),
        jvm.join(" "),
        prep.main_class
    );
    append_instance_log(&dirs, &inst.id, &cmd_line);
    let _ = app.emit("instance-log", serde_json::json!({ "id": inst.id, "line": cmd_line }));

    let mut cmd = Command::new(&java_bin);
    cmd.args(&jvm)
        .arg(&prep.main_class)
        .args(&game)
        .current_dir(&mc_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().map_err(|e| format!("Не удалось запустить Java: {e}"))?;
    let pid = child.id();
    let job_handle = if cfg!(windows) && inst.cpu_limit < 100 {
        win_cpu_limit(pid, inst.cpu_limit).unwrap_or(0)
    } else {
        0
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    {
        let mut map = running_map.lock().unwrap();
        map.insert(
            inst.id.clone(),
            RunningInstance {
                child,
                job_handle,
                started_at: std::time::Instant::now(),
            },
        );
    }
    prep_guard.disarm();
    emit_instance_status(
        &app,
        &instances_state,
        &inst.id,
        "running",
        Some(crate::core::auth::now_unix()),
        None,
    );

    if settings.hide_on_game_launch {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.hide();
        }
    }

    // Stream stdout/stderr
    for stream_opt in [stdout.map(|s| Box::new(s) as Box<dyn std::io::Read + Send>), stderr.map(|s| Box::new(s) as Box<dyn std::io::Read + Send>)] {
        if let Some(stream) = stream_opt {
            let app_ev = app.clone();
            let dirs_c = dirs.clone();
            let id_c = inst.id.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(stream);
                for line_res in reader.lines() {
                    if let Ok(line) = line_res {
                        append_instance_log(&dirs_c, &id_c, &line);
                        let _ = app_ev.emit("instance-log", serde_json::json!({ "id": id_c, "line": line }));
                    }
                }
            });
        }
    }

    // Monitor exit in background
    let app_mon = app.clone();
    let id_mon = inst.id.clone();
    let dirs_mon = dirs.clone();
    let rmap_mon = Arc::clone(&running_map);
    let ilist_mon = Arc::clone(&instances_state);
    let restore_win = settings.hide_on_game_launch;
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(600));
            let exited = {
                let mut map = rmap_mon.lock().unwrap();
                if let Some(ri) = map.get_mut(&id_mon) {
                    match ri.child.try_wait() {
                        Ok(Some(status)) => {
                            let elapsed = ri.started_at.elapsed().as_secs();
                            let jh = ri.job_handle;
                            map.remove(&id_mon);
                            Some((status.code(), elapsed, jh))
                        }
                        Ok(None) => None,
                        Err(_) => {
                            let jh = ri.job_handle;
                            map.remove(&id_mon);
                            Some((None, 0, jh))
                        }
                    }
                } else {
                    Some((None, 0, 0))
                }
            };
            if let Some((code, elapsed, jh)) = exited {
                win_close_handle(jh);
                let updated_play_time = {
                    let mut list = ilist_mon.lock().unwrap();
                    let mut total_pt = None;
                    if let Some(item) = list.iter_mut().find(|x| x.id == id_mon) {
                        item.status = "stopped".to_owned();
                        item.play_time_sec += elapsed;
                        total_pt = Some(item.play_time_sec);
                    }
                    let _ = crate::core::dirs::save_json_atomic(&dirs_mon.instances_file, &*list);
                    total_pt
                };
                emit_instance_status(&app_mon, &ilist_mon, &id_mon, "stopped", None, updated_play_time);
                let _ = app_mon.emit(
                    "instance-exit",
                    serde_json::json!({ "id": id_mon, "code": code }),
                );
                if restore_win {
                    if let Some(w) = app_mon.get_webview_window("main") {
                        let _ = w.unminimize();
                        let _ = w.show();
                        let _ = w.set_focus();
                    }
                }
                break;
            }
        }
    });

    Ok(())
}

fn companion_search_dirs(app: &AppHandle, dirs: &AppDirs) -> Vec<PathBuf> {
    let mut roots = vec![dirs.root.join("companion")];
    if let Ok(res_dir) = app.path().resource_dir() {
        roots.push(res_dir.clone());
        roots.push(res_dir.join("resources"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            roots.push(parent.join("companion"));
            roots.push(parent.join("resources"));
        }
    }
    let mut unique = Vec::new();
    for root in roots {
        if !unique.contains(&root) {
            unique.push(root);
        }
    }
    unique
}

fn find_companion_file(app: &AppHandle, dirs: &AppDirs, file_name: &str) -> Option<PathBuf> {
    companion_search_dirs(app, dirs)
        .into_iter()
        .map(|dir| dir.join(file_name))
        .find(|path| path.is_file())
}

/// Prepares the optional companion and returns the JAR to pass via `-javaagent`.
///
/// The universal JAR is a regular client mod on Fabric/Quilt. For every other loader (and
/// Vanilla) the launcher uses its JVM-agent entrypoint, so no Forge/NeoForge-specific build and
/// no Minecraft classes are required. This also keeps the feature working on legacy Java 8
/// versions of Minecraft.
fn prepare_companion_agent(
    app: &AppHandle,
    dirs: &AppDirs,
    mc_dir: &Path,
    inst: &Instance,
) -> Option<PathBuf> {
    let mods_dir = mc_dir.join("mods");
    let agent_dir = mc_dir.join("hostdeck");
    let agent_jar = agent_dir.join("hostdeck-companion.jar");

    // Remove artifacts from older launcher versions. Fabric/Quilt gets a fresh copy below;
    // all other loaders use the agent path exclusively.
    for name in ["hostdeck-companion.jar", "hostdeck-companion-fabric.jar"] {
        let _ = fs::remove_file(mods_dir.join(name));
    }

    if !inst.companion_mod_enabled {
        let _ = fs::remove_file(&agent_jar);
        return None;
    }

    let universal_jar = find_companion_file(app, dirs, "hostdeck-companion.jar");

    if matches!(&inst.loader, LoaderKind::Fabric | LoaderKind::Quilt) {
        // Keep the companion visible in the in-game mod list on loaders that can run it as a mod.
        // The legacy name is only a fallback for development checkouts made before the universal
        // artifact existed; release bundles always contain hostdeck-companion.jar.
        let mod_source = universal_jar
            .clone()
            .or_else(|| find_companion_file(app, dirs, "hostdeck-companion-fabric.jar"));
        if let Some(src) = mod_source {
            let _ = fs::create_dir_all(&mods_dir);
            match fs::copy(&src, mods_dir.join("hostdeck-companion.jar")) {
                Ok(_) => {
                    // The Fabric/Quilt entrypoint starts the monitor; no agent is needed.
                    let _ = fs::remove_file(&agent_jar);
                    return None;
                }
                Err(e) => {
                    append_instance_log(
                        dirs,
                        &inst.id,
                        &format!("[HostDeck] Не удалось установить companion-мод: {e}"),
                    );
                }
            }
        }
    }

    let Some(src) = universal_jar else {
        append_instance_log(
            dirs,
            &inst.id,
            "[HostDeck] hostdeck-companion.jar не найден — встроенный мониторинг отключён",
        );
        return None;
    };

    if let Err(e) = fs::create_dir_all(&agent_dir) {
        append_instance_log(
            dirs,
            &inst.id,
            &format!("[HostDeck] Не удалось подготовить companion-агент: {e}"),
        );
        return Some(src);
    }
    if src == agent_jar {
        return Some(agent_jar);
    }
    match fs::copy(&src, &agent_jar) {
        Ok(_) => Some(agent_jar),
        Err(e) => {
            append_instance_log(
                dirs,
                &inst.id,
                &format!(
                    "[HostDeck] Не удалось скопировать companion-агент ({e}); запуск из {}",
                    src.display()
                ),
            );
            Some(src)
        }
    }
}

#[cfg(test)]
mod module_path_tests {
    use super::*;

    #[test]
    fn custom_jvm_args_support_quoted_windows_paths_and_detect_errors() {
        let args = parse_jvm_args(r#"-Xmx4G -javaagent:"C:\Program Files\agent.jar" -Dname='hello world'"#).unwrap();
        assert_eq!(args, vec!["-Xmx4G", r"-javaagent:C:\Program Files\agent.jar", "-Dname=hello world"]);
        assert!(parse_jvm_args("-Dname=\"unfinished").is_err());
    }

    #[test]
    fn forge_modules_use_instance_libraries_with_shared_fallback() {
        let temp = tempfile::tempdir().unwrap();
        let instance = temp.path().join("profile with spaces").join("libraries");
        let shared = temp.path().join("shared libraries");
        fs::create_dir_all(instance.join("cpw/mods")).unwrap();
        fs::create_dir_all(shared.join("org/asm")).unwrap();
        let loader = instance.join("cpw/mods/loader.jar");
        let asm = shared.join("org/asm/asm.jar");
        fs::write(&loader, b"loader").unwrap();
        fs::write(&asm, b"asm").unwrap();
        let mut args = vec!["-p".into(), format!("{};{}", loader.display(), instance.join("org/asm/asm.jar").display())];
        resolve_module_paths(&mut args, &instance, &shared, ";").unwrap();
        assert_eq!(args[1], format!("{};{}", loader.display(), asm.display()));
    }

    #[test]
    fn missing_module_is_reported_before_java_starts() {
        let temp = tempfile::tempdir().unwrap();
        let instance = temp.path().join("instance");
        let mut args = vec!["--module-path".into(), instance.join("missing.jar").to_string_lossy().into_owned()];
        assert!(resolve_module_paths(&mut args, &instance, &temp.path().join("shared"), ";").unwrap_err().contains("missing.jar"));
    }
}
