use sha1::{Digest as _, Sha1};
use sha2::Sha256;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

// On Windows junctions and other reparse points can redirect traversal too.
pub(crate) fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

pub fn sha1_file(path: &Path) -> Result<String, String> {
    let f = File::open(path).map_err(|e| format!("open failed: {e}"))?;
    let mut r = BufReader::with_capacity(64 * 1024, f);
    let mut h = Sha1::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = r.read(&mut buf).map_err(|e| format!("read failed: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex_lower(&h.finalize()))
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let f = File::open(path).map_err(|e| format!("open failed: {e}"))?;
    let mut r = BufReader::with_capacity(64 * 1024, f);
    let mut h = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = r.read(&mut buf).map_err(|e| format!("read failed: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex_lower(&h.finalize()))
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

// Exclusions are physical paths derived from this traversal's root, not names:
// a nested directory with the same name is still included.
fn tree_entries<'a>(
    root: &Path,
    exclude: &'a [PathBuf],
) -> impl Iterator<Item = Result<walkdir::DirEntry, walkdir::Error>> + 'a {
    WalkDir::new(root)
        .follow_links(false)
        .follow_root_links(false)
        .into_iter()
        .filter_entry(move |entry| {
            !entry.file_type().is_dir() || !exclude.iter().any(|p| p == entry.path())
        })
}

pub fn dir_size_bytes(path: &Path) -> u64 {
    dir_size_except(path, &[])
}

pub(super) fn dir_size_except(path: &Path, exclude: &[PathBuf]) -> u64 {
    if !path.is_dir() {
        return 0;
    }
    tree_entries(path, exclude)
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.metadata().map(|m| m.len()).unwrap_or(0))
        .sum()
}

fn path_to_zip_name(rel: &Path) -> Result<String, String> {
    let parts: Option<Vec<_>> = rel.components().map(|component| {
        let std::path::Component::Normal(name) = component else { return None; };
        name.to_str().filter(|name| !name.contains('\\'))
    }).collect();
    parts.filter(|parts| !parts.is_empty())
        .map(|parts| parts.join("/"))
        .ok_or_else(|| format!("Имя файла не подходит для ZIP: {}", rel.display()))
}

pub struct BackupStats {
    pub raw_bytes: u64,
    pub zip_bytes: u64,
}

pub fn backup_zip(
    src_dir: &Path,
    exclude_dir: Option<&Path>,
    dst_zip: &Path,
) -> Result<BackupStats, String> {
    let exclude: Vec<_> = exclude_dir.into_iter().map(Path::to_owned).collect();
    backup_zip_except(src_dir, &exclude, dst_zip)
}

pub(super) fn backup_zip_except(
    src_dir: &Path,
    exclude: &[PathBuf],
    dst_zip: &Path,
) -> Result<BackupStats, String> {
    let parent = dst_zip.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("create backup dir failed: {e}"))?;
    let root = fs::symlink_metadata(src_dir).map_err(|e| format!("read backup source: {e}"))?;
    if !root.is_dir() || is_link(&root) {
        return Err("Для резервной копии нужна обычная папка".into());
    }

    // Snapshot the list before creating the staging file (even if the output
    // folder is inside the source). Never publish an archive with skipped entries.
    let mut files = Vec::new();
    for entry in tree_entries(src_dir, exclude) {
        let entry = entry.map_err(|e| format!("read backup source: {e}"))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        if is_link(&meta) || !(meta.is_dir() || meta.is_file()) {
            return Err(format!("Резервная копия содержит ссылку или специальный файл: {}", path.display()));
        }
        if meta.is_dir() || entry.file_name() == "session.lock" {
            continue;
        }
        let rel = path.strip_prefix(src_dir).map_err(|e| e.to_string())?;
        files.push((path.to_owned(), path_to_zip_name(rel)?, meta.len(), meta.modified()
            .map_err(|e| format!("read {}: {e}", path.display()))?));
    }

    let mut stage = tempfile::Builder::new().prefix(".hostdeck-backup-").tempfile_in(parent)
        .map_err(|e| format!("create zip staging file: {e}"))?;
    let mut zw = ZipWriter::new(BufWriter::with_capacity(256 * 1024, stage.as_file_mut()));
    let mut raw_bytes = 0u64;
    for (abs, rel, size, modified) in &files {
        let mut reader = BufReader::with_capacity(256 * 1024, File::open(abs)
            .map_err(|e| format!("open {}: {e}", abs.display()))?);
        let opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(6))
            .large_file(*size >= 0xFFFF_FFFF);
        zw.start_file(rel, opts).map_err(|e| format!("zip entry {rel}: {e}"))?;
        let copied = std::io::copy(&mut reader.by_ref().take(size.saturating_add(1)), &mut zw)
            .map_err(|e| format!("zip write {rel}: {e}"))?;
        let after = fs::symlink_metadata(abs).map_err(|e| format!("read {}: {e}", abs.display()))?;
        if copied != *size || is_link(&after) || after.len() != *size
            || after.modified().map_err(|e| format!("read {}: {e}", abs.display()))? != *modified {
            return Err(format!("Файл изменился во время резервного копирования: {}", abs.display()));
        }
        raw_bytes += copied;
    }
    let mut writer = zw.finish().map_err(|e| format!("zip finish failed: {e}"))?;
    writer.flush().map_err(|e| format!("zip flush failed: {e}"))?;
    drop(writer);
    stage.as_file().sync_all().map_err(|e| format!("zip sync failed: {e}"))?;

    // Read every entry (zip verifies its CRC at EOF) and verify the inventory.
    {
        let mut archive = ZipArchive::new(BufReader::new(stage.reopen().map_err(|e| e.to_string())?))
            .map_err(|e| format!("zip verify failed: {e}"))?;
        if archive.len() != files.len() {
            return Err("Количество файлов в резервной копии не совпадает".into());
        }
        for (_, rel, size, _) in &files {
            let mut item = archive.by_name(rel).map_err(|e| format!("zip verify {rel}: {e}"))?;
            let actual = std::io::copy(&mut item, &mut std::io::sink())
                .map_err(|e| format!("zip verify {rel}: {e}"))?;
            if actual != *size {
                return Err(format!("Неверный размер файла в резервной копии: {rel}"));
            }
        }
    }

    let zip_bytes = stage.as_file().metadata().map_err(|e| e.to_string())?.len();
    stage.persist_noclobber(dst_zip).map_err(|e| format!("publish backup: {e}"))?;
    Ok(BackupStats { raw_bytes, zip_bytes })
}

