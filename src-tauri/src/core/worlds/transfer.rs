//! Preview and install one singleplayer save on a stopped server. Nothing in a
//! preview writes to disk. Only native, re-discovered paths are used for renames.
use super::{
    dimensions, is_world_dir, legacy_transfer_copy, now_stamp, read_level_name, safe_world_folder,
};
use crate::core::fs_ops::{sha256_file, stage_world_copy};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::{DirEntry, WalkDir};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferTarget {
    pub level_folder: String,
    pub replace_folders: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferPreview {
    pub target: TransferTarget,
    pub history_path: String,
    pub has_history: bool,
    pub server_path: String,
    pub legacy_folders: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferResult {
    pub unchanged: bool,
    pub previous_path: Option<String>,
}

pub fn preview_world_transfer(server: &Path, history: &Path) -> Result<TransferPreview, String> {
    let level = read_level_name(server)?;
    if dimensions::reserved_root(&level)
        || level.starts_with('.')
        || level.ends_with('.')
        || level.chars().any(char::is_control)
    {
        return Err(format!(
            "Папка «{level}» зарезервирована, копирование отменено"
        ));
    }
    let dest = server.join(&level);
    let mut roots = Vec::new();
    match dest.symlink_metadata() {
        Ok(meta) => {
            if !meta.is_dir()
                || (!is_world_dir(&dest)
                    && fs::read_dir(&dest)
                        .map_err(|e| e.to_string())?
                        .next()
                        .is_some())
            {
                return Err(format!(
                    "«{level}» не является папкой мира. Ничего не заменено."
                ));
            }
            roots.push(level.clone());
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
    }
    let mut legacy = Vec::new();
    for entry in fs::read_dir(server).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            continue;
        }
        if dimensions::split_sibling(&name, &entry.path(), &level).map_err(|e| e.to_string())? {
            roots.push(name);
        } else if legacy_transfer_copy(&name, &level) && is_world_dir(&entry.path()) {
            legacy.push(name);
        }
    }
    roots.sort();
    legacy.sort();
    Ok(TransferPreview {
        target: TransferTarget {
            level_folder: level,
            replace_folders: roots,
        },
        history_path: history.to_string_lossy().into_owned(),
        has_history: history.is_dir(),
        server_path: server.to_string_lossy().into_owned(),
        legacy_folders: legacy,
    })
}

fn entries(root: &Path) -> impl Iterator<Item = Result<DirEntry, walkdir::Error>> {
    WalkDir::new(root)
        .min_depth(1)
        .sort_by_file_name()
        .into_iter()
        .filter(|e| {
            !e.as_ref()
                .is_ok_and(|e| e.file_type().is_file() && e.file_name() == "session.lock")
        })
}

// A second deliberate submission of an unchanged copy is a no-op. Neither a
// matching seed/level.dat nor equal file sizes are enough to skip a real update.
fn same_save(src: &Path, dst: &Path) -> Result<bool, String> {
    let (mut a, mut b) = (entries(src), entries(dst));
    loop {
        let left = a.next().transpose().map_err(|e| e.to_string())?;
        let right = b.next().transpose().map_err(|e| e.to_string())?;
        let (x, y) = match (left, right) {
            (None, None) => return Ok(true),
            (Some(x), Some(y)) => (x, y),
            _ => return Ok(false),
        };
        if x.path().strip_prefix(src).ok() != y.path().strip_prefix(dst).ok()
            || x.file_type().is_dir() != y.file_type().is_dir()
        {
            return Ok(false);
        }
        if x.file_type().is_dir() {
            continue;
        }
        if !x.file_type().is_file()
            || !y.file_type().is_file()
            || x.metadata().map_err(|e| e.to_string())?.len()
                != y.metadata().map_err(|e| e.to_string())?.len()
            || sha256_file(x.path())? != sha256_file(y.path())?
        {
            return Ok(false);
        }
    }
}

fn has_level_dat(root: &Path) -> bool {
    ["level.dat", "level.dat_old"].iter().any(|n| {
        root.join(n)
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0)
    })
}

