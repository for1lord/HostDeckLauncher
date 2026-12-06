//! Change one installed JAR, not an additive catalog install. Network and local
//! uploads stage privately; publication rechecks the exact row the user saw.
use super::{
    catalog_client, find_modrinth_project_by_hash, read_content_meta, with_content_meta,
    write_content_meta, InstalledModMeta,
};
use crate::core::{
    drop_files::private_staging_dir_in,
    fs_ops::{is_link, sha1_file},
    mod_repair::{jar_identity, jar_name, physical_directory},
};
use crate::models::CatalogProvider;
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub(crate) const MAX_JAR: u64 = 512 << 20;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Instance,
    Server,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Target {
    pub target_kind: Kind,
    pub target_id: String,
    pub loader: String,
    pub mc_version: String,
    pub file: String,
    pub sha1: String,
}

fn base(name: &str) -> &str {
    name.strip_suffix(".disabled").unwrap_or(name)
}
fn allowed_name(name: &str) -> Result<&str, String> {
    jar_name(name)?;
    if matches!(
        name.to_ascii_lowercase().as_str(),
        "hostdeck-companion.jar" | "hostdeck-companion-fabric.jar"
    ) {
        return Err("Версией служебного мода управляет лаунчер".into());
    }
    Ok(name)
}

type Records = HashMap<String, InstalledModMeta>;

fn tracked_project(meta: &InstalledModMeta) -> Option<(CatalogProvider, String)> {
    let project = meta.project_id.as_ref()?;
    // Legacy records have no explicit source (same rule as installedProjectSource).
    let decimal = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let source = meta.source.unwrap_or_else(|| {
        if meta.client_side.is_none()
            && meta.server_side.is_none()
            && decimal(project)
            && meta.version_id.as_deref().is_none_or(decimal)
        {
            CatalogProvider::CurseForge
        } else {
            CatalogProvider::Modrinth
        }
    });
    Some((source, project.clone()))
}