/// Extracts a launcher-created ZIP into an empty staging directory without
/// following links, absolute paths or `..` components.
pub fn extract_backup_zip(zip_path: &Path, dst_dir: &Path) -> Result<usize, String> {
    let root = fs::symlink_metadata(dst_dir).map_err(|e| format!("read restore target: {e}"))?;
    if !root.is_dir() || is_link(&root) {
        return Err("Для восстановления нужна обычная папка".into());
    }
    let mut archive = ZipArchive::new(BufReader::new(
        File::open(zip_path).map_err(|e| format!("open backup: {e}"))?,
    ))
    .map_err(|e| format!("open backup zip: {e}"))?;
    let mut files = 0usize;
    for index in 0..archive.len() {
        let mut item = archive.by_index(index).map_err(|e| format!("read backup entry: {e}"))?;
        let name = item.name().to_owned();
        if name.is_empty()
            || name.starts_with('/')
            || name.contains('\\')
            || name.contains(':')
            || name.chars().any(|c| c == '\0' || c.is_control())
        {
            return Err(format!("Недопустимый путь в резервной копии: {name}"));
        }
        let rel = Path::new(&name);
        if rel.components().any(|part| !matches!(part, Component::Normal(_))) {
            return Err(format!("Недопустимый путь в резервной копии: {name}"));
        }
        if item.unix_mode().is_some_and(|mode| mode & 0o170000 == 0o120000) {
            return Err(format!("Ссылка в резервной копии не поддерживается: {name}"));
        }
        let out = dst_dir.join(rel);
        if item.is_dir() || name.ends_with('/') {
            fs::create_dir_all(&out).map_err(|e| format!("create restore dir {name}: {e}"))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create restore dir: {e}"))?;
        }
        let mut writer = BufWriter::with_capacity(256 * 1024, File::create(&out)
            .map_err(|e| format!("create {name}: {e}"))?);
        let expected = item.size();
        let copied = std::io::copy(&mut item, &mut writer)
            .map_err(|e| format!("extract {name}: {e}"))?;
        writer.flush().map_err(|e| format!("flush {name}: {e}"))?;
        if copied != expected {
            return Err(format!("Неверный размер файла в резервной копии: {name}"));
        }
        files += 1;
    }
    if files == 0 {
        return Err("Резервная копия не содержит файлов".into());
    }
    Ok(files)
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    copy_dir_except(src, dst, &[])
}

