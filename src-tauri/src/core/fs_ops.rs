use rayon::prelude::*;
use sha1::{Digest as _, Sha1};
use sha2::Sha256;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const SMALL_FILE_THRESHOLD: u64 = 16 * 1024 * 1024;

// On Windows junctions and other reparse points can redirect traversal too.
pub(super) fn is_link(meta: &fs::Metadata) -> bool {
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

fn path_to_zip_name(rel: &Path) -> String {
    rel.components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

struct FileEntry {
    abs: PathBuf,
    rel: String,
    size: u64,
}

fn compress_single_entry(abs: &Path, rel: &str, size: u64) -> Option<(String, Vec<u8>, u64)> {
    let f = File::open(abs).ok()?;
    let mut reader = BufReader::with_capacity(64 * 1024, f);
    let mut data = Vec::with_capacity((size as usize).min(SMALL_FILE_THRESHOLD as usize + 1024));
    reader.read_to_end(&mut data).ok()?;
    let actual_size = data.len() as u64;
    let buf = Cursor::new(Vec::with_capacity((data.len() / 2).max(256)));
    let mut zw = ZipWriter::new(buf);
    let opts = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(6))
        .large_file(actual_size >= 0xFFFF_FFFF);
    zw.start_file(rel, opts).ok()?;
    zw.write_all(&data).ok()?;
    let cursor = zw.finish().ok()?;
    Some((rel.to_owned(), cursor.into_inner(), actual_size))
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
    if let Some(parent) = dst_zip.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create backup dir failed: {e}"))?;
    }

    let mut small_files = Vec::new();
    let mut large_files = Vec::new();
    let mut small_total = 0u64;

    for entry in tree_entries(src_dir, exclude) {
        let entry = entry.map_err(|e| format!("read backup source: {e}"))?;
        if !entry.file_type().is_file() {
            continue;
        }
        if entry.file_name() == "session.lock" {
            continue;
        }
        let Ok(r) = entry.path().strip_prefix(src_dir) else { continue; };
        let rel = path_to_zip_name(r);
        if rel.is_empty() {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let item = FileEntry { abs: entry.path().to_path_buf(), rel, size };
        if size <= SMALL_FILE_THRESHOLD {
            small_total += size;
            small_files.push(item);
        } else {
            large_files.push(item);
        }
    }

    let out_file = File::create(dst_zip).map_err(|e| format!("create zip failed: {e}"))?;
    let writer = BufWriter::with_capacity(256 * 1024, out_file);
    let mut zw = ZipWriter::new(writer);
    let mut raw_bytes = 0u64;

    if small_files.len() >= 8 && small_total >= 512 * 1024 {
        let compressed: Vec<(String, Vec<u8>, u64)> = small_files
            .par_iter()
            .filter_map(|e| compress_single_entry(&e.abs, &e.rel, e.size))
            .collect();
        for (rel, mini, size) in compressed {
            if let Ok(mut archive) = ZipArchive::new(Cursor::new(mini)) {
                if let Ok(entry) = archive.by_index_raw(0) {
                    if zw.raw_copy_file_rename(entry, &rel).is_ok() {
                        raw_bytes += size;
                    }
                };
            }
        }
    } else {
        large_files.splice(0..0, small_files);
    }

    for lf in large_files {
        let Ok(f) = File::open(&lf.abs) else { continue; };
        let opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(6))
            .large_file(lf.size >= 0xFFFF_FFFF);
        if zw.start_file(&lf.rel, opts).is_err() {
            continue;
        }
        let mut reader = BufReader::with_capacity(256 * 1024, f);
        match std::io::copy(&mut reader, &mut zw) {
            Ok(n) => raw_bytes += n,
            Err(e) => {
                let _ = fs::remove_file(dst_zip);
                return Err(format!("zip write failed: {e}"));
            }
        }
    }

    let mut w = zw.finish().map_err(|e| format!("zip finish failed: {e}"))?;
    w.flush().map_err(|e| format!("zip flush failed: {e}"))?;
    drop(w);
    let zip_bytes = fs::metadata(dst_zip).map(|m| m.len()).unwrap_or(0);
    Ok(BackupStats { raw_bytes, zip_bytes })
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
