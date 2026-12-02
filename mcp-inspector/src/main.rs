use serde_json::{json, Value};
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const APP_URI: &str = "ui://hostdeck-launcher/app.html";
const EMBEDDED_HTML: &str = include_str!("../app.html");

struct Config {
    install_dir: Option<String>,
    project_dir: Option<String>,
    ipc_port: u16,
}

fn default_install_candidates() -> Vec<PathBuf> {
    let mut cands = Vec::new();
    if let Ok(local) = env::var("LOCALAPPDATA") {
        cands.push(PathBuf::from(&local).join("HostDeck Launcher"));
    }
    if let Ok(pf) = env::var("ProgramFiles") {
        cands.push(PathBuf::from(&pf).join("HostDeck Launcher"));
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.to_path_buf());
        }
    }
    if let Ok(cwd) = env::current_dir() {
        cands.push(cwd.join("src-tauri").join("target").join("release"));
    }
    cands
}

fn parse_args() -> Config {
    let mut cfg = Config {
        install_dir: env::var("HOSTDECK_LAUNCHER_DIR").ok().filter(|s| !s.trim().is_empty()),
        project_dir: env::current_dir().ok().map(|p| p.to_string_lossy().into_owned()),
        ipc_port: 29485,
    };
    let args: Vec<String> = env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--install-dir" if i + 1 < args.len() => {
                cfg.install_dir = Some(args[i + 1].clone());
                i += 2;
            }
            "--project" if i + 1 < args.len() => {
                cfg.project_dir = Some(args[i + 1].clone());
                i += 2;
            }
            "--port" if i + 1 < args.len() => {
                if let Ok(p) = args[i + 1].parse::<u16>() {
                    cfg.ipc_port = p;
                }
                i += 2;
            }
            _ => i += 1,
        }
    }
    cfg
}

fn load_app_html() -> String {
    if let Ok(p) = env::var("HOSTDECK_LAUNCHER_MCP_HTML") {
        if let Ok(txt) = fs::read_to_string(p.trim()) {
            if !txt.trim().is_empty() {
                return txt;
            }
        }
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(root) = exe.parent().and_then(|p| p.parent()) {
            let candidate = root.join("ui").join("app.html");
            if let Ok(txt) = fs::read_to_string(candidate) {
                if !txt.trim().is_empty() {
                    return txt;
                }
            }
        }
    }
    EMBEDDED_HTML.to_owned()
}

