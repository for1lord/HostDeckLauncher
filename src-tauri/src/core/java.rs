use crate::core::dirs::AppDirs;
use crate::core::fs_ops::sha256_file;
use crate::models::{JavaRuntime, ProgressEvent};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::{AppHandle, Emitter};
use zip::ZipArchive;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// A shared cache is used by client launches, server installs, and Settings.
static JAVA_INSTALL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const JAVA_STAGING_DIR: &str = ".installing";

pub fn java_exe_name() -> &'static str {
    if cfg!(windows) {
        "java.exe"
    } else {
        "java"
    }
}

pub fn parse_java_major(output: &str) -> Option<u32> {
    output.lines().find_map(|line| {
        let line = line.trim();
        let rest = line
            .strip_prefix("java version \"")
            .or_else(|| line.strip_prefix("openjdk version \""))?;
        let (version, _) = rest.split_once('"')?;
        let mut parts = version.split(['.', '-', '_', '+']);
        match parts.next()? {
            "1" => parts.next()?.parse().ok(),
            major => major.parse().ok(),
        }
    })
}

pub fn probe_java_bin(bin: &Path, managed: bool) -> Option<JavaRuntime> {
    let bin = std::path::absolute(bin).ok()?;
    if !bin.is_file() {
        return None;
    }
    let mut cmd = Command::new(&bin);
    cmd.arg("-version");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    // Most JVMs report their version on stderr.
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    let major = parse_java_major(&combined)?;
    let first_line = combined
        .lines()
        .map(str::trim)
        .find(|line| parse_java_major(line).is_some())
        .unwrap_or("");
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
            let mac = ent
                .path()
                .join("Contents")
                .join("Home")
                .join("bin")
                .join(java_exe_name());
            if mac.is_file() {
                return Some(mac);
            }
        }
    }
    None
}

fn java_paths_on_path(path: &OsStr) -> impl Iterator<Item = PathBuf> + '_ {
    std::env::split_paths(path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .filter_map(|dir| std::path::absolute(dir.join(java_exe_name())).ok())
        .filter(|candidate| candidate.is_file())
}