pub(super) fn copy_dir_except(src: &Path, dst: &Path, exclude: &[PathBuf]) -> Result<(), String> {
    copy_tree(src, dst, exclude, false)
}

// Installing a replacement must not silently activate a partial save because
// some of the source terrain lives behind a link. Leave the server unchanged.
pub(super) fn stage_world_copy(src: &Path, dst: &Path) -> Result<(), String> {
    copy_tree(src, dst, &[], true)
}

fn copy_tree(src: &Path, dst: &Path, exclude: &[PathBuf], reject_special: bool) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("mkdir failed: {e}"))?;
    for entry in tree_entries(src, exclude) {
        let entry = entry.map_err(|e| format!("read copy source: {e}"))?;
        let Ok(rel) = entry.path().strip_prefix(src) else { continue; };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target).map_err(|e| format!("mkdir {}: {e}", target.display()))?;
        } else if entry.file_type().is_file() {
            if entry.file_name() == "session.lock" {
                continue;
            }
            if let Some(p) = target.parent() {
                let _ = fs::create_dir_all(p);
            }
            fs::copy(entry.path(), &target).map_err(|e| format!("copy {}: {e}", target.display()))?;
        } else if reject_special {
            return Err(format!("Сохранение содержит ссылку или специальный файл: {}. Мир на сервере не заменён.", entry.path().display()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod backup_tests {
    use super::*;

    #[test]
    fn publishes_only_a_complete_archive_and_never_replaces_one() {
        let root = tempfile::tempdir().unwrap();
        let src = root.path().join("source");
        fs::create_dir_all(src.join("region")).unwrap();
        fs::write(src.join("region/r.0.0.mca"), b"region").unwrap();
        fs::write(src.join("level.dat"), b"level").unwrap();
        fs::write(src.join("session.lock"), b"skip").unwrap();
        let dst = root.path().join("backup.zip");
        let stats = backup_zip(&src, None, &dst).unwrap();
        assert_eq!(stats.raw_bytes, 11);
        let mut archive = ZipArchive::new(File::open(&dst).unwrap()).unwrap();
        assert_eq!(archive.len(), 2);
        let mut data = String::new();
        archive.by_name("region/r.0.0.mca").unwrap().read_to_string(&mut data).unwrap();
        assert_eq!(data, "region");
        drop(archive);

        let previous = fs::read(&dst).unwrap();
        fs::write(src.join("level.dat"), b"changed").unwrap();
        assert!(backup_zip(&src, None, &dst).is_err());
        assert_eq!(fs::read(&dst).unwrap(), previous);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
    }

    #[test]
    fn extracts_backup_into_staging_and_rejects_traversal() {
        let root = tempfile::tempdir().unwrap();
        let src = root.path().join("source");
        fs::create_dir_all(src.join("world")).unwrap();
        fs::write(src.join("world/level.dat"), b"level").unwrap();
        let good = root.path().join("good.zip");
        backup_zip(&src, None, &good).unwrap();
        let dst = root.path().join("restore");
        fs::create_dir(&dst).unwrap();
        assert_eq!(extract_backup_zip(&good, &dst).unwrap(), 1);
        assert_eq!(fs::read(dst.join("world/level.dat")).unwrap(), b"level");

        let bad = root.path().join("bad.zip");
        let mut zip = ZipWriter::new(File::create(&bad).unwrap());
        zip.start_file("../escape.txt", SimpleFileOptions::default()).unwrap();
        zip.write_all(b"nope").unwrap();
        zip.finish().unwrap();
        let bad_dst = root.path().join("bad-restore");
        fs::create_dir(&bad_dst).unwrap();
        assert!(extract_backup_zip(&bad, &bad_dst).is_err());
        assert!(!root.path().join("escape.txt").exists());
        assert_eq!(fs::read_dir(&bad_dst).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn fails_instead_of_silently_skipping_a_symlink() {
        let root = tempfile::tempdir().unwrap();
        let src = root.path().join("source");
        fs::create_dir(&src).unwrap();
        std::os::unix::fs::symlink(src.join("missing"), src.join("level.dat")).unwrap();
        let dst = root.path().join("backup.zip");
        assert!(backup_zip(&src, None, &dst).is_err());
        assert!(!dst.exists());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