pub fn transfer_world_to_server(
    mc: &Path,
    folder: &str,
    server: &Path,
    history: &Path,
    expected: &TransferTarget,
) -> Result<TransferResult, String> {
    if safe_world_folder(folder)? != folder {
        return Err("Некорректная папка сохранения".into());
    }
    let src = mc.join("saves").join(folder);
    if !dimensions::real_dir(&src) || !has_level_dat(&src) {
        return Err("Сохранение с level.dat не найдено в выбранном профиле".into());
    }
    let source_path = src.canonicalize().map_err(|e| e.to_string())?;
    let server_path = server.canonicalize().map_err(|e| e.to_string())?;
    if source_path.starts_with(&server_path) || server_path.starts_with(&source_path) {
        return Err("Папки исходного мира и сервера пересекаются".into());
    }
    let verify = || {
        let plan = preview_world_transfer(server, history)?.target;
        if &plan == expected {
            Ok(plan)
        } else {
            Err("Папки на сервере изменились. Проверьте назначение и подтвердите ещё раз.".to_owned())
        }
    };
    let plan = verify()?;
    if plan.replace_folders.as_slice() == std::slice::from_ref(&plan.level_folder)
        && same_save(&src, &server.join(&plan.level_folder))?
    {
        verify()?;
        return Ok(TransferResult {
            unchanged: true,
            previous_path: None,
        });
    }
    // Stage below a wrapper so even a concurrent Worlds scan cannot find a
    // half-copied save. Copy/validation failures leave all server roots intact.
    let stage = tempfile::Builder::new()
        .prefix(".hostdeck-import-")
        .tempdir_in(server)
        .map_err(|e| e.to_string())?;
    let incoming = stage.path().join("incoming");
    stage_world_copy(&src, &incoming)?;
    if !has_level_dat(&incoming) {
        return Err("Не удалось скопировать level.dat".into());
    }
    let plan = verify()?;
    activate(&incoming, server, history, &plan)
}

fn vacant(path: &Path) -> std::io::Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
    }
}

fn activate(
    incoming: &Path,
    server: &Path,
    history: &Path,
    target: &TransferTarget,
) -> Result<TransferResult, String> {
    let previous = if target.replace_folders.is_empty() {
        None
    } else {
        fs::create_dir_all(history).map_err(|e| format!("Папка предыдущих версий: {e}"))?;
        // Keep BEFORE moving originals. Never let a temporary-directory guard
        // delete the only copy of a world, including on a failed rollback.
        Some(
            tempfile::Builder::new()
                .prefix(&format!("{}-", now_stamp()))
                .tempdir_in(history)
                .map_err(|e| e.to_string())?
                .keep(),
        )
    };
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let dest = server.join(&target.level_folder);
    let install = (|| {
        if let Some(ref prev) = previous {
            for folder in &target.replace_folders {
                let (from, to) = (server.join(folder), prev.join(folder));
                fs::rename(&from, &to).map_err(|e| format!("Не удалось сохранить «{folder}»: {e}"))?;
                moved.push((from, to));
            }
        }
        if !vacant(&dest).map_err(|e| e.to_string())? {
            return Err("Папка назначения уже занята".to_owned());
        }
        fs::rename(incoming, &dest).map_err(|e| format!("Не удалось установить мир: {e}"))
    })();
    if let Err(error) = install {
        let mut failures = Vec::new();
        for (original, saved) in moved.into_iter().rev() {
            if !vacant(&original).unwrap_or(false) || fs::rename(&saved, &original).is_err() {
                failures.push(saved.display().to_string());
            }
        }
        if !failures.is_empty() {
            return Err(format!(
                "{error}. Не удалось вернуть папки; сохранённые данные: {}",
                failures.join(", ")
            ));
        }
        if let Some(p) = previous {
            let _ = fs::remove_dir(p);
        } // only if empty
        return Err(error);
    }
    Ok(TransferResult {
        unchanged: false,
        previous_path: previous.map(|p| p.to_string_lossy().into_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_failure_restores_every_displaced_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let server = tmp.path().join("server");
        let history = tmp.path().join("history");
        for name in ["world", "world_nether", "world_the_end"] {
            fs::create_dir_all(server.join(name)).unwrap();
            fs::write(server.join(name).join("original"), name).unwrap();
        }
        let target = TransferTarget {
            level_folder: "world".into(),
            replace_folders: vec![
                "world".into(),
                "world_nether".into(),
                "world_the_end".into(),
            ],
        };
        assert!(activate(
            &tmp.path().join("missing-staged-save"),
            &server,
            &history,
            &target
        )
        .is_err());
        for name in target.replace_folders {
            assert_eq!(
                fs::read_to_string(server.join(&name).join("original")).unwrap(),
                name
            );
        }
        assert_eq!(fs::read_dir(history).unwrap().count(), 0);
    }
}
