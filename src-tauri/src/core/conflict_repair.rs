//! Conservative Fabric conflict workaround. Never identify a mod by filename.
//! We offer reversible disabling only; no compatibility of the remaining graph
//! is inferred from an individual error line.
use super::{fs_ops::{is_link, sha1_file}, mod_repair::{jar_identity, jar_name, physical_directory}};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, path::Path};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConflictFile {
    pub id: String,
    pub file: String,
    pub sha1: String,
}

// Fabric's English diagnostic lines identify the *requiring/incompatible* mod.
// Do not treat the mentioned dependency, suggestions or a matching filename as
// evidence of an installed mod's identity.
fn conflict_ids(text: &str) -> BTreeSet<String> {
    if !text.contains("Mod resolution failed") && !text.contains("Incompatible mods found!") {
        return BTreeSet::new();
    }
    text.lines().filter_map(|line| {
        let line = line.trim().trim_start_matches('-').trim();
        let rest = line.strip_prefix("Mod '").or_else(|| line.strip_prefix("Replace mod '"))?;
        let (_, rest) = rest.split_once("' (")?;
        let (id, tail) = rest.split_once(')')?;
        if !(2..=64).contains(&id.len()) || !id.starts_with(|c: char| c.is_ascii_lowercase()) ||
            !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-') {
            return None;
        }
        if !(tail.contains(" requires ") || tail.contains(" is incompatible with ") || tail.contains(" with any version that is compatible with")) {
            return None;
        }
        if matches!(id, "minecraft" | "java" | "fabricloader" | "quilt_loader") { return None; }
        Some(id.to_owned())
    }).collect()
}

pub fn plan(root: &Path, loader: &str, mc: &str, log: &str) -> Result<Vec<ConflictFile>, String> {
    if !matches!(loader, "fabric" | "quilt") { return Err("Поддерживаются только ошибки Fabric и Quilt".into()); }
    let ids = conflict_ids(log);
    files_for_ids(root, loader, mc, &ids)
}

pub fn find_by_id(root: &Path, loader: &str, mc: &str, id: &str) -> Result<Option<ConflictFile>, String> {
    if !matches!(loader, "fabric" | "quilt") { return Err("Поддерживаются только Fabric и Quilt".into()); }
    if !(2..=64).contains(&id.len()) || !id.starts_with(|c: char| c.is_ascii_lowercase()) ||
        !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-') ||
        matches!(id, "minecraft" | "java" | "fabricloader" | "quilt_loader") {
        return Err("Некорректный ID мода".into());
    }
    Ok(files_for_ids(root, loader, mc, &BTreeSet::from([id.to_owned()]))?.into_iter().next())
}

fn files_for_ids(root: &Path, loader: &str, mc: &str, ids: &BTreeSet<String>) -> Result<Vec<ConflictFile>, String> {
    let mods = root.join("mods");
    if !physical_directory(root) || !physical_directory(&mods) { return Err("Папка mods недоступна или перенаправлена".into()); }
    if ids.is_empty() { return Ok(Vec::new()); }
    let mut candidates = Vec::new();
    let mut ambiguous = BTreeSet::new();
    for entry in fs::read_dir(&mods).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        if jar_name(&name).is_err() { continue; }
        let meta = entry.path().symlink_metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() || is_link(&meta) { continue; }
        let Ok(identity) = jar_identity(&entry.path(), loader, Some(mc)) else { continue };
        // A JAR containing multiple top-level mods cannot be disabled safely as
        // a single identified mod. Also reject duplicate IDs across files.
        for id in identity.primary.iter().filter(|id| ids.contains(*id)) {
            if identity.primary.len() != 1 || candidates.iter().any(|c: &ConflictFile| c.id == *id) {
                ambiguous.insert(id.clone());
            } else {
                candidates.push(ConflictFile { id: id.clone(), file: name.clone(), sha1: sha1_file(&entry.path())? });
            }
        }
    }
    candidates.retain(|c| !ambiguous.contains(&c.id));
    candidates.sort_by(|a,b| a.id.cmp(&b.id));
    Ok(candidates)
}

pub fn disable(root: &Path, loader: &str, mc: &str, log: &str, selected: &ConflictFile) -> Result<(), String> {
    if !plan(root, loader, mc, log)?.contains(selected) {
        return Err("Лог или файл изменился. Повторите анализ конфликта.".into());
    }
    let mods = root.join("mods");
    let source = mods.join(&selected.file);
    let dest = mods.join(format!("{}.disabled", selected.file));
    // create_new semantics: never overwrite an existing disabled JAR. Linking
    // first leaves the original intact if the filesystem cannot create a backup.
    fs::hard_link(&source, &dest).map_err(|e| format!("Не удалось сохранить отключённый файл: {e}"))?;
    if let Err(e) = fs::remove_file(&source) {
        let _ = fs::remove_file(&dest);
        return Err(format!("Не удалось отключить файл: {e}"));
    }
    Ok(())
}

