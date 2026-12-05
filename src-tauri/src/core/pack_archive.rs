use super::dirs::{sanitize_id, AppDirs};
use crate::models::LoaderKind;
use serde::Deserialize;
use serde_json::Value;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

// Client-facing pack directories a server snapshot may copy and subsequently export.
pub(super) const CLIENT_RESOURCE_TREES: &[&str] = &[
    "resourcepacks",
    "resources",
    "patchouli_books",
    "kubejs/assets",
    "kubejs/startup_scripts",
    "kubejs/client_scripts",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackFormat {
    Modrinth,
    CurseForge,
    Prism,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MrpackIndex {
    pub name: Option<String>,
    pub dependencies: std::collections::HashMap<String, String>,
    pub files: Vec<MrpackFile>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MrpackFile {
    pub path: String,
    pub file_size: Option<u64>,
    pub hashes: std::collections::HashMap<String, String>,
    pub downloads: Vec<String>,
    pub env: Option<MrpackEnv>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct MrpackEnv {
    pub client: Option<String>,
    pub server: Option<String>,
}

impl MrpackIndex {
    pub fn read(zip: &mut ZipArchive<File>) -> Result<Self, String> {
        let entry = zip
            .by_name("modrinth.index.json")
            .map_err(|_| "Нет modrinth.index.json")?;
        if entry.size() > 16 * 1024 * 1024 {
            return Err("Слишком большой modrinth.index.json".into());
        }
        serde_json::from_reader(BufReader::new(entry.take(16 * 1024 * 1024 + 1)))
            .map_err(|e| format!("Ошибка JSON mrpack: {e}"))
    }

    pub fn loader(&self) -> (LoaderKind, Option<String>) {
        if let Some(v) = self.dependencies.get("fabric-loader") {
            (LoaderKind::Fabric, Some(v.clone()))
        } else if let Some(v) = self.dependencies.get("quilt-loader") {
            (LoaderKind::Quilt, Some(v.clone()))
        } else if let Some(v) = self.dependencies.get("neoforge") {
            (LoaderKind::NeoForge, Some(v.clone()))
        } else if let Some(v) = self.dependencies.get("forge") {
            (LoaderKind::Forge, Some(v.clone()))
        } else {
            (LoaderKind::Vanilla, None)
        }
    }
}

/// A .zip can also be an outstanding CurseForge resource pack. A filename (or
/// an unrelated manifest.json) alone must not cause a new profile to be created.
pub fn detect(path: &Path) -> Result<Option<PackFormat>, String> {
    let file = File::open(path).map_err(|e| format!("Не открыть архив: {e}"))?;
    let mut zip = ZipArchive::new(file).map_err(|e| format!("Некорректный ZIP/MRPACK: {e}"))?;
    for (name, format) in [
        ("modrinth.index.json", PackFormat::Modrinth),
        ("mmc-pack.json", PackFormat::Prism),
        ("manifest.json", PackFormat::CurseForge),
    ] {
        let Ok(entry) = zip.by_name(name) else { continue };
        const MAX_INDEX: u64 = 16 * 1024 * 1024;
        if entry.size() > MAX_INDEX {
            return Err(format!("Слишком большой {name}"));
        }
        let index: Value = serde_json::from_reader(BufReader::new(entry.take(MAX_INDEX + 1)))
            .map_err(|e| format!("Некорректный {name}: {e}"))?;
        let valid = match format {
            PackFormat::Modrinth => {
                index
                    .pointer("/dependencies/minecraft")
                    .and_then(Value::as_str)
                    .is_some()
                    && index["files"].is_array()
            }
            PackFormat::CurseForge => {
                index
                    .pointer("/minecraft/version")
                    .and_then(Value::as_str)
                    .is_some()
                    && index["files"].is_array()
            }
            PackFormat::Prism => index["components"]
                .as_array()
                .is_some_and(|components| components.iter().any(|c| c["uid"] == "net.minecraft")),
        };
        if valid {
            return Ok(Some(format));
        }
    }
    Ok(None)
}

pub fn required(path: &Path) -> Result<PackFormat, String> {
    detect(path)?.ok_or_else(|| "В архиве нет манифеста сборки Modrinth, CurseForge или Prism".into())
}

pub fn safe_component(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.chars().any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
    ) && !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
}

/// A version is both a URL component and a local file/directory name.
pub(super) fn valid_version_id(value: &str) -> bool {
    value.len() <= 80
        && value.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && safe_component(value)
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || b".+-_".contains(&b))
}

pub fn safe_rel_path(raw: &str) -> Option<PathBuf> {
    if raw.starts_with(['/', '\\']) {
        return None;
    }
    let mut out = PathBuf::new();
    for part in raw.split(['/', '\\']) {
        if part == "." || part.is_empty() {
            continue;
        }
        if !safe_component(part) {
            return None;
        }
        out.push(part);
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Reserve a fresh profile directory atomically. Failed/cancelled imports drop
/// the staging guard, rather than leaving a half-populated directory behind.
pub fn new_profile(dirs: &AppDirs, name: &str) -> Result<(tempfile::TempDir, String, PathBuf), String> {
    let dir = tempfile::Builder::new()
        .prefix(&format!("{}-", sanitize_id(name)))
        .tempdir_in(&dirs.instances)
        .map_err(|e| format!("Не создать новый профиль: {e}"))?;
    let id = dir.path().file_name().unwrap().to_string_lossy().into_owned();
    let mc = dir.path().join(".minecraft");
    fs::create_dir(&mc).map_err(|e| e.to_string())?;
    Ok((dir, id, mc))
}

pub fn extract_files(zip: &mut ZipArchive<File>, mc: &Path, prefixes: &[&str]) -> Result<usize, String> {
    let mut count = 0;
    let mut remaining = 32 * 1024_u64.pow(3);
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        let Some(rel) = prefixes
            .iter()
            .find_map(|&p| name.strip_prefix(p))
            .and_then(safe_rel_path)
        else {
            continue;
        };
        let size = entry.size();
        if size > remaining {
            return Err("Распакованные файлы сборки превышают 32 ГиБ".into());
        }
        let path = mc.join(rel);
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let mut output = File::create(&path).map_err(|e| e.to_string())?;
        let written =
            std::io::copy(&mut entry.take(size + 1), &mut output).map_err(|e| e.to_string())?;
        if written != size {
            return Err(format!("Некорректный размер файла в архиве: {name}"));
        }
        remaining -= written;
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};

    #[test]
    fn recognize_supported_pack_manifests_not_just_a_zip_extension() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("dropped.zip");
        for (name, info, want) in [
            (
                "modrinth.index.json",
                r#"{"dependencies":{"minecraft":"1.20.1"},"files":[]}"#,
                Some(PackFormat::Modrinth),
            ),
            (
                "manifest.json",
                r#"{"minecraft":{"version":"1.20.1"},"files":[]}"#,
                Some(PackFormat::CurseForge),
            ),
            (
                "mmc-pack.json",
                r#"{"components":[{"uid":"net.minecraft","version":"1.20.1"}]}"#,
                Some(PackFormat::Prism),
            ),
            ("manifest.json", r#"{"name":"Texture pack"}"#, None),
            ("pack.mcmeta", "{}", None),
        ] {
            let mut zip = ZipWriter::new(File::create(&path).unwrap());
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(info.as_bytes()).unwrap();
            zip.finish().unwrap();
            assert_eq!(detect(&path).unwrap(), want);
        }
    }

    #[test]
    fn import_extracts_only_pack_contents_into_new_profiles_and_cleans_up_on_failure() {
        let temp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::resolve(Some(temp.path()));
        let original = dirs.instance_mc_dir("Pack");
        fs::create_dir_all(&original).unwrap();
        fs::write(original.join("config.txt"), b"mine").unwrap();
        let archive = temp.path().join("Pack.zip");
        let mut zip = ZipWriter::new(File::create(&archive).unwrap());
        for file in [
            "overrides/config.txt",
            "server-overrides/server.properties",
            "overrides/../outside",
        ] {
            zip.start_file(file, SimpleFileOptions::default()).unwrap();
            zip.write_all(b"from pack").unwrap();
        }
        zip.finish().unwrap();
        let (dir, id, mc) = new_profile(&dirs, "Pack").unwrap();
        let (second, other_id, _) = new_profile(&dirs, "Pack").unwrap();
        assert_ne!(id, other_id);
        assert_ne!(mc, original);
        assert_eq!(
            extract_files(
                &mut ZipArchive::new(File::open(archive).unwrap()).unwrap(),
                &mc,
                &["overrides/", "client-overrides/"]
            )
            .unwrap(),
            1
        );
        assert_eq!(fs::read(mc.join("config.txt")).unwrap(), b"from pack");
        assert_eq!(fs::read(original.join("config.txt")).unwrap(), b"mine");
        let _ = dir.keep();
        drop(second);
        assert!(!dirs.instance_dir(&other_id).exists());
        assert!(dirs.instance_dir(&id).exists());
    }

    #[test]
    fn imports_only_relative_portable_components() {
        assert_eq!(
            safe_rel_path("./config/mod/file.json").unwrap(),
            Path::new("config").join("mod/file.json")
        );
        for path in ["..", "/abs", "C:/other", "config/../elsewhere", "config/NUL.txt"] {
            assert!(safe_rel_path(path).is_none());
        }
    }
}