pub fn discover_javas(dirs: &AppDirs) -> Vec<JavaRuntime> {
    let mut by_major = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut add = |bin: PathBuf, managed| {
        if let Ok(bin) = std::path::absolute(bin) {
            if seen.insert(bin.clone()) {
                if let Some(rt) = probe_java_bin(&bin, managed) {
                    by_major.entry(rt.major).or_insert(rt);
                }
            }
        }
    };

    // Prefer launcher-managed Java, then the user's JAVA_HOME and PATH.
    if let Ok(rd) = fs::read_dir(&dirs.java) {
        for ent in rd.flatten() {
            if ent.file_name() == JAVA_STAGING_DIR {
                continue;
            }
            if let Some(bin) = find_java_in_dir(&ent.path()) {
                add(bin, true);
            }
        }
    }
    if let Some(home) = std::env::var_os("JAVA_HOME").filter(|p| !p.is_empty()) {
        if let Some(bin) = find_java_in_dir(Path::new(&home)) {
            add(bin, false);
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for bin in java_paths_on_path(&path) {
            add(bin, false);
        }
    }

    #[cfg(windows)]
    let system_roots = {
        let program_files = std::env::var_os("ProgramW6432")
            .or_else(|| std::env::var_os("ProgramFiles"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
        ["Eclipse Adoptium", "Java", "Microsoft", "Zulu"].map(|vendor| program_files.join(vendor))
    };
    #[cfg(not(windows))]
    let system_roots = ["/usr/lib/jvm", "/Library/Java/JavaVirtualMachines"].map(PathBuf::from);

    for root in system_roots {
        if let Ok(rd) = fs::read_dir(&root) {
            for ent in rd.flatten() {
                if let Some(bin) = find_java_in_dir(&ent.path()) {
                    add(bin, false);
                }
            }
        }
    }

    by_major.into_values().collect()
}

fn select_java(runtimes: Vec<JavaRuntime>, recommended_major: u32) -> Option<JavaRuntime> {
    // Minecraft's bundled/recommended major is not a promise that later JVMs
    // are compatible. Older Forge in particular can fail on modern Java.
    runtimes
        .into_iter()
        .find(|rt| rt.major == recommended_major)
}

pub fn pick_best_java(dirs: &AppDirs, recommended_major: u32) -> Option<JavaRuntime> {
    select_java(discover_javas(dirs), recommended_major)
}

pub fn validate_client_java(
    bin: &Path,
    required_major: u32,
    mc_version: &str,
    loader: &crate::models::LoaderKind,
) -> Result<JavaRuntime, String> {
    let rt = probe_java_bin(bin, false).ok_or_else(|| {
        format!(
            "Не удалось запустить выбранную Java ({}). Выберите исполняемый файл Java или «Автовыбор».",
            bin.display()
        )
    })?;
    validate_client_java_major(rt.major, required_major, mc_version, loader)?;
    Ok(rt)
}

fn validate_client_java_major(
    selected_major: u32,
    required_major: u32,
    mc_version: &str,
    loader: &crate::models::LoaderKind,
) -> Result<(), String> {
    use crate::models::LoaderKind::{Forge, NeoForge};
    // Legacy Forge versions are tied to the JVM they were built around.
    let exact = matches!(loader, Forge | NeoForge) && required_major <= 16;
    if selected_major < required_major || (exact && selected_major != required_major) {
        let requirement = if exact {
            format!("Java {required_major}")
        } else {
            format!("Java {required_major} или новее")
        };
        return Err(format!(
            "Minecraft {mc_version} ({}) требует {requirement}, но выбрана Java {selected_major}. Выберите совместимую Java или «Автовыбор».",
            loader.as_str()
        ));
    }
    Ok(())
}

pub fn java_major_from_metadata(metadata: &serde_json::Value, mc_ver: &str) -> u32 {
    metadata
        .pointer("/javaVersion/majorVersion")
        .and_then(serde_json::Value::as_u64)
        .and_then(|major| u32::try_from(major).ok())
        .filter(|&major| major > 0)
        .unwrap_or_else(|| required_java_for_mc(mc_ver))
}

fn mc_release_parts(mc_ver: &str) -> (u32, u32, u32) {
    // Strip suffixes, but do not mistake a suffix such as pre-2 for the patch.
    let mut parts = mc_ver
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.');
    let major = parts.next().and_then(|part| part.parse().ok()).unwrap_or(1);
    let minor = parts
        .next()
        .and_then(|part| part.parse().ok())
        .unwrap_or(21);
    let patch = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    (major, minor, patch)
}

pub fn required_java_for_mc(mc_ver: &str) -> u32 {
    let (major, minor, patch) = mc_release_parts(mc_ver);
    if major >= 26 {
        25
    } else if minor >= 21 || (minor == 20 && patch >= 5) {
        21
    } else if minor >= 18 {
        17
    } else if minor == 17 {
        16
    } else {
        8
    }
}

// Paper (and the Paper-based Purpur) publishes its own recommended runtime
// matrix, which is not identical to Mojang's client/server version metadata.
// https://docs.papermc.io/paper/getting-started/#requirements
pub fn recommended_java_for_paper(mc_ver: &str) -> u32 {
    let (major, minor, patch) = mc_release_parts(mc_ver);
    if major >= 26 {
        25
    } else if minor >= 20 {
        21
    } else if minor >= 17 {
        17
    } else if minor == 16 && patch >= 5 {
        16
    } else if minor >= 12 {
        11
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
    let _install_guard = JAVA_INSTALL.lock().await;
    let dest_dir = dirs.java.join(major.to_string());
    if let Some(rt) = find_java_in_dir(&dest_dir)
        .and_then(|bin| probe_java_bin(&bin, true))
        .filter(|rt| rt.major == major)
    {
        emit_progress(
            app,
            "java",
            &format!("Java {major} готова"),
            100,
            100,
            true,
            None,
        );
        return Ok(rt);
    }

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
    emit_progress(
        app,
        "java",
        &format!("Поиск Java {major} (Adoptium)..."),
        0,
        100,
        false,
        None,
    );

    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    // In particular, Adoptium publishes Java 16 for Windows x64 as a JDK,
    // but does not publish a standalone Java 16 JRE there.
    let mut package = None;
    for image_type in ["jre", "jdk"] {
        let url = format!(
            "https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture={arch}&image_type={image_type}&os={os_name}&vendor=eclipse"
        );
        let response = client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("Adoptium API error: {e}"))?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            continue;
        }
        let assets: Vec<AdoptiumAsset> = response
            .error_for_status()
            .map_err(|e| format!("Adoptium HTTP error: {e}"))?
            .json()
            .await
            .map_err(|e| format!("Adoptium JSON error: {e}"))?;
        package = assets
            .into_iter()
            .find_map(|a| a.binary.and_then(|b| b.package));
        if package.is_some() {
            break;
        }
    }
    let pkg =
        package.ok_or_else(|| format!("Java {major} (JRE/JDK) не найдена для {os_name}/{arch}"))?;

    let resp = client
        .get(&pkg.link)
        .send()
        .await
        .map_err(|e| format!("Ошибка скачивания Java: {e}"))?
        .error_for_status()
        .map_err(|e| format!("HTTP ошибка Java: {e}"))?;

    let total = resp.content_length().unwrap_or(0);
    fs::create_dir_all(&dirs.cache).map_err(|e| e.to_string())?;
    let mut out = tempfile::NamedTempFile::new_in(&dirs.cache)
        .map_err(|e| format!("Не создать временный файл: {e}"))?;
    let mut stream = resp.bytes_stream();
    use futures_util::StreamExt;
    use std::io::Write;
    let mut got = 0u64;
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Ошибка потока: {e}"))?;
        out.write_all(&bytes)
            .map_err(|e| format!("Ошибка записи: {e}"))?;
        got += bytes.len() as u64;
        emit_progress(
            app,
            "java",
            &format!("Скачивание Java {major}..."),
            got,
            total,
            false,
            None,
        );
    }
    out.flush().map_err(|e| format!("Ошибка записи: {e}"))?;
    let tmp_arc = out.into_temp_path();

    if let Some(ref want_sha) = pkg.checksum {
        let actual = sha256_file(&tmp_arc)?;
        if !actual.eq_ignore_ascii_case(want_sha) {
            return Err(format!("Не совпал SHA-256 для Java {major}"));
        }
    }

    emit_progress(
        app,
        "java",
        &format!("Распаковка Java {major}..."),
        95,
        100,
        false,
        None,
    );
    let staging_root = dirs.java.join(JAVA_STAGING_DIR);
    fs::create_dir_all(&staging_root).map_err(|e| e.to_string())?;
    let staged = tempfile::tempdir_in(&staging_root).map_err(|e| e.to_string())?;

    if pkg.name.ends_with(".zip") {
        let f = File::open(&tmp_arc).map_err(|e| e.to_string())?;
        let mut za = ZipArchive::new(f).map_err(|e| e.to_string())?;
        za.extract(staged.path()).map_err(|e| e.to_string())?;
    } else {
        let f = File::open(&tmp_arc).map_err(|e| e.to_string())?;
        let gz = flate2::read::GzDecoder::new(f);
        let mut ar = tar::Archive::new(gz);
        ar.unpack(staged.path()).map_err(|e| e.to_string())?;
    }

    let bin = find_java_in_dir(staged.path())
        .ok_or_else(|| format!("Java {major} распакована, но бинарник не найден"))?;
    let relative_bin = bin.strip_prefix(staged.path()).map_err(|e| e.to_string())?;
    let mut rt = probe_java_bin(&bin, true)
        .ok_or_else(|| format!("Java {major} не отвечает после установки"))?;
    if rt.major != major {
        return Err(format!(
            "Скачана Java {}, но требовалась Java {major}",
            rt.major
        ));
    }
    if dest_dir.exists() {
        fs::remove_dir_all(&dest_dir)
            .map_err(|e| format!("Не удалось заменить неисправную Java: {e}"))?;
    }
    fs::rename(staged.path(), &dest_dir).map_err(|e| format!("Не удалось установить Java: {e}"))?;
    rt.path = std::path::absolute(dest_dir.join(relative_bin))
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .into_owned();
    emit_progress(
        app,
        "java",
        &format!("Java {major} готова"),
        100,
        100,
        true,
        None,
    );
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::LoaderKind;
    use serde_json::json;

    fn runtime(major: u32) -> JavaRuntime {
        JavaRuntime {
            major,
            path: format!("/test/java-{major}"),
            label: format!("Java {major}"),
            managed: false,
        }
    }

    #[test]
    fn ignores_quoted_numbers_in_jvm_warnings() {
        let output = "Picked up JAVA_TOOL_OPTIONS: -Dexample=\"8\"\nopenjdk version \"21.0.5\"";
        assert_eq!(parse_java_major(output), Some(21));
        assert_eq!(parse_java_major("java version \"1.8.0_401\""), Some(8));
    }

    #[test]
    fn path_discovery_returns_qualified_binaries_and_skips_empty_entries() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first JAVA bin");
        let later = root.path().join("next JAVA bin");
        let missing = root.path().join("not a JAVA bin");
        for candidate in [&first, &later] {
            fs::create_dir(candidate).unwrap();
            fs::write(candidate.join(java_exe_name()), b"fixture").unwrap();
        }
        let path =
            std::env::join_paths([first.as_path(), &missing, Path::new(""), &later]).unwrap();
        assert_eq!(
            java_paths_on_path(&path).collect::<Vec<_>>(),
            vec![first.join(java_exe_name()), later.join(java_exe_name())]
        );
    }

    #[test]
    fn picks_exact_runtime_or_requests_install_for_forge_and_modern_clients() {
        assert!(select_java(vec![runtime(17), runtime(21)], 8).is_none());
        assert_eq!(
            select_java(vec![runtime(17), runtime(8), runtime(21)], 8)
                .unwrap()
                .major,
            8
        );
        assert!(select_java(vec![runtime(17), runtime(25)], 21).is_none());
        assert_eq!(
            select_java(vec![runtime(25), runtime(21)], 21)
                .unwrap()
                .major,
            21
        );
    }

    #[test]
    fn custom_runtime_error_explains_mismatched_major() {
        let err = validate_client_java_major(21, 8, "1.16.5", &LoaderKind::Forge).unwrap_err();
        assert!(err.contains("Java 8") && err.contains("Java 21"));
        assert!(validate_client_java_major(8, 8, "1.16.5", &LoaderKind::Forge).is_ok());
        assert!(validate_client_java_major(17, 21, "1.21.1", &LoaderKind::NeoForge).is_err());
        assert!(validate_client_java_major(25, 21, "1.21.1", &LoaderKind::Vanilla).is_ok());
    }

    #[test]
    fn mojang_metadata_beats_release_fallback() {
        let empty = json!({});
        for (ver, expected) in [
            ("1.16.5", 8),
            ("1.17.1", 16),
            ("1.18", 17),
            ("1.20-pre-5", 17),
            ("1.20.4", 17),
            ("1.20.5", 21),
            ("1.21.4", 21),
            ("26.1", 25),
        ] {
            assert_eq!(java_major_from_metadata(&empty, ver), expected, "{ver}");
        }
        assert_eq!(
            java_major_from_metadata(&json!({"javaVersion": {"majorVersion": 25}}), "snapshot"),
            25
        );
        assert_eq!(recommended_java_for_paper("1.16.4"), 11);
        assert_eq!(recommended_java_for_paper("1.16.5"), 16);
        assert_eq!(recommended_java_for_paper("1.17.1"), 17);
        assert_eq!(recommended_java_for_paper("1.20.4"), 21);
    }

    #[cfg(unix)]
    #[test]
    fn probes_executable_from_path_with_spaces() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let bin_dir = root.path().join("Java directory");
        fs::create_dir(&bin_dir).unwrap();
        let bin = bin_dir.join(java_exe_name());
        fs::write(
            &bin,
            b"#!/bin/sh\ntest \"$1\" = -version || exit 1\necho 'openjdk version \"21.0.5\"' >&2\n",
        )
        .unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::join_paths([bin_dir]).unwrap();
        let candidate = java_paths_on_path(&path).next().unwrap();
        let java = probe_java_bin(&candidate, false).unwrap();
        assert_eq!(java.major, 21);
        assert_eq!(Path::new(&java.path), bin);
    }
}