impl Target {
    fn path(&self, root: &Path) -> Result<PathBuf, String> {
        allowed_name(base(&self.file))?;
        if !matches!(
            self.loader.as_str(),
            "fabric" | "quilt" | "forge" | "neoforge"
        ) || self.mc_version.is_empty()
        {
            return Err("Для выбора версии нужен профиль или сервер с загрузчиком модов".into());
        }
        let mods = root.join("mods");
        if !physical_directory(root) || !physical_directory(&mods) {
            return Err("Папка mods недоступна или перенаправлена".into());
        }
        let path = mods.join(&self.file);
        if self.sha1.len() != 40
            || !self.sha1.bytes().all(|b| b.is_ascii_hexdigit())
            || !path
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && !is_link(&m))
        {
            return Err("Выбранный файл изменился или недоступен. Обновите список модов.".into());
        }
        Ok(path)
    }

    fn checked_path(&self, root: &Path) -> Result<PathBuf, String> {
        let path = self.path(root)?;
        if !sha1_file(&path)?.eq_ignore_ascii_case(&self.sha1) {
            return Err("Выбранный JAR изменился. Обновите список модов.".into());
        }
        Ok(path)
    }

    fn take_record(&self, entries: &mut Records) -> InstalledModMeta {
        let record = entries
            .remove(base(&self.file))
            .or_else(|| entries.remove(&self.file))
            .unwrap_or_default();
        entries.remove(&self.file); // older records could use the disabled name
        record
    }

    pub(crate) fn inspect(&self, root: &Path) -> Result<InstalledModMeta, String> {
        self.checked_path(root)?;
        Ok(self.take_record(&mut read_content_meta(root)?))
    }

    pub(crate) async fn project(
        &self,
        meta: &InstalledModMeta,
    ) -> Result<(CatalogProvider, String), String> {
        if let Some(project) = tracked_project(meta) {
            return Ok(project);
        }
        let id = find_modrinth_project_by_hash(&catalog_client()?, &self.sha1)
            .await?
            .ok_or("Проект не найден по SHA-1 этого JAR. Можно выбрать файл вручную.")?;
        Ok((CatalogProvider::Modrinth, id))
    }

    fn check_names(&self, mods: &Path, new_base: &str) -> Result<(), String> {
        for e in fs::read_dir(mods).map_err(|e| e.to_string())? {
            let name = e.map_err(|e| e.to_string())?.file_name();
            let n = name.to_string_lossy();
            if n != self.file
                && (base(&n).eq_ignore_ascii_case(new_base)
                    || base(&n).eq_ignore_ascii_case(base(&self.file)))
            {
                return Err(format!(
                    "Конфликт имён: «{n}» уже есть в mods. Файлы не изменены."
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn pin(&self, root: &Path, pinned: bool) -> Result<String, String> {
        let path = self.checked_path(root)?;
        self.check_names(path.parent().unwrap(), base(&self.file))?;
        with_content_meta(root, |mut entries| {
            let mut rec = self.take_record(&mut entries);
            rec.version_pinned = pinned;
            entries.insert(base(&self.file).into(), rec);
            write_content_meta(root, &entries)?;
            Ok(self.file.clone())
        })
    }

    pub(crate) fn replace(
        &self,
        root: &Path,
        staged: &Path,
        catalog: Option<&InstalledModMeta>,
        automatic: bool,
    ) -> Result<String, String> {
        let old = self.path(root)?;
        let mods = old.parent().unwrap();
        let new_base = allowed_name(staged.file_name().and_then(|s| s.to_str()).unwrap_or(""))?;
        let disabled = base(&self.file) != self.file;
        let new_name = format!("{new_base}{}", if disabled { ".disabled" } else { "" });
        let dest = mods.join(&new_name);
        // Copy into a private temp file on the destination filesystem. Do not
        // truncate an old JAR in place (it can have a hard link in the pack cache).
        let mut incoming = NamedTempFile::new_in(mods).map_err(|e| e.to_string())?;
        let src = fs::File::open(staged).map_err(|e| e.to_string())?;
        if src.metadata().map_err(|e| e.to_string())?.len() > MAX_JAR {
            return Err("Слишком большой JAR (максимум 512 МиБ)".into());
        }
        let size =
            io::copy(&mut src.take(MAX_JAR + 1), &mut incoming).map_err(|e| e.to_string())?;
        if size == 0 || size > MAX_JAR {
            return Err("Ожидается JAR до 512 МиБ".into());
        }
        incoming.flush().map_err(|e| e.to_string())?;
        let identify = |p: &Path| jar_identity(p, &self.loader, Some(&self.mc_version));
        let mut new = identify(incoming.path())?;
        let mut previous = identify(&old)?.primary;
        previous.sort();
        new.primary.sort();
        if previous.is_empty()
            || previous.iter().any(|id| id.trim().is_empty())
            || previous != new.primary
        {
            return Err(format!(
                "Не удалось подтвердить, что это тот же мод для {} (ID в JAR не совпадают).",
                self.loader
            ));
        }
        if matches!(
            (self.target_kind, new.environment.as_deref()),
            (Kind::Server, Some("client")) | (Kind::Instance, Some("server" | "dedicated_server"))
        ) {
            return Err("Новый мод не предназначен для этой стороны".into());
        }
        self.checked_path(root)?;
        self.check_names(mods, new_base)?;
        with_content_meta(root, |mut entries| {
            let mut rec = self.take_record(&mut entries);
            if automatic && (rec.version_pinned || disabled || catalog.is_none()) {
                return Err("Версия закреплена или мод отключён: автообновление пропущено".into());
            }
            if let Some(remote) = catalog {
                if tracked_project(&rec).is_some_and(|p| Some(p) != tracked_project(remote)) {
                    return Err("Источник выбранного мода изменился".into());
                }
                rec.source = remote.source;
                rec.project_id.clone_from(&remote.project_id);
                rec.version_id.clone_from(&remote.version_id);
                rec.version_number.clone_from(&remote.version_number);
            } else {
                rec.source = tracked_project(&rec).map(|(provider, _)| provider);
                rec.version_id = None; // a local JAR is not the previously tracked catalog version
                rec.version_number = new.version;
            }
            rec.version_pinned = !automatic;
            if rec.pack_file.is_none() && base(&self.file) != new_base {
                rec.pack_file = Some(base(&self.file).into());
            }
            entries.insert(new_base.into(), rec);
            publish(&old, &dest, incoming, || write_content_meta(root, &entries))?;
            Ok(new_name)
        })
    }
}

// No loader-visible partial files or in-place edits of hard-linked cache files.
// Keep the old bytes until both the replacement and the tracking record are saved.
fn publish(
    old: &Path,
    dest: &Path,
    incoming: NamedTempFile,
    save: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let backup = private_staging_dir_in(".hostdeck-version-", old.parent().unwrap())?;
    let saved = backup.path().join("previous.jar.bak");
    fs::rename(old, &saved).map_err(|e| e.to_string())?;
    let rollback = |why: String, backup: tempfile::TempDir| -> String {
        if old.symlink_metadata().is_ok() {
            return format!(
                "{why}. Имя занято. Прежний JAR сохранён: {}",
                backup.keep().display()
            );
        }
        if let Err(e) = fs::rename(&saved, old) {
            return format!(
                "{why}. Не удалось вернуть прежний JAR: {e}. Копия: {}",
                backup.keep().display()
            );
        }
        why
    };
    if let Err(e) = incoming.persist_noclobber(dest) {
        return Err(rollback(e.to_string(), backup));
    }
    if let Err(e) = save() {
        if let Err(remove) = fs::remove_file(dest) {
            return Err(format!(
                "{e}. Не удалось убрать новый JAR: {remove}. Прежний файл сохранён: {}",
                backup.keep().display()
            ));
        }
        return Err(rollback(e, backup));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