fn http_local(port: u16, method: &str, path: &str) -> Result<Value, String> {
    let addr = format!("127.0.0.1:{port}");
    let mut stream =
        TcpStream::connect_timeout(&addr.parse().map_err(|e| format!("{e}"))?, Duration::from_millis(800))
            .map_err(|e| format!("Не удалось подключиться к {addr}: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "Некорректный HTTP ответ".to_owned())?;
    let body = &raw[sep + 4..];
    serde_json::from_slice::<Value>(body).map_err(|e| format!("JSON parse: {e}"))
}

#[cfg(windows)]
mod win_probe {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::path::Path;

    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[repr(C)]
    struct VsFixedFileInfo {
        dw_signature: u32,
        dw_struc_version: u32,
        dw_file_version_ms: u32,
        dw_file_version_ls: u32,
        dw_product_version_ms: u32,
        dw_product_version_ls: u32,
        dw_file_flags_mask: u32,
        dw_file_flags: u32,
        dw_file_os: u32,
        dw_file_type: u32,
        dw_file_subtype: u32,
        dw_file_date_ms: u32,
        dw_file_date_ls: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut c_void;
        fn Process32FirstW(snap: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snap: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
        fn CloseHandle(h: *mut c_void) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn TerminateProcess(h: *mut c_void, exit_code: u32) -> i32;
    }

    #[link(name = "version")]
    extern "system" {
        fn GetFileVersionInfoSizeW(file: *const u16, handle: *mut u32) -> u32;
        fn GetFileVersionInfoW(file: *const u16, handle: u32, len: u32, data: *mut u8) -> i32;
        fn VerQueryValueW(
            block: *const u8,
            sub_block: *const u16,
            buf: *mut *const c_void,
            len: *mut u32,
        ) -> i32;
    }

    pub fn list_matching_pids() -> (Vec<u32>, Vec<u32>) {
        let mut launcher_pids = Vec::new();
        let mut webview_pids = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap as isize == -1 {
                return (launcher_pids, webview_pids);
            }
            let mut pe: ProcessEntry32W = std::mem::zeroed();
            pe.dw_size = size_of::<ProcessEntry32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut pe);
            while ok != 0 {
                let end = pe
                    .sz_exe_file
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.sz_exe_file.len());
                let name = String::from_utf16_lossy(&pe.sz_exe_file[..end]).to_ascii_lowercase();
                if name == "hostdeck-launcher.exe" {
                    launcher_pids.push(pe.th32_process_id);
                } else if name == "msedgewebview2.exe" {
                    webview_pids.push(pe.th32_process_id);
                }
                ok = Process32NextW(snap, &mut pe);
            }
            CloseHandle(snap);
        }
        (launcher_pids, webview_pids)
    }

    pub fn kill_pid(pid: u32) {
        unsafe {
            let h = OpenProcess(0x0001, 0, pid);
            if !h.is_null() {
                TerminateProcess(h, 0);
                CloseHandle(h);
            }
        }
    }

    pub fn file_version(path: &Path) -> Option<String> {
        let mut wide: Vec<u16> = path.to_string_lossy().encode_utf16().collect();
        wide.push(0);
        unsafe {
            let mut dummy = 0u32;
            let sz = GetFileVersionInfoSizeW(wide.as_ptr(), &mut dummy);
            if sz == 0 {
                return None;
            }
            let mut data = vec![0u8; sz as usize];
            if GetFileVersionInfoW(wide.as_ptr(), 0, sz, data.as_mut_ptr()) == 0 {
                return None;
            }
            let sub: Vec<u16> = "\\\0".encode_utf16().collect();
            let mut ptr: *const c_void = std::ptr::null();
            let mut len = 0u32;
            if VerQueryValueW(data.as_ptr(), sub.as_ptr(), &mut ptr, &mut len) == 0
                || ptr.is_null()
                || (len as usize) < size_of::<VsFixedFileInfo>()
            {
                return None;
            }
            let info = &*(ptr as *const VsFixedFileInfo);
            Some(format!(
                "{}.{}.{}.{}",
                info.dw_file_version_ms >> 16,
                info.dw_file_version_ms & 0xffff,
                info.dw_file_version_ls >> 16,
                info.dw_file_version_ls & 0xffff
            ))
        }
    }
}

#[cfg(not(windows))]
mod win_probe {
    use std::path::Path;
    pub fn list_matching_pids() -> (Vec<u32>, Vec<u32>) { (Vec::new(), Vec::new()) }
    pub fn kill_pid(_pid: u32) {}
    pub fn file_version(_path: &Path) -> Option<String> { None }
}

fn resolve_install_dir(cfg: &Config, arg_install: Option<&str>) -> PathBuf {
    if let Some(p) = arg_install.filter(|s| !s.trim().is_empty()) {
        return PathBuf::from(p.trim());
    }
    if let Some(ref p) = cfg.install_dir {
        let cand = PathBuf::from(p);
        if cand.join("hostdeck-launcher.exe").is_file() {
            return cand;
        }
    }
    if let Ok(diag) = http_local(cfg.ipc_port, "GET", "/diag") {
        if let Some(exe) = diag.get("exePath").and_then(|v| v.as_str()) {
            if let Some(parent) = Path::new(exe).parent() {
                if parent.join("hostdeck-launcher.exe").is_file() {
                    return parent.to_path_buf();
                }
            }
        }
    }
    for cand in default_install_candidates() {
        if cand.join("hostdeck-launcher.exe").is_file() {
            return cand;
        }
    }
    if let Some(ref proj) = cfg.project_dir {
        let rel = PathBuf::from(proj)
            .join("src-tauri")
            .join("target")
            .join("release");
        if rel.join("hostdeck-launcher.exe").is_file() {
            return rel;
        }
    }
    default_install_candidates()
        .into_iter()
        .next()
        .unwrap_or_else(|| PathBuf::from("."))
}

