use crate::core::dirs::AppDirs;
use crate::core::fs_ops::sha256_file;
use crate::models::{JavaRuntime, ProgressEvent};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::{AppHandle, Emitter};
use zip::ZipArchive;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn java_exe_name() -> &'static str {
    if cfg!(windows) { "java.exe" } else { "java" }
}

pub fn parse_java_major(output: &str) -> Option<u32> {
    for line in output.lines() {
        if let Some(q1) = line.find('"') {
            let rest = &line[q1 + 1..];
            if let Some(q2) = rest.find('"') {
                let ver = &rest[..q2];
                let mut parts = ver.split(['.', '-', '_']);
                if let Some(first) = parts.next() {
                    if first == "1" {
                        if let Some(sec) = parts.next() {
                            if let Ok(n) = sec.parse::<u32>() {
                                return Some(n);
                            }
                        }
                    } else if let Ok(n) = first.parse::<u32>() {
                        return Some(n);
                    }
                }
            }
        }
    }
    None
}

pub fn probe_java_bin(bin: &Path, managed: bool) -> Option<JavaRuntime> {
    if !bin.is_file() {
        return None;
    }
    let mut cmd = Command::new(bin);
    cmd.arg("-version");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let major = parse_java_major(&combined)?;
    let first_line = combined.lines().next().unwrap_or("").trim();
    Some(JavaRuntime {
        major,
        path: bin.to_string_lossy().into_owned(),
        label: if first_line.is_empty() {
            format!("Java {major}")
        } else {
            format!("Java {major} · {first_line}")
        },
        managed,
    })
}

fn find_java_in_dir(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join("bin").join(java_exe_name());
    if direct.is_file() {
        return Some(direct);
    }
    if let Ok(rd) = fs::read_dir(dir) {
        for ent in rd.flatten() {
            let p = ent.path().join("bin").join(java_exe_name());
            if p.is_file() {
                return Some(p);
            }
            let mac = ent.path().join("Contents").join("Home").join("bin").join(java_exe_name());
            if mac.is_file() {
                return Some(mac);
            }
        }
    }
    None
}

