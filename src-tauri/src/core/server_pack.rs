//! Import data into a *new*, stopped server. An author's Server Pack ZIP is a
//! distribution directory, not necessarily a CurseForge client manifest. Never
//! take its launch command, installer, EULA, network settings or saved world.
use super::catalog::{write_content_meta, InstalledModMeta};
use super::pack_archive::{safe_rel_path, MrpackFile, MrpackIndex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tempfile::TempDir;
use zip::ZipArchive;

const MAX_FILES: usize = 80_000;
const MAX_BYTES: u64 = 32 * 1024u64.pow(3);
const CLIENT_ZIP: &str = "Это клиентская сборка. Выберите «Профиль одиночной игры» или скачайте Server Pack той же версии для сервера.";
const NOT_SERVER: &str = "Нет готовых серверных модов: нужен Server Pack ZIP с папкой mods/ (допускается одна внешняя папка) или сборка .mrpack. ZIP только с установщиком или скриптом запуска не поддерживается.";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Versions {
    pub core: Option<String>,
    pub mc_version: Option<String>,
    pub loader_version: Option<String>,
}
impl Versions {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if let Some(core) = &self.core {
            if !matches!(core.as_str(), "fabric" | "forge" | "neoforge" | "vanilla") {
                return Err(format!(
                    "HostDeck не поддерживает серверное ядро {core} для этой сборки"
                ));
            }
        }
        if self.core.as_deref() == Some("vanilla") && self.loader_version.is_some() {
            return Err("Для Vanilla не указывается версия загрузчика".into());
        }
        for value in self.mc_version.iter().chain(self.loader_version.iter()) {
            if !super::pack_archive::valid_version_id(value) {
                return Err("Некорректная версия Minecraft или загрузчика".into());
            }
        }
        Ok(())
    }
    pub fn confirmed(self, choice: Versions) -> Result<(String, String, Option<String>), String> {
        choice.validate()?;
        if self.core.is_some() && self.core != choice.core
            || self.mc_version.is_some() && self.mc_version != choice.mc_version
            || self.loader_version.is_some() && self.loader_version != choice.loader_version
        {
            return Err("Выбранные версии не совпадают с данными сборки".into());
        }
        Ok((
            choice.core.ok_or("Не указан загрузчик сервера")?,
            choice.mc_version.ok_or("Не указана версия Minecraft")?,
            choice.loader_version,
        ))
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub token: String,
    pub name: String,
    #[serde(flatten)]
    pub versions: Versions,
    pub files: usize,
}
pub struct Prepared {
    pub dir: TempDir,
    pub info: Info,
}
pub struct Download {
    pub url: String,
    pub rel: PathBuf,
    pub sha1: String,
    pub size: u64,
    client_unsupported: bool,
}

// Only a fully prepared private directory gets a short-lived confirmation token.
// Closing the window, cancelling setup or an obsolete token cannot publish it.
#[derive(Default)]
pub struct Slot(Mutex<Option<Prepared>>);
impl Slot {
    pub fn store(&self, pack: Prepared) -> Info {
        let info = pack.info.clone();
        *self.0.lock().unwrap() = Some(pack);
        info
    }
    pub fn take(&self, token: &str) -> Result<Prepared, String> {
        let mut slot = self.0.lock().unwrap();
        if slot.as_ref().is_some_and(|p| p.info.token == token) {
            Ok(slot.take().unwrap())
        } else {
            Err("Импорт сервера уже завершён или отменён".into())
        }
    }
}

fn server_data(path: &Path) -> bool {
    if path == Path::new("server-icon.png")
        || path.starts_with("world/datapacks")
        || path.starts_with("world/serverconfig")
    {
        return true;
    }
    let mut parts = path.iter();
    let first = parts.next().and_then(|s| s.to_str());
    parts.next().is_some()
        && matches!(
            first,
            Some(
                "mods"
                    | "config"
                    | "defaultconfigs"
                    | "kubejs"
                    | "scripts"
                    | "global_packs"
                    | "globalpacks"
                    | "datapacks"
                    | "patchouli_books"
                    | "resourcepacks"
                    | "resources"
                    | "openloader"
            )
        )
}

// Require actual mod files, not a directory named mods or a suggestive ZIP name.
fn distribution_root(zip: &ZipArchive<File>) -> Result<Option<PathBuf>, String> {
    let mut roots = HashSet::new();
    for name in zip.file_names() {
        if !name.to_ascii_lowercase().ends_with(".jar") {
            continue;
        }
        let Some(path) = safe_rel_path(name) else {
            continue;
        };
        let Some(mods) = path
            .parent()
            .filter(|p| p.file_name().is_some_and(|s| s == "mods"))
        else {
            continue;
        };
        let root = mods.parent().unwrap_or(Path::new(""));
        if root.iter().count() <= 1
            && !matches!(
                root.to_str(),
                Some("overrides" | "client-overrides" | ".minecraft" | "minecraft" | "__MACOSX")
            )
        {
            roots.insert(root.to_owned());
        }
    }
    if roots.len() > 1 {
        return Err("В ZIP несколько серверных папок. Перетащите архив одной сборки.".into());
    }
    Ok(roots.into_iter().next())
}

// ServerPackCreator variables are data. Read a few literal assignments; never
// evaluate a shell script or use an archive-supplied command/JVM argument.
fn read_variables(zip: &mut ZipArchive<File>, root: &Path) -> Versions {
    let mut out = Versions::default();
    let variables = root.join("variables.txt");
    let name = zip
        .file_names()
        .find(|n| safe_rel_path(n).as_deref() == Some(&variables))
        .map(str::to_owned);
    if let Some(entry) = name
        .and_then(|n| zip.by_name(&n).ok())
        .filter(|e| e.size() <= 64 * 1024)
    {
        let mut text = String::new();
        if entry.take(64 * 1024 + 1).read_to_string(&mut text).is_ok() {
            for line in text.lines() {
                let Some((k, v)) = line.split_once('=') else {
                    continue;
                };
                let v = v.trim().trim_matches(['\'', '"']);
                if v.is_empty() {
                    continue;
                }
                match k.trim() {
                    "MINECRAFT_VERSION" => out.mc_version = Some(v.to_owned()),
                    "MODLOADER" => out.core = Some(v.to_ascii_lowercase()),
                    "MODLOADER_VERSION" => out.loader_version = Some(v.to_owned()),
                    _ => {}
                }
            }
        }
    }
    out
}

// A deterministic plan: server-overrides beats shared overrides, which beat an
// indexed download. Reject case aliases (these also collide on Windows).
struct Member {
    rel: PathBuf,
    index: usize,
    layer: u8,
    size: u64,
}
type Members = BTreeMap<String, Member>;
fn members(zip: &mut ZipArchive<File>, root: &Path, mr: bool) -> Result<Members, String> {
    let mut members = BTreeMap::<String, Member>::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let path = safe_rel_path(entry.name()).ok_or("Недопустимый путь в серверном архиве")?;
        let (rel, layer) = if mr {
            if let Ok(p) = path.strip_prefix("server-overrides") {
                (p, 1)
            } else if let Ok(p) = path.strip_prefix("overrides") {
                (p, 0)
            } else {
                continue;
            }
        } else if let Ok(rel) = path.strip_prefix(root) {
            (rel, 0)
        } else {
            continue;
        };
        if !server_data(rel) {
            continue;
        }
        if !matches!(entry.unix_mode().unwrap_or(0) & 0o170000, 0 | 0o100000) {
            return Err("Ссылки и специальные файлы в серверной сборке не поддерживаются".into());
        }
        let key = rel.to_string_lossy().to_lowercase();
        if let Some(old) = members.get(&key) {
            if old.rel != rel || old.layer == layer {
                return Err(format!("Конфликт путей в сборке: {}", rel.display()));
            }
            if old.layer > layer {
                continue;
            }
        }
        members.insert(
            key,
            Member {
                rel: rel.to_owned(),
                index: i,
                layer,
                size: entry.size(),
            },
        );
    }
    Ok(members)
}