fn list_crash_dumps() -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let Some(local) = env::var_os("LOCALAPPDATA") else {
        return out;
    };
    let dir = PathBuf::from(local)
        .join("dev.hostdeck.launcher")
        .join("EBWebView")
        .join("Crashpad")
        .join("reports");
    if let Ok(rd) = fs::read_dir(dir) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.extension().and_then(|e| e.to_str()) == Some("dmp") {
                let sz = ent.metadata().map(|m| m.len()).unwrap_or(0);
                out.push((p.file_name().unwrap_or_default().to_string_lossy().into_owned(), sz));
            }
        }
    }
    out
}

fn read_accounts_summary(data_dir: &Path) -> Vec<Value> {
    let acc_file = data_dir.join("accounts.json");
    let Ok(txt) = fs::read_to_string(acc_file) else {
        return Vec::new();
    };
    let Ok(arr) = serde_json::from_str::<Vec<Value>>(&txt) else {
        return Vec::new();
    };
    arr.into_iter()
        .map(|a| {
            json!({
                "id": a.get("id").and_then(|v| v.as_str()).unwrap_or(""),
                "kind": a.get("kind").and_then(|v| v.as_str()).unwrap_or(""),
                "username": a.get("username").and_then(|v| v.as_str()).unwrap_or(""),
                "active": a.get("active").and_then(|v| v.as_bool()).unwrap_or(false),
                "hasSkin": a.get("skinUrl").and_then(|v| v.as_str()).is_some(),
            })
        })
        .collect()
}

