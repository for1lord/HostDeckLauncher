//! Launcher-only world avatars. Never modify a Minecraft save's icon.png.
use super::{catalog::bytes_to_data_url, dirs::AppDirs, fs_ops::is_link};
use crate::models::WorldInfo;
use sha2::{Digest, Sha256};
use std::{fs, io::{Read, Write}, path::{Path, PathBuf}};

const LIMIT: u64 = 512 * 1024;

fn icon_path(dirs: &AppDirs, kind: &str, id: &str, folder: &str) -> PathBuf {
    let identity = serde_json::to_vec(&(kind, id, folder)).expect("strings serialize");
    let hash = Sha256::digest(identity);
    let name: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    dirs.root.join("world-icons").join(format!("{name}.img"))
}

fn safe_directory(dirs: &AppDirs, create: bool) -> Result<PathBuf, String> {
    let dir = dirs.root.join("world-icons");
    if create { fs::create_dir_all(&dir).map_err(|e| e.to_string())?; }
    match fs::symlink_metadata(&dir) {
        Ok(m) if m.is_dir() && !is_link(&m) => Ok(dir),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !create => Ok(dir),
        _ => Err("Недопустимая папка иконок миров".into()),
    }
}

fn read_image(path: &Path) -> Result<(Vec<u8>, String), String> {
    let file = fs::File::open(path).map_err(|e| format!("Не открыть изображение: {e}"))?;
    let info = file.metadata().map_err(|e| e.to_string())?;
    if !info.is_file() || info.len() > LIMIT { return Err("Размер иконки не должен превышать 512 КБ".into()); }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT { return Err("Размер иконки не должен превышать 512 КБ".into()); }
    let url = bytes_to_data_url(&bytes).ok_or("Поддерживаются только PNG, JPEG, WEBP или GIF размером до 512 КБ")?;
    Ok((bytes, url))
}

pub fn apply_icons(dirs: &AppDirs, worlds: &mut [WorldInfo]) {
    if safe_directory(dirs, false).is_err() { return; }
    for world in worlds {
        let path = icon_path(dirs, &world.source_kind, &world.source_id, &world.folder);
        if fs::symlink_metadata(&path).ok().is_some_and(|m| m.is_file() && !is_link(&m)) {
            if let Ok((_, icon)) = read_image(&path) {
                world.icon_base64 = Some(icon);
                world.custom_icon = true;
            }
        }
    }
}

/// Call only after verifying the world is still in the corresponding owner's scan.
pub fn set_icon(dirs: &AppDirs, kind: &str, id: &str, folder: &str, source: Option<&Path>) -> Result<(), String> {
    let data = match source {
        Some(path) => Some(read_image(path)?.0),
        None => None,
    };
    let dir = safe_directory(dirs, data.is_some())?;
    let dest = icon_path(dirs, kind, id, folder);
    match fs::symlink_metadata(&dest) {
        Ok(m) if !m.is_file() || is_link(&m) => return Err("Недопустимый файл иконки".into()),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
    }
    if let Some(bytes) = data {
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        temp.write_all(&bytes).map_err(|e| e.to_string())?;
        temp.persist(dest).map_err(|e| e.to_string())?;
    } else if dest.exists() {
        fs::remove_file(dest).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn world(kind: &str, id: &str, folder: &str) -> WorldInfo {
        serde_json::from_value(json!({"folder":folder,"name":"world","gameMode":"Выживание","hardcore":false,
            "sizeMb":1.0,"sourceKind":kind,"sourceId":id,"sourceName":"server", "iconBase64":"original"})).unwrap()
    }
    #[test]
    fn icons_are_scoped_persistent_and_reset_without_touching_saves() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::resolve(Some(tmp.path()));
        let image = tmp.path().join("source.png");
        fs::write(&image, b"\x89PNG\r\n\x1a\nimage").unwrap();
        set_icon(&dirs, "server", "1", "world", Some(&image)).unwrap();
        let mut worlds = vec![world("server", "1", "world"), world("server", "2", "world"), world("instance", "1", "world")];
        apply_icons(&dirs, &mut worlds);
        assert!(worlds[0].custom_icon);
        assert!(worlds[0].icon_base64.as_deref().unwrap().starts_with("data:image/png;base64,"));
        assert!(!worlds[1].custom_icon && !worlds[2].custom_icon);
        fs::write(&image, b"bad image").unwrap();
        assert!(set_icon(&dirs, "server", "1", "world", Some(&image)).is_err());
        let mut after = vec![world("server", "1", "world")];
        apply_icons(&dirs, &mut after);
        assert!(after[0].custom_icon);
        set_icon(&dirs, "server", "1", "world", None).unwrap();
        let mut reset = vec![world("server", "1", "world")];
        apply_icons(&dirs, &mut reset);
        assert!(!reset[0].custom_icon);
        assert_eq!(reset[0].icon_base64.as_deref(), Some("original"));
    }
}