fn plan_downloads(members: &Members, entries: Vec<MrpackFile>) -> Result<Vec<Download>, String> {
    let mut remaining = MAX_BYTES;
    let mut charge = |size: u64| {
        remaining = remaining
            .checked_sub(size)
            .ok_or("Сборка больше 32 ГиБ после распаковки")?;
        Ok::<(), String>(())
    };
    for m in members.values() {
        charge(m.size)?;
    }
    let mut downloads = Vec::new();
    if entries.len() > MAX_FILES {
        return Err("Слишком много файлов в манифесте".into());
    }
    let mut seen = HashSet::new();
    for f in entries {
        if f.env.as_ref().and_then(|e| e.server.as_deref()) == Some("unsupported") {
            continue;
        }
        let rel = safe_rel_path(&f.path).ok_or("Недопустимый путь в модпаке")?;
        if !server_data(&rel) {
            continue;
        }
        let key = rel.to_string_lossy().to_lowercase();
        if !seen.insert(key.clone()) {
            return Err(format!("Повторяющийся путь: {}", f.path));
        }
        if let Some(m) = members.get(&key) {
            if m.rel != rel {
                return Err(format!("Конфликт регистра: {}", f.path));
            }
            continue;
        }
        let size = f.file_size.ok_or_else(|| format!("Нет fileSize: {}", f.path))?;
        charge(size)?;
        let sha1 = f
            .hashes
            .get("sha1")
            .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| format!("Нет SHA-1: {}", f.path))?
            .clone();
        let url = f
            .downloads
            .into_iter()
            .find(|s| s.starts_with("https://"))
            .ok_or_else(|| format!("Нет HTTPS-ссылки: {}", f.path))?;
        let client_unsupported = f.env.and_then(|e| e.client).as_deref() == Some("unsupported");
        downloads.push(Download { rel, url, sha1, size, client_unsupported });
    }
    Ok(downloads)
}