fn build_snapshot(cfg: &Config, install_arg: Option<&str>, port_override: Option<u16>, include_checks: bool) -> Value {
    let port = port_override.unwrap_or(cfg.ipc_port);
    let inst_dir = resolve_install_dir(cfg, install_arg);
    let exe_path = inst_dir.join("hostdeck-launcher.exe");
    let dll_path = inst_dir.join("WebView2Loader.dll");
    let jar_path = inst_dir.join("resources").join("hostdeck-companion-fabric.jar");
    let data_dir = inst_dir.join("HostDeckData");

    let has_exe = exe_path.is_file();
    let has_dll = dll_path.is_file();
    let dll_ver = if has_dll { win_probe::file_version(&dll_path) } else { None };
    let has_jar = jar_path.is_file();

    let (launcher_pids, webview_pids) = win_probe::list_matching_pids();
    let dumps = list_crash_dumps();
    let diag_res = http_local(port, "GET", "/diag");
    let diag = diag_res.as_ref().ok();

    let loaded_dll = diag
        .and_then(|d| d.get("webView2LoaderPath"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_owned());
    let loaded_dll_ver = loaded_dll.as_deref().and_then(|p| win_probe::file_version(Path::new(p)));

    let ui_health = diag.and_then(|d| d.get("uiHealth")).cloned();
    let ui_mounted = ui_health
        .as_ref()
        .and_then(|u| u.get("mounted"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let ui_html_len = ui_health
        .as_ref()
        .and_then(|u| u.get("rootHtmlLen"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let ui_err = ui_health
        .as_ref()
        .and_then(|u| u.get("lastError"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_owned());

    let running = !launcher_pids.is_empty() || diag.is_some();
    let pid = diag
        .and_then(|d| d.get("pid"))
        .and_then(|v| v.as_u64())
        .map(|u| u as u32)
        .or_else(|| launcher_pids.first().copied());

    let mut checks = Vec::new();
    if include_checks {
        checks.push(json!({
            "id": "webview2_loader_local",
            "title": "WebView2Loader.dll рядом с .exe",
            "status": if has_dll { "ok" } else { "fail" },
            "detail": if has_dll {
                format!("{} (версия {})", dll_path.display(), dll_ver.as_deref().unwrap_or("?"))
            } else {
                format!("Отсутствует в {} — возможен перехват устаревшей DLL из PATH (например Cloudflare WARP 1.0.992.28)", inst_dir.display())
            }
        }));

        let loaded_ok = loaded_dll
            .as_deref()
            .map(|p| Path::new(p).parent() == Some(inst_dir.as_path()))
            .unwrap_or(has_dll);
        checks.push(json!({
            "id": "webview2_dll_active",
            "title": "Загруженная WebView2Loader.dll в живом процессе",
            "status": if diag.is_none() { "skip" } else if loaded_ok { "ok" } else { "fail" },
            "detail": match (&loaded_dll, &loaded_dll_ver) {
                (Some(p), Some(v)) => format!("{p} (версия {v})"),
                (Some(p), None) => p.clone(),
                _ => "Лаунчер не отвечает на /diag".to_owned(),
            }
        }));

        checks.push(json!({
            "id": "webview2_subprocesses",
            "title": "Дочерние процессы msedgewebview2.exe",
            "status": if !running { "skip" } else if webview_pids.is_empty() { "fail" } else { "ok" },
            "detail": if !running {
                "Лаунчер не запущен".to_owned()
            } else {
                format!("Активных процессов msedgewebview2.exe: {}", webview_pids.len())
            }
        }));

        checks.push(json!({
            "id": "ui_dom_health",
            "title": "Отрисовка Svelte UI в главном окне",
            "status": if diag.is_none() { "skip" } else if ui_mounted && ui_html_len > 200 && ui_err.is_none() { "ok" } else { "fail" },
            "detail": if let Some(err) = &ui_err {
                format!("JS ошибка в UI: {err}")
            } else if ui_mounted {
                format!("DOM смонтирован, HTML={} байт", ui_html_len)
            } else if diag.is_some() {
                "DOM ещё не отчитался или пустой экран".to_owned()
            } else {
                "Нет ответа от 127.0.0.1:/diag".to_owned()
            }
        }));

        checks.push(json!({
            "id": "crashpad_dumps",
            "title": "Краш-дампы WebView2 (Crashpad)",
            "status": if dumps.is_empty() { "ok" } else { "warn" },
            "detail": if dumps.is_empty() {
                "Дампов нет".to_owned()
            } else {
                format!("Найдено {} дамп(ов), последний: {}", dumps.len(), dumps.last().map(|d| d.0.as_str()).unwrap_or(""))
            }
        }));

        checks.push(json!({
            "id": "companion_jar",
            "title": "Встроенный мод-спутник (hostdeck-companion-fabric.jar)",
            "status": if has_jar { "ok" } else { "warn" },
            "detail": if has_jar { format!("{}", jar_path.display()) } else { "Файл ресурса не найден".to_owned() }
        }));
    }

    let (verdict, headline, detail) = if !running {
        (
            "stopped",
            "HostDeck Launcher не запущен",
            format!("Исполняемый файл: {}", exe_path.display()),
        )
    } else if !has_dll || webview_pids.is_empty() || (diag.is_some() && !ui_mounted) || ui_err.is_some() {
        (
            "black_screen_risk",
            "Обнаружена проблема рендеринга / чёрного экрана",
            if !has_dll {
                format!("В папке {} нет актуальной WebView2Loader.dll", inst_dir.display())
            } else if webview_pids.is_empty() {
                "msedgewebview2.exe отсутствует — WebView2 процесс завершился или упал".to_owned()
            } else {
                ui_err.clone().unwrap_or_else(|| "Svelte DOM не смонтирован".to_owned())
            },
        )
    } else if diag.is_none() {
        (
            "error",
            "Процесс запущен (старая сборка без /diag или порт занят)",
            format!("PID {:?}, порт {port} не вернул /diag", pid),
        )
    } else {
        (
            "healthy",
            "HostDeck Launcher работает, WebView2 и UI отрисованы",
            format!(
                "msedgewebview2: {}, DOM: {} Б, загрузчик: {}",
                webview_pids.len(),
                ui_html_len,
                loaded_dll_ver.as_deref().unwrap_or("ok")
            ),
        )
    };

    let accounts = diag
        .and_then(|d| d.get("accounts"))
        .cloned()
        .unwrap_or_else(|| Value::Array(read_accounts_summary(&data_dir)));
    let instances = diag
        .and_then(|d| d.get("instances"))
        .cloned()
        .unwrap_or_else(|| json!([]));
    let servers = diag
        .and_then(|d| d.get("servers"))
        .cloned()
        .unwrap_or_else(|| json!([]));

    json!({
        "summary": { "verdict": verdict, "headline": headline, "detail": detail },
        "install": {
            "installDir": inst_dir.to_string_lossy(),
            "exeExists": has_exe,
            "hasWebView2Loader": has_dll,
            "webView2LoaderVersion": dll_ver,
            "hasCompanionJar": has_jar,
            "dataDir": data_dir.to_string_lossy(),
        },
        "runtime": {
            "running": running,
            "pid": pid,
            "ipcReachable": diag.is_some(),
            "loadedWebView2Loader": loaded_dll,
            "webview2ProcessCount": webview_pids.len(),
            "crashDumpCount": dumps.len(),
            "latestCrashDump": dumps.last().map(|d| d.0.clone()),
            "uiHealth": ui_health,
            "window": diag.and_then(|d| d.get("window")).cloned(),
        },
        "accounts": accounts,
        "instances": instances,
        "servers": servers,
        "checks": checks,
    })
}

fn handle_control(cfg: &Config, args: &Value) -> Result<Value, String> {
    let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("reload_ui");
    let port = args
        .get("port")
        .and_then(|v| v.as_u64())
        .map(|p| p as u16)
        .unwrap_or(cfg.ipc_port);
    let install_arg = args.get("install_dir").and_then(|v| v.as_str());
    let inst_dir = resolve_install_dir(cfg, install_arg);

    let mut log_lines = Vec::new();
    match action {
        "reload_ui" => {
            let res = http_local(port, "POST", "/diag/reload")?;
            log_lines.push(format!("POST /diag/reload -> {res}"));
        }
        "switch_view" => {
            let view = args.get("view").and_then(|v| v.as_str()).unwrap_or("instances");
            let res = http_local(port, "POST", &format!("/diag/view/{view}"))?;
            log_lines.push(format!("POST /diag/view/{view} -> {res}"));
        }
        "probe_all_views" => {
            for v in ["instances", "servers", "catalog", "worlds", "accounts", "network", "settings"] {
                let res = http_local(port, "POST", &format!("/diag/view/{v}"))?;
                std::thread::sleep(Duration::from_millis(160));
                let diag = http_local(port, "GET", "/diag")?;
                let uh = &diag["uiHealth"];
                log_lines.push(format!(
                    "{v}: mounted={} htmlLen={} err={} ({})",
                    uh["mounted"], uh["rootHtmlLen"], uh["lastError"], res["emitted"]
                ));
            }
            let _ = http_local(port, "POST", "/diag/view/instances");
        }
        "restart_local" => {
            let (pids, _) = win_probe::list_matching_pids();
            for pid in pids {
                win_probe::kill_pid(pid);
            }
            std::thread::sleep(Duration::from_millis(400));
            let exe = inst_dir.join("hostdeck-launcher.exe");
            if !exe.is_file() {
                return Err(format!("Не найден {}", exe.display()));
            }
            let mut cmd = Command::new(&exe);
            cmd.current_dir(&inst_dir)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                // Breakaway from caller job object if permitted so MCP/CLI shells never hang on GUI child.
                cmd.creation_flags(0x0000_0008 | 0x0000_0200 | 0x0100_0000);
                if cmd.spawn().is_err() {
                    let mut fallback = Command::new(&exe);
                    fallback
                        .current_dir(&inst_dir)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .creation_flags(0x0000_0008 | 0x0000_0200);
                    fallback
                        .spawn()
                        .map_err(|e| format!("Не удалось запустить {}: {e}", exe.display()))?;
                }
            }
            #[cfg(not(windows))]
            cmd.spawn()
                .map_err(|e| format!("Не удалось запустить {}: {e}", exe.display()))?;
            let mut ok_diag = false;
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(300));
                if let Ok(d) = http_local(port, "GET", "/diag") {
                    if d["uiHealth"]["mounted"].as_bool() == Some(true) {
                        ok_diag = true;
                        break;
                    }
                }
            }
            log_lines.push(format!(
                "Перезапущен {} (UI mounted={ok_diag})",
                exe.display()
            ));
        }
        other => return Err(format!("Неизвестное действие control_launcher: {other}")),
    }

    let mut snap = build_snapshot(cfg, install_arg, Some(port), true);
    if !log_lines.is_empty() {
        snap["logs"] = Value::String(log_lines.join("\n"));
    }
    Ok(json!({
        "content": [{ "type": "text", "text": snap["summary"]["headline"].as_str().unwrap_or("OK") }],
        "structuredContent": snap
    }))
}

fn handle_tool_call(cfg: &Config, name: &str, args: &Value) -> Result<Value, String> {
    let install_arg = args.get("install_dir").and_then(|v| v.as_str());
    let port = args.get("port").and_then(|v| v.as_u64()).map(|p| p as u16);

    match name {
        "inspect_launcher" | "app_refresh_launcher" => {
            let snap = build_snapshot(cfg, install_arg, port, false);
            let txt = format!(
                "{} — {}",
                snap["summary"]["headline"].as_str().unwrap_or(""),
                snap["summary"]["detail"].as_str().unwrap_or("")
            );
            Ok(json!({
                "content": [{ "type": "text", "text": txt }],
                "structuredContent": snap
            }))
        }
        "run_launcher_diagnostics" => {
            let snap = build_snapshot(cfg, install_arg, port, true);
            let txt = serde_json::to_string_pretty(&snap["checks"]).unwrap_or_default();
            Ok(json!({
                "content": [{ "type": "text", "text": txt }],
                "structuredContent": snap
            }))
        }
        "control_launcher" => handle_control(cfg, args),
        _ => Err(format!("Неизвестный инструмент: {name}")),
    }
}

fn tools_list_json() -> Value {
    json!({
        "tools": [
            {
                "name": "inspect_launcher",
                "title": "HostDeck Launcher Inspector",
                "description": "Открывает интерактивный инспектор локального HostDeck Launcher: проверка WebView2Loader.dll, живых процессов msedgewebview2, отрисовки Svelte DOM, аккаунтов и серверов.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "install_dir": { "type": "string", "description": "Папка установки лаунчера (по умолчанию определяется автоматически)" },
                        "port": { "type": "integer", "description": "Порт локального IPC/diag (по умолчанию 29485)" }
                    }
                },
                "_meta": {
                    "ui": { "resourceUri": APP_URI },
                    "com.google.antigravity/ui": {
                        "entrypoints": [
                            { "type": "aux_pane", "title": "HostDeck Launcher" },
                            { "type": "global", "title": "HostDeck Launcher" }
                        ]
                    }
                }
            },
            {
                "name": "run_launcher_diagnostics",
                "title": "Диагностика HostDeck Launcher",
                "description": "Запускает полную проверку локальной версии: наличие и версию WebView2Loader.dll, число процессов msedgewebview2.exe, Crashpad дампы и DOM UI health.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "install_dir": { "type": "string" },
                        "port": { "type": "integer" }
                    }
                },
                "_meta": {
                    "ui": { "resourceUri": APP_URI, "visibility": ["model", "app"] }
                }
            },
            {
                "name": "control_launcher",
                "title": "Управление локальным HostDeck Launcher",
                "description": "Управляет живым окном локального лаунчера: reload_ui, switch_view, probe_all_views (проверяет все 7 вкладок в живом окне), restart_local.",
                "inputSchema": {
                    "type": "object",
                    "required": ["action"],
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["reload_ui", "switch_view", "probe_all_views", "restart_local"]
                        },
                        "view": { "type": "string" },
                        "install_dir": { "type": "string" },
                        "port": { "type": "integer" }
                    }
                },
                "_meta": {
                    "ui": { "visibility": ["model", "app"] }
                }
            },
            {
                "name": "app_refresh_launcher",
                "title": "Обновить инспектор",
                "description": "App-only обновление снимка состояния лаунчера.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "install_dir": { "type": "string" },
                        "port": { "type": "integer" }
                    }
                },
                "_meta": {
                    "ui": { "visibility": ["app"] }
                }
            }
        ]
    })
}