/// Permanent deletion is available only for the exact, freshly revalidated
/// JAR from the current diagnostic. The caller must obtain confirmation.
pub fn delete(root: &Path, loader: &str, mc: &str, log: &str, selected: &ConflictFile) -> Result<(), String> {
    if !plan(root, loader, mc, log)?.contains(selected) {
        return Err("Лог или файл изменился. Повторите анализ конфликта.".into());
    }
    fs::remove_file(root.join("mods").join(&selected.file))
        .map_err(|e| format!("Не удалось удалить файл: {e}"))
}

#[cfg(test)]
mod tests {
    use super::conflict_ids;
    #[test]
    fn parses_only_explicit_fabric_subjects() {
        let log = "Incompatible mods found!\n- Replace mod 'Nvidium' (nvidium) 0.2.6-beta with any version that is compatible with:\n - sodium 0.5.13\n- Mod 'Night Config Fixes' (nightconfigfixes) 8.0.0 is incompatible with any version of mod 'C2ME' (c2me-base), yet a matching version is present!\n- Mod 'Nvidium' (nvidium) 0.2.6-beta requires version 0.5.7 of mod 'Sodium' (sodium), which can't be loaded due to other constraints!";
        assert_eq!(conflict_ids(log).into_iter().collect::<Vec<_>>(), vec!["nightconfigfixes", "nvidium"]);
        assert!(conflict_ids("- Mod 'Fake' (fake) 1 requires any version of missing, which is missing!").is_empty());
        assert!(conflict_ids("Incompatible mods found!\n- Replace mod 'x' (../bad) 1 with any version that is compatible with:").is_empty());
    }

    #[test]
    fn checks_identity_duplicates_stale_content_and_preserves_disabled_file() {
        use super::{plan, disable, find_by_id, delete};
        use std::{fs, io::Write};
        use zip::{ZipWriter, write::SimpleFileOptions};
        fn jar(path: &std::path::Path, id: &str) {
            let mut z = ZipWriter::new(fs::File::create(path).unwrap());
            z.start_file("fabric.mod.json", SimpleFileOptions::default()).unwrap();
            write!(z, r#"{{"id":"{}","version":"1"}}"#, id).unwrap();
            z.finish().unwrap();
        }
        let root = tempfile::tempdir().unwrap();
        let mods = root.path().join("mods"); fs::create_dir(&mods).unwrap();
        let path = mods.join("not-the-mod-name.jar"); jar(&path, "nvidium");
        let log = "Incompatible mods found!\n- Mod 'Nvidium' (nvidium) 1 requires version 1 of mod 'Sodium' (sodium), which can't be loaded due to other constraints!";
        let item = plan(root.path(), "fabric", "1.20.1", log).unwrap().remove(0);
        assert_eq!(find_by_id(root.path(), "fabric", "1.20.1", "nvidium").unwrap(), Some(item.clone()));
        assert!(find_by_id(root.path(), "fabric", "1.20.1", "../bad").is_err());
        let other = mods.join("other.jar"); jar(&other, "nvidium");
        assert_eq!(find_by_id(root.path(), "fabric", "1.20.1", "nvidium").unwrap(), None);
        assert!(plan(root.path(), "fabric", "1.20.1", log).unwrap().is_empty());
        assert!(delete(root.path(), "fabric", "1.20.1", log, &item).is_err());
        assert!(disable(root.path(), "fabric", "1.20.1", log, &item).is_err());
        fs::remove_file(other).unwrap();
        let backup = mods.join("not-the-mod-name.jar.disabled");
        fs::write(&backup, b"do not overwrite").unwrap();
        assert!(disable(root.path(), "fabric", "1.20.1", log, &item).is_err());
        assert_eq!(fs::read(&backup).unwrap(), b"do not overwrite");
        fs::remove_file(&backup).unwrap();
        jar(&path, "other");
        assert!(disable(root.path(), "fabric", "1.20.1", log, &item).is_err());
        jar(&path, "nvidium");
        disable(root.path(), "fabric", "1.20.1", log, &item).unwrap();
        assert!(!path.exists()); assert!(backup.is_file());
        fs::rename(&backup, &path).unwrap();
        assert!(delete(root.path(), "fabric", "1.20.1", "unrelated log", &item).is_err());
        delete(root.path(), "fabric", "1.20.1", log, &item).unwrap();
        assert!(!path.exists());
    }

}