pub fn discover_javas(dirs: &AppDirs) -> Vec<JavaRuntime> {
    let mut by_major: BTreeMap<u32, JavaRuntime> = BTreeMap::new();

    if let Ok(rd) = fs::read_dir(&dirs.java) {
        for ent in rd.flatten() {
            if let Some(bin) = find_java_in_dir(&ent.path()) {
                if let Some(rt) = probe_java_bin(&bin, true) {
                    by_major.insert(rt.major, rt);
                }
            }
        }
    }

    let mut system_dirs = Vec::new();
    if let Ok(jh) = std::env::var("JAVA_HOME") {
        system_dirs.push(PathBuf::from(jh));
    }
    #[cfg(windows)]
    {
        for root in [
            r"C:\Program Files\Eclipse Adoptium",
            r"C:\Program Files\Java",
            r"C:\Program Files\Microsoft",
            r"C:\Program Files\Zulu",
        ] {
            if let Ok(rd) = fs::read_dir(root) {
                for ent in rd.flatten() {
                    system_dirs.push(ent.path());
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        for root in ["/usr/lib/jvm", "/Library/Java/JavaVirtualMachines"] {
            if let Ok(rd) = fs::read_dir(root) {
                for ent in rd.flatten() {
                    system_dirs.push(ent.path());
                }
            }
        }
    }

    for sd in system_dirs {
        if let Some(bin) = find_java_in_dir(&sd) {
            if let Some(rt) = probe_java_bin(&bin, false) {
                by_major.entry(rt.major).or_insert(rt);
            }
        }
    }

    if let Some(rt) = probe_java_bin(Path::new(java_exe_name()), false) {
        by_major.entry(rt.major).or_insert(rt);
    }

    by_major.into_values().collect()
}

pub fn pick_best_java(dirs: &AppDirs, required_major: u32) -> Option<JavaRuntime> {
    let list = discover_javas(dirs);
    if let Some(exact) = list.iter().find(|j| j.major == required_major) {
        return Some(exact.clone());
    }
    list.into_iter()
        .filter(|j| j.major >= required_major)
        .min_by_key(|j| j.major)
}

pub fn required_java_for_mc(mc_ver: &str) -> u32 {
    let nums: Vec<u32> = mc_ver
        .split(['.', '-', '+'])
        .filter_map(|p| p.parse::<u32>().ok())
        .collect();
    let minor = nums.get(1).copied().unwrap_or(21);
    let patch = nums.get(2).copied().unwrap_or(0);
    if nums.first().copied().unwrap_or(1) >= 26 {
        return 25;
    }
    if minor >= 21 || (minor == 20 && patch >= 5) {
        21
    } else if minor >= 18 {
        17
    } else if minor == 17 {
        16
    } else {
        8
    }
}

pub fn jar_required_java(jar_path: &Path) -> Option<u32> {
    let f = File::open(jar_path).ok()?;
    let mut za = ZipArchive::new(f).ok()?;
    let mut max_major = 0u16;
    for i in 0..za.len() {
        let mut ent = za.by_index(i).ok()?;
        if !ent.name().ends_with(".class") {
            continue;
        }
        let mut hdr = [0u8; 8];
        if ent.read_exact(&mut hdr).is_ok() && &hdr[0..4] == b"\xCA\xFE\xBA\xBE" {
            let class_ver = u16::from_be_bytes([hdr[6], hdr[7]]);
            if class_ver > max_major {
                max_major = class_ver;
            }
            if max_major >= 65 {
                break;
            }
        }
    }
    if max_major >= 45 {
        Some((max_major - 44) as u32)
    } else {
        None
    }
}

#[derive(Deserialize)]
struct AdoptiumAsset {
    binary: Option<AdoptiumBinary>,
}

#[derive(Deserialize)]
struct AdoptiumBinary {
    package: Option<AdoptiumPkg>,
}

#[derive(Deserialize)]
struct AdoptiumPkg {
    link: String,
    checksum: Option<String>,
    name: String,
}

pub async fn install_temurin_java(
    app: Option<&AppHandle>,
    dirs: &AppDirs,
    major: u32,
) -> Result<JavaRuntime, String> {
    let os_name = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "mac"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "x64"
    };
    let url = format!(
        "https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture={arch}&image_type=jre&os={os_name}&vendor=eclipse"
    );

    emit_progress(app, "java", &format!("Поиск Java {major} (Adoptium)..."), 0, 100, false, None);

    let client = reqwest::Client::builder()
        .user_agent("HostDeckLauncher/0.1.0")
        .build()
        .map_err(|e| e.to_string())?;

    let assets: Vec<AdoptiumAsset> = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Adoptium API error: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Adoptium HTTP error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Adoptium JSON error: {e}"))?;

    let pkg = assets
        .into_iter()
        .find_map(|a| a.binary.and_then(|b| b.package))
        .ok_or_else(|| format!("JRE {major} не найдена для {os_name}/{arch}"))?;

    let resp = client
        .get(&pkg.link)
        .send()
        .await
        .map_err(|e| format!("Ошибка скачивания Java: {e}"))?
        .error_for_status()
        .map_err(|e| format!("HTTP ошибка Java: {e}"))?;

    let total = resp.content_length().unwrap_or(0);
    let tmp_arc = dirs.cache.join(&pkg.name);
    let mut out = File::create(&tmp_arc).map_err(|e| format!("Не создать файл: {e}"))?;
    let mut stream = resp.bytes_stream();
    use futures_util::StreamExt;
    use std::io::Write;
    let mut got = 0u64;
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Ошибка потока: {e}"))?;
        out.write_all(&bytes).map_err(|e| format!("Ошибка записи: {e}"))?;
        got += bytes.len() as u64;
        emit_progress(app, "java", &format!("Скачивание Java {major}..."), got, total, false, None);
    }
    drop(out);

    if let Some(ref want_sha) = pkg.checksum {
        let actual = sha256_file(&tmp_arc)?;
        if !actual.eq_ignore_ascii_case(want_sha) {
            let _ = fs::remove_file(&tmp_arc);
            return Err(format!("Не совпал SHA-256 для Java {major}"));
        }
    }

    emit_progress(app, "java", &format!("Распаковка Java {major}..."), 95, 100, false, None);
    let dest_dir = dirs.java.join(major.to_string());
    if dest_dir.exists() {
        let _ = fs::remove_dir_all(&dest_dir);
    }
    fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;

    if pkg.name.ends_with(".zip") {
        let f = File::open(&tmp_arc).map_err(|e| e.to_string())?;
        let mut za = ZipArchive::new(f).map_err(|e| e.to_string())?;
        za.extract(&dest_dir).map_err(|e| e.to_string())?;
    } else {
        let f = File::open(&tmp_arc).map_err(|e| e.to_string())?;
        let gz = flate2::read::GzDecoder::new(f);
        let mut ar = tar::Archive::new(gz);
        ar.unpack(&dest_dir).map_err(|e| e.to_string())?;
    }
    let _ = fs::remove_file(&tmp_arc);

    let bin = find_java_in_dir(&dest_dir)
        .ok_or_else(|| format!("Java {major} распакована, но бинарник не найден"))?;
    let rt = probe_java_bin(&bin, true)
        .ok_or_else(|| format!("Java {major} не отвечает после установки"))?;
    emit_progress(app, "java", &format!("Java {major} готова"), 100, 100, true, None);
    Ok(rt)
}

pub fn emit_progress(
    app: Option<&AppHandle>,
    task_id: &str,
    label: &str,
    current: u64,
    total: u64,
    done: bool,
    error: Option<String>,
) {
    if let Some(h) = app {
        let pct = if total > 0 {
            ((current as f64 / total as f64) * 100.0).min(100.0) as u32
        } else if done {
            100
        } else {
            0
        };
        let _ = h.emit(
            "task-progress",
            ProgressEvent {
                task_id: task_id.to_owned(),
                label: label.to_owned(),
                current,
                total,
                pct,
                done,
                error,
            },
        );
    }
    let _ = Cursor::new(Vec::<u8>::new());
}
