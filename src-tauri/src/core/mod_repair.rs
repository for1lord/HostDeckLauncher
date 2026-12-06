//! Confirm a loader's *declared* mod ID before publishing a JAR. A filename,
//! project slug, dependency or mention in a description isn't a provided ID.
use super::mod_metadata::{manifest, read_mod_json};
use super::pack_archive::{safe_component, safe_rel_path};
use serde::Deserialize;
use serde_json::Value;
use std::fs::{self, File};
use std::io::{self, Cursor, Read, Seek, Write};
use std::path::Path;
use zip::ZipArchive;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ForgeManifest {
    #[serde(default)]
    client_side_only: bool,
    mods: Vec<ForgeMod>,
}
#[derive(Deserialize)]
struct ForgeMod {
    #[serde(rename = "modId")]
    id: String,
    version: Option<Value>,
}

const CLIENT_ONLY: &str = "Этот мод предназначен только для клиента";

// Fabric API, for example, ships many separately identified modules inside one
// download. Follow only declared jar-in-jar entries, in memory, with a budget
// shared across siblings/levels; never extract files from untrusted archives.
struct NestedBudget {
    count: usize,
    bytes: u64,
}
impl Default for NestedBudget {
    fn default() -> Self {
        Self {
            count: 128,
            bytes: 64 * 1024 * 1024,
        }
    }
}
fn fabric_provides<R: Read + Seek>(
    jar: &mut ZipArchive<R>,
    allow_quilt: bool,
    id: &str,
    depth: u8,
    budget: &mut NestedBudget,
) -> Result<bool, String> {
    // On Quilt its own descriptor takes precedence over Fabric's.
    let quilt = allow_quilt && jar.index_for_name("quilt.mod.json").is_some();
    let name = if quilt {
        "quilt.mod.json"
    } else {
        "fabric.mod.json"
    };
    let meta = read_mod_json(jar, name)?;
    let env = if quilt {
        meta.pointer("/minecraft/environment")
    } else {
        meta.get("environment")
    };
    if env.and_then(Value::as_str) == Some("client") {
        return Err(CLIENT_ONLY.into());
    }
    let decl = if quilt { &meta["quilt_loader"] } else { &meta };
    let primary = decl["id"]
        .as_str()
        .ok_or_else(|| format!("Нет ID мода в {name}"))?;
    if primary == id
        || decl["provides"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|v| v.as_str() == Some(id) || (quilt && v["id"].as_str() == Some(id)))
    {
        return Ok(true);
    }
    if depth >= 3 {
        return Ok(false);
    }
    for nested in decl["jars"].as_array().into_iter().flatten() {
        if budget.count == 0 || budget.bytes == 0 {
            break;
        }
        let Some(name) = (if quilt {
            nested.as_str()
        } else {
            nested["file"].as_str()
        }) else {
            continue;
        };
        if !name.ends_with(".jar") || safe_rel_path(name).is_none() {
            continue;
        }
        let Ok(entry) = jar.by_name(name) else { continue };
        let size = entry.size();
        if size == 0 || size > budget.bytes.min(32 * 1024 * 1024) {
            continue;
        }
        budget.count -= 1;
        budget.bytes -= size;
        let mut data = Vec::new();
        if entry.take(size + 1).read_to_end(&mut data).is_err() || data.len() as u64 != size {
            continue;
        }
        if let Ok(mut child) = ZipArchive::new(Cursor::new(data)) {
            if fabric_provides(&mut child, allow_quilt, id, depth + 1, budget).unwrap_or(false) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn provides(
    path: &Path,
    loader: &str,
    mc: &str,
    id: &str,
    budget: &mut NestedBudget,
) -> Result<bool, String> {
    let mut jar = ZipArchive::new(File::open(path).map_err(|e| format!("Не открыть .jar: {e}"))?)
        .map_err(|_| "Файл не является JAR-архивом".to_owned())?;
    match loader {
        "fabric" | "quilt" => fabric_provides(&mut jar, loader == "quilt", id, 0, budget),
        "forge" | "neoforge" => {
            let name = if loader == "neoforge"
                && (jar.index_for_name("META-INF/neoforge.mods.toml").is_some()
                    || !matches!(mc, "1.20.1" | "1.20.2" | "1.20.3" | "1.20.4"))
            {
                "META-INF/neoforge.mods.toml"
            } else {
                "META-INF/mods.toml"
            };
            let meta: ForgeManifest = toml::from_str(&manifest(&mut jar, name)?)
                .map_err(|_| format!("Некорректный {name}"))?;
            if meta.client_side_only {
                return Err(CLIENT_ONLY.into());
            }
            Ok(meta.mods.iter().any(|m| m.id == id))
        }
        _ => Err("Ядро сервера не поддерживает установку таких модов".into()),
    }
}

/// Declared top-level mods, distinct from aliases/dependencies/nested providers. A
/// replacement must identify the same mod, not just provide one of its aliases.
#[derive(Default)]
pub(crate) struct JarIdentity {
    pub primary: Vec<String>,
    aliases: Vec<String>,
    pub version: Option<String>,
    pub environment: Option<String>,
}

pub(crate) fn jar_identity(
    path: &Path,
    loader: &str,
    mc: Option<&str>,
) -> Result<JarIdentity, String> {
    let mut jar = ZipArchive::new(File::open(path).map_err(|e| e.to_string())?)
        .map_err(|_| "Файл не является JAR-архивом".to_owned())?;
    let mut info = JarIdentity::default();
    let quilt = loader == "quilt" && jar.index_for_name("quilt.mod.json").is_some();
    if quilt
        || (matches!(loader, "fabric" | "quilt") && jar.index_for_name("fabric.mod.json").is_some())
    {
        let v = read_mod_json(
            &mut jar,
            if quilt {
                "quilt.mod.json"
            } else {
                "fabric.mod.json"
            },
        )?;
        let decl = if quilt { &v["quilt_loader"] } else { &v };
        info.primary.extend(decl["id"].as_str().map(str::to_owned));
        info.version = decl["version"].as_str().map(str::to_owned);
        info.environment = v
            .pointer(if quilt {
                "/minecraft/environment"
            } else {
                "/environment"
            })
            .and_then(Value::as_str)
            .map(str::to_owned);
        info.aliases.extend(
            decl["provides"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p.as_str().or_else(|| p["id"].as_str()))
                .map(str::to_owned),
        );
    } else if matches!(loader, "forge" | "neoforge") {
        let neo = loader == "neoforge";
        let desc = if (neo || mc.is_none())
            && jar.index_for_name("META-INF/neoforge.mods.toml").is_some()
        {
            Some("META-INF/neoforge.mods.toml")
        } else if (!neo || matches!(mc, None | Some("1.20.1" | "1.20.2" | "1.20.3" | "1.20.4")))
            && jar.index_for_name("META-INF/mods.toml").is_some()
        {
            Some("META-INF/mods.toml")
        } else {
            None
        };
        if let Some(desc) = desc {
            let meta: ForgeManifest =
                toml::from_str(&manifest(&mut jar, desc)?).map_err(|e| e.to_string())?;
            if meta.client_side_only {
                info.environment = Some("client".into());
            }
            info.version = meta
                .mods
                .first()
                .and_then(|m| m.version.as_ref()?.as_str())
                .filter(|v| !v.contains("${"))
                .map(str::to_owned);
            info.primary.extend(meta.mods.into_iter().map(|m| m.id));
        } else if (!neo || mc.is_none()) && jar.index_for_name("mcmod.info").is_some() {
            let v: Value = serde_json::from_str(&manifest(&mut jar, "mcmod.info")?)
                .map_err(|e| e.to_string())?;
            let mods = v.as_array().or_else(|| v["modList"].as_array());
            info.version = mods
                .and_then(|m| m.first()?["version"].as_str())
                .map(str::to_owned);
            info.primary.extend(
                mods.into_iter()
                    .flatten()
                    .filter_map(|m| m["modid"].as_str())
                    .map(str::to_owned),
            );
        }
    }
    Ok(info)
}

pub(super) fn client_jar_ids(path: &Path, loader: &str) -> Result<Vec<String>, String> {
    let mut info = jar_identity(path, loader, None)?;
    info.primary.append(&mut info.aliases);
    Ok(info.primary)
}

pub fn jar_name(name: &str) -> Result<&str, String> {
    if !safe_component(name) || name.starts_with('.') || !name.to_ascii_lowercase().ends_with(".jar") {
        return Err("Ожидается файл мода с расширением .jar".into());
    }
    Ok(name)
}

pub(crate) fn physical_directory(path: &Path) -> bool {
    let Ok(meta) = path.symlink_metadata() else {
        return false;
    };
    meta.is_dir() && !super::fs_ops::is_link(&meta)
}

/// `root` comes only from the reserved server, `staged` only from a private
/// upload/download. Don't recreate a deleted server, follow a redirected mods
/// directory, overwrite a file or expose a partial JAR (including across drives).
pub fn install(root: &Path, staged: &Path, loader: &str, mc: &str, id: &str) -> Result<String, String> {
    if !(2..=64).contains(&id.len())
        || !id.starts_with(|c: char| c.is_ascii_lowercase())
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
    {
        return Err("Некорректный ID недостающего мода".into());
    }
    let source_name = jar_name(staged.file_name().and_then(|n| n.to_str()).unwrap_or(""))?;
    let name = format!("{}.jar", &source_name[..source_name.len() - 4]);
    if !provides(staged, loader, mc, id, &mut NestedBudget::default())? {
        return Err(format!(
            "Не удалось подтвердить ID {id} в «{name}». Файл не установлен."
        ));
    }
    if !physical_directory(root) {
        return Err("Папка сервера недоступна".into());
    }
    let mods = root.join("mods");
    if let Err(e) = fs::create_dir(&mods) {
        if e.kind() != io::ErrorKind::AlreadyExists {
            return Err(format!("Не открыть папку mods: {e}"));
        }
    }
    if !physical_directory(&mods) {
        return Err("mods должна быть папкой этого сервера".into());
    }
    let dest = mods.join(&name);
    if dest.symlink_metadata().is_ok() {
        return Err(format!("«{name}» уже есть на сервере. Файл не заменён."));
    }
    if mods.join(format!("{name}.disabled")).is_file() {
        return Err(format!(
            "«{name}» уже есть на сервере и отключён. Проверьте его на вкладке «Моды»."
        ));
    }
    // The log describes the last launch, not the current mods directory. Don't
    // create a duplicate provider if another repair already satisfied this ID.
    let mut budget = NestedBudget::default();
    for entry in fs::read_dir(&mods).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_type().is_ok_and(|t| t.is_file())
            && entry.file_name().to_str().is_some_and(|n| jar_name(n).is_ok())
            && provides(&entry.path(), loader, mc, id, &mut budget).unwrap_or(false)
        {
            return Err(format!(
                "На сервере уже есть {id} в «{}». Проверьте лог следующего запуска.",
                entry.file_name().to_string_lossy()
            ));
        }
    }
    let mut tmp = tempfile::NamedTempFile::new_in(&mods).map_err(|e| e.to_string())?;
    io::copy(&mut File::open(staged).map_err(|e| e.to_string())?, &mut tmp)
        .map_err(|e| format!("Не скопировать .jar: {e}"))?;
    tmp.flush().map_err(|e| e.to_string())?;
    tmp.persist_noclobber(dest)
        .map_err(|e| format!("Не удалось добавить «{name}»: {e}"))?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::mod_metadata::MAX_MANIFEST;
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn jar(path: &Path, name: &str, body: &str) {
        let mut zip = ZipWriter::new(File::create(path).unwrap());
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn differently_named_fabric_provider_goes_only_into_selected_server_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let s2 = dir.path().join("servers/2");
        let profile = dir.path().join("instances/client/.minecraft/mods");
        fs::create_dir_all(&s2).unwrap();
        fs::create_dir_all(&profile).unwrap();
        let file = dir.path().join("Prominent-GLOBAL.JAR");
        jar(
            &file,
            "fabric.mod.json",
            r#"{"id":"pack_base","provides":["prominentbase"],"environment":"*"}"#,
        );
        let add = |p: &Path| install(&s2, p, "fabric", "1.20.1", "prominentbase");
        let installed = s2.join("mods").join(add(&file).unwrap());
        assert_eq!(installed.file_name().unwrap(), "Prominent-GLOBAL.jar");
        let original = fs::read(&installed).unwrap();
        assert_eq!(original, fs::read(&file).unwrap());
        jar(&file, "fabric.mod.json", r#"{"id":"prominentbase"}"#);
        assert!(add(&file).is_err());
        let other = dir.path().join("different.jar");
        fs::rename(&file, &other).unwrap();
        assert!(add(&other).is_err());
        assert_eq!(fs::read(installed).unwrap(), original);
        assert_eq!(s2.join("mods").read_dir().unwrap().count(), 1);
        assert_eq!(profile.read_dir().unwrap().count(), 0);
        assert!(!dir.path().join("servers/1").exists());
    }

    #[test]
    fn filename_mentions_dependencies_and_client_only_declarations_do_not_count() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ftbquests.jar");
        let add = || install(dir.path(), &file, "fabric", "1.20.1", "ftbquests");
        for (manifest, body) in [
            (
                "fabric.mod.json",
                r#"{"id":"create_questing","depends":{"ftbquests":"*"},"name":"ftbquests"}"#,
            ),
            ("fabric.mod.json", r#"{"id":"ftbquests","environment":"client"}"#),
            ("fabric.mod.json", "bad json"),
            ("docs/fabric.mod.json", r#"{"id":"ftbquests"}"#),
            ("META-INF/mods.toml", "[[mods]]\nmodId='ftbquests'\n"),
        ] {
            jar(&file, manifest, body);
            assert!(add().is_err());
        }
        jar(&file, "fabric.mod.json", &" ".repeat(MAX_MANIFEST as usize + 1));
        assert!(add().unwrap_err().contains("Слишком большой"));
        fs::write(&file, "not a jar").unwrap();
        assert!(add().is_err());
        assert!(!dir.path().join("mods").exists());
    }

    fn declares(path: &Path, loader: &str, mc: &str, id: &str) -> Result<bool, String> {
        provides(path, loader, mc, id, &mut NestedBudget::default())
    }

    #[test]
    fn only_loader_declared_nested_jars_can_provide_a_module() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("api.jar");
        let nested = dir.path().join("module.jar");
        jar(&nested, "fabric.mod.json", r#"{"id":"api_module"}"#);
        for declared in [false, true] {
            let mut zip = ZipWriter::new(File::create(&file).unwrap());
            zip.start_file("fabric.mod.json", SimpleFileOptions::default())
                .unwrap();
            let meta = if declared {
                r#"{"id":"bundle","jars":[{"file":"libs/module.jar"}]}"#
            } else {
                r#"{"id":"bundle"}"#
            };
            zip.write_all(meta.as_bytes()).unwrap();
            zip.start_file("libs/module.jar", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&fs::read(&nested).unwrap()).unwrap();
            zip.finish().unwrap();
            assert_eq!(
                declares(&file, "fabric", "1.20.1", "api_module").unwrap(),
                declared
            );
            let mut limited = NestedBudget { count: 1, bytes: 1 };
            assert!(!provides(&file, "fabric", "1.20.1", "api_module", &mut limited).unwrap());
        }
    }

    #[test]
    fn quilt_aliases_and_only_the_forge_mods_tables_are_providers() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("bundle.jar");
        jar(
            &file,
            "quilt.mod.json",
            r#"{"quilt_loader":{"id":"bundle","provides":[{"id":"quests"}]}}"#,
        );
        assert!(declares(&file, "quilt", "1.20.1", "quests").unwrap());
        assert!(declares(&file, "fabric", "1.20.1", "quests").is_err());
        let toml = "[[mods]]\nmodId='bundle'\n[[mods]]\nmodId='quests'\n[[dependencies.bundle]]\nmodId='other'\n";
        for (loader, meta) in [
            ("forge", "META-INF/mods.toml"),
            ("neoforge", "META-INF/neoforge.mods.toml"),
        ] {
            jar(&file, meta, toml);
            assert!(declares(&file, loader, "1.21.1", "quests").unwrap());
            assert!(!declares(&file, loader, "1.21.1", "other").unwrap());
            jar(&file, meta, &format!("clientSideOnly=true\n{toml}"));
            assert!(declares(&file, loader, "1.21.1", "quests").is_err());
        }
    }

    #[test]
    fn cannot_recreate_an_absent_server_or_overwrite_a_disabled_mod() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("FTB-1.jar");
        jar(&file, "fabric.mod.json", r#"{"id":"ftbquests"}"#);
        let add = |p: &Path| install(p, &file, "fabric", "1.20.1", "ftbquests");
        let root = dir.path().join("2");
        assert!(add(&root).is_err());
        assert!(!root.exists());
        fs::create_dir_all(root.join("mods")).unwrap();
        fs::write(root.join("mods/FTB-1.jar.disabled"), "keep").unwrap();
        assert!(add(&root).unwrap_err().contains("отключён"));
        assert!(!root.join("mods/FTB-1.jar").exists());
        for bad in ["../FTB.jar", "CON.jar", ".hidden.jar", "pack.zip"] {
            assert!(jar_name(bad).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn cannot_install_through_a_mods_link_to_the_client() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("server");
        let client = dir.path().join("client");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&client).unwrap();
        std::os::unix::fs::symlink(&client, root.join("mods")).unwrap();
        let file = dir.path().join("FTB.jar");
        jar(&file, "fabric.mod.json", r#"{"id":"ftbquests"}"#);
        assert!(install(&root, &file, "fabric", "1.20.1", "ftbquests").is_err());
        assert_eq!(client.read_dir().unwrap().count(), 0);
    }
}