pub fn unpack(path: &Path, parent: &Path) -> Result<(Prepared, Vec<Download>), String> {
    let mut zip = ZipArchive::new(File::open(path).map_err(|e| e.to_string())?)
        .map_err(|e| format!("Некорректный ZIP/MRPACK: {e}"))?;
    if zip.len() > MAX_FILES {
        return Err("Слишком много записей в архиве".into());
    }
    let mut name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mr = zip.file_names().any(|n| n == "modrinth.index.json");
    let (root, versions, index) = if mr {
        let idx = MrpackIndex::read(&mut zip)?;
        let (loader, loader_version) = idx.loader();
        let mc = idx
            .dependencies
            .get("minecraft")
            .cloned()
            .ok_or("В сборке не указана версия Minecraft")?;
        if let Some(n) = &idx.name {
            name = n.clone();
        }
        (
            PathBuf::new(),
            Versions {
                core: Some(loader.as_str().into()),
                mc_version: Some(mc),
                loader_version,
            },
            Some(idx),
        )
    } else {
        let root = distribution_root(&zip)?.ok_or_else(|| {
            if zip
                .file_names()
                .any(|n| matches!(n, "manifest.json" | "mmc-pack.json"))
            {
                CLIENT_ZIP
            } else {
                NOT_SERVER
            }
        })?;
        let versions = read_variables(&mut zip, &root);
        (root, versions, None)
    };
    versions.validate()?;
    let members = members(&mut zip, &root, mr)?;
    let downloads = plan_downloads(&members, index.map(|i| i.files).unwrap_or_default())?;
    let files = members.len() + downloads.len();
    if files == 0 {
        return Err("В сборке нет файлов для выделенного сервера".into());
    }
    let dir = super::drop_files::private_staging_dir_in(".pack-", parent)?;
    for m in members.into_values() {
        let dst = dir.path().join(m.rel);
        fs::create_dir_all(dst.parent().unwrap()).map_err(|e| e.to_string())?;
        let mut out = File::create_new(dst).map_err(|e| e.to_string())?;
        let ent = zip.by_index(m.index).map_err(|e| e.to_string())?;
        if std::io::copy(&mut ent.take(m.size + 1), &mut out).map_err(|e| e.to_string())? != m.size {
            return Err("Размер файла в ZIP не совпадает с заявленным".into());
        }
    }
    // Keep explicit client exclusions on the server. Only indexed downloads
    // carry this flag; an override at the same path is a different file.
    let mut sides = HashMap::new();
    for d in &downloads {
        if d.client_unsupported && d.rel.parent() == Some(Path::new("mods")) {
            let name = d.rel.file_name().unwrap().to_string_lossy().into_owned();
            sides.insert(name, InstalledModMeta {
                client_side: Some("unsupported".into()),
                ..Default::default()
            });
        }
    }
    if !sides.is_empty() {
        write_content_meta(dir.path(), &sides)?;
    }
    let token = dir.path().file_name().unwrap().to_string_lossy().into_owned();
    Ok((
        Prepared {
            dir,
            info: Info {
                token,
                name,
                versions,
                files,
            },
        },
        downloads,
    ))
}

#[cfg(test)]
mod tests;
