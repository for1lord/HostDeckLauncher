//! HTML drops support browser links as well as files. WebViews deliberately don't
//! expose a File's original path. Stage one file in bounded binary chunks, never
//! accept a destination path from JS, and discard the private directory on drop.
use super::pack_archive::safe_component;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tempfile::TempDir;

pub const CHUNK_SIZE: usize = 1024 * 1024;

pub(crate) fn private_staging_dir(prefix: &str) -> Result<TempDir, String> {
    private_staging_dir_in(prefix, &std::env::temp_dir())
}

pub(crate) fn private_staging_dir_in(prefix: &str, parent: &Path) -> Result<TempDir, String> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    builder
        .prefix(prefix)
        .tempdir_in(parent)
        .map_err(|e| e.to_string())
}

pub struct DroppedFile {
    pub path: PathBuf,
    _dir: TempDir,
}
struct Upload {
    token: String,
    file: File,
    staged: DroppedFile,
    remaining: u64,
}
#[derive(Default)]
pub struct DropSlot(Mutex<Option<Upload>>);

impl DropSlot {
    pub fn begin(&self, name: &str, size: u64) -> Result<String, String> {
        if size == 0 || size > 8 * 1024u64.pow(3) {
            return Err("Ожидается непустой файл размером до 8 ГиБ".into());
        }
        if !safe_component(name) {
            return Err("Некорректное имя файла".into());
        }
        let dir = private_staging_dir("hostdeck-drop-")?;
        let path = dir.path().join(name);
        let file = File::create_new(&path).map_err(|e| e.to_string())?;
        let token = dir.path().file_name().unwrap().to_string_lossy().into_owned();
        *self.0.lock().unwrap() = Some(Upload {
            token: token.clone(),
            file,
            staged: DroppedFile { path, _dir: dir },
            remaining: size,
        });
        Ok(token)
    }

    pub fn append(&self, token: &str, bytes: &[u8]) -> Result<(), String> {
        let mut slot = self.0.lock().unwrap();
        let u = slot
            .as_mut()
            .filter(|u| u.token == token)
            .ok_or("Импорт уже завершён")?;
        if bytes.is_empty() || bytes.len() > CHUNK_SIZE || bytes.len() as u64 > u.remaining {
            return Err("Неверный размер блока файла".into());
        }
        u.file.write_all(bytes).map_err(|e| e.to_string())?;
        u.remaining -= bytes.len() as u64;
        Ok(())
    }

    pub fn take(&self, token: &str) -> Result<DroppedFile, String> {
        let mut slot = self.0.lock().unwrap();
        if !slot.as_ref().is_some_and(|u| u.token == token) {
            return Err("Импорт уже завершён".into());
        }
        let u = slot.take().unwrap();
        if u.remaining != 0 {
            return Err("Файл передан не полностью".into());
        }
        Ok(u.staged)
    }

    pub fn discard(&self, token: &str) {
        let mut slot = self.0.lock().unwrap();
        if slot.as_ref().is_some_and(|u| u.token == token) {
            slot.take();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stage_is_bounded_and_partial_or_obsolete_uploads_cannot_be_imported() {
        let slot = DropSlot::default();
        for name in [
            "../pack.zip",
            "nested/pack.zip",
            "nested\\pack.zip",
            "C:pack.zip",
            "..",
            "",
            "NUL.zip",
            "COM1.jar",
        ] {
            assert!(slot.begin(name, 3).is_err());
        }
        let old = slot.begin("first.zip", 3).unwrap();
        let id = slot.begin("Pack 1.mrpack", 3).unwrap();
        slot.discard(&old);
        assert!(slot.append(&old, b"abc").is_err());
        assert!(slot.append(&id, b"abcd").is_err());
        slot.append(&id, b"a").unwrap();
        assert!(slot.take(&id).is_err());
        let id = slot.begin("Pack 1.mrpack", 3).unwrap();
        slot.append(&id, b"a").unwrap();
        slot.append(&id, b"bc").unwrap();
        let completed = slot.take(&id).unwrap();
        let path = completed.path.clone();
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        drop(completed);
        assert!(!path.exists());
    }
}