fn write_rpc(stdout: &mut std::io::StdoutLock<'_>, val: &Value) {
    if let Ok(line) = serde_json::to_string(val) {
        let _ = stdout.write_all(line.as_bytes());
        let _ = stdout.write_all(b"\n");
        let _ = stdout.flush();
    }
}

fn main() {
    let cfg = parse_args();
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let reader = BufReader::new(stdin.lock());

    for line_res in reader.lines() {
        let Ok(line) = line_res else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(trimmed) else { continue };
        let Some(req_id) = msg.get("id").cloned() else { continue };
        let method = msg.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

        let resp = match method {
            "initialize" => {
                let pv = params
                    .get("protocolVersion")
                    .and_then(|v| v.as_str())
                    .unwrap_or("2024-11-05");
                json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "protocolVersion": pv,
                        "capabilities": { "tools": {}, "resources": {} },
                        "serverInfo": { "name": "hostdeck-launcher-mcp", "version": env!("CARGO_PKG_VERSION") }
                    }
                })
            }
            "ping" => json!({ "jsonrpc": "2.0", "id": req_id, "result": {} }),
            "tools/list" => json!({ "jsonrpc": "2.0", "id": req_id, "result": tools_list_json() }),
            "tools/call" => {
                let tname = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let targs = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                match handle_tool_call(&cfg, tname, &targs) {
                    Ok(res) => json!({ "jsonrpc": "2.0", "id": req_id, "result": res }),
                    Err(e) => json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": { "content": [{ "type": "text", "text": e }], "isError": true }
                    }),
                }
            }
            "resources/list" => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "resources": [{
                        "uri": APP_URI,
                        "name": "HostDeck Launcher Inspector UI",
                        "mimeType": "text/html;profile=mcp-app",
                        "_meta": { "ui": { "prefersBorder": false } }
                    }]
                }
            }),
            "resources/read" => {
                let uri = params.get("uri").and_then(|v| v.as_str()).unwrap_or("");
                if uri == APP_URI {
                    json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": {
                            "contents": [{
                                "uri": APP_URI,
                                "mimeType": "text/html;profile=mcp-app",
                                "text": load_app_html(),
                                "_meta": { "ui": { "prefersBorder": false } }
                            }]
                        }
                    })
                } else {
                    json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "error": { "code": -32602, "message": format!("Unknown resource URI: {uri}") }
                    })
                }
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            }),
        };
        write_rpc(&mut out, &resp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_list_declares_mcp_app_entrypoints() {
        let v = tools_list_json();
        let tools = v["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 4);
        let first = &tools[0];
        assert_eq!(first["name"], "inspect_launcher");
        assert_eq!(first["_meta"]["ui"]["resourceUri"], APP_URI);
        let eps = first["_meta"]["com.google.antigravity/ui"]["entrypoints"]
            .as_array()
            .unwrap();
        assert_eq!(eps.len(), 2);
    }

    #[test]
    fn embedded_html_uses_mcp_app_sdk() {
        assert!(EMBEDDED_HTML.contains("ui/initialize") || EMBEDDED_HTML.contains("HostDeck Launcher Inspector"));
        assert!(EMBEDDED_HTML.len() < 10 * 1024 * 1024);
    }
}
